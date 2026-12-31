//! The audio clients stay on the worker's COM apartment. No microphone is
//! opened by the Windows recognizer, which only receives the exported WAV.
use super::{process::err, time};
use std::{
    fs::{self, File},
    io::{Seek, SeekFrom, Write},
    os::windows::ffi::OsStrExt,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
use windows::{
    core::{Interface, PCWSTR, PWSTR},
    Win32::{
        Media::{Audio::*, Speech::*},
        System::Com::*,
    },
};

struct Apartment;
impl Apartment {
    fn enter() -> Result<Self, String> {
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED)
                .ok()
                .map_err(err)?;
        }
        Ok(Self)
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe {
            CoUninitialize();
        }
    }
}

pub struct Loopback {
    audio: IAudioClient,
    input: IAudioCaptureClient,
    file: File,
    block: usize,
    hz: u32,
    start: Instant,
    frames: u64,
    header: u64,
    _com: Apartment,
}
impl Loopback {
    pub fn start(path: &Path) -> Result<Self, String> {
        let com = Apartment::enter()?;
        unsafe {
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(err)?;
            let device = enumerator
                .GetDefaultAudioEndpoint(eRender, eMultimedia)
                .map_err(err)?;
            let audio: IAudioClient = device.Activate(CLSCTX_ALL, None).map_err(err)?;
            let format = audio.GetMixFormat().map_err(err)?;
            let block = (*format).nBlockAlign as usize;
            let hz = (*format).nSamplesPerSec;
            let size = 18usize + (*format).cbSize as usize;
            let bytes = std::slice::from_raw_parts(format.cast::<u8>(), size).to_vec();
            let init = audio.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_LOOPBACK,
                1_000_000,
                0,
                format,
                None,
            );
            CoTaskMemFree(Some(format.cast()));
            init.map_err(err)?;
            if block == 0 || hz == 0 {
                return Err("Invalid Windows playback format.".into());
            }
            let input: IAudioCaptureClient = audio.GetService().map_err(err)?;
            // RF64 keeps the file readable for sessions larger than the RIFF 4 GiB limit.
            let mut file = File::create(path).map_err(err)?;
            file.write_all(b"RF64\xff\xff\xff\xffWAVEds64\x1c\x00\x00\x00")
                .map_err(err)?;
            file.write_all(&[0; 28]).map_err(err)?;
            file.write_all(b"fmt ").map_err(err)?;
            file.write_all(&(size as u32).to_le_bytes()).map_err(err)?;
            file.write_all(&bytes).map_err(err)?;
            if size % 2 != 0 {
                file.write_all(&[0]).map_err(err)?;
            }
            file.write_all(b"data\xff\xff\xff\xff").map_err(err)?;
            let header = file.stream_position().map_err(err)?;
            audio.Start().map_err(err)?;
            Ok(Self {
                audio,
                input,
                file,
                block,
                hz,
                start: Instant::now(),
                frames: 0,
                header,
                _com: com,
            })
        }
    }

    fn silence(&mut self, frames: u64) -> Result<(), String> {
        let mut bytes = frames * self.block as u64;
        let blank = [0; 32_768];
        while bytes > 0 {
            let n = bytes.min(blank.len() as u64) as usize;
            self.file.write_all(&blank[..n]).map_err(err)?;
            bytes -= n as u64;
        }
        self.frames += frames;
        Ok(())
    }
    fn expected(&self) -> u64 {
        (self.start.elapsed().as_secs_f64() * self.hz as f64).round() as u64
    }
    pub fn poll(&mut self) -> Result<(), String> {
        unsafe {
            while self.input.GetNextPacketSize().map_err(err)? != 0 {
                let mut data = std::ptr::null_mut();
                let (mut frames, mut flags) = (0, 0);
                self.input
                    .GetBuffer(&mut data, &mut frames, &mut flags, None, None)
                    .map_err(err)?;
                let n = frames as u64;
                let result = if data.is_null() || flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 {
                    self.silence(n)
                } else {
                    let bytes = std::slice::from_raw_parts(data, frames as usize * self.block);
                    self.frames += n;
                    self.file.write_all(bytes).map_err(err)
                };
                let released = self.input.ReleaseBuffer(frames);
                result?;
                released.map_err(err)?;
            }
        }
        // WASAPI supplies no packets while the endpoint is idle. Keep a short
        // buffer so normal scheduling jitter never inserts spurious silence.
        let gap = self.expected().saturating_sub(self.frames);
        if gap > (self.hz / 15) as u64 {
            self.silence(gap.saturating_sub((self.hz / 50) as u64))?;
        }
        Ok(())
    }
    pub fn finish(mut self) -> Result<(), String> {
        self.poll()?;
        unsafe {
            self.audio.Stop().map_err(err)?;
        }
        self.silence(
            self.expected()
                .saturating_sub(self.frames)
                .max(u64::from(self.frames == 0)),
        )?;
        let bytes = self.frames * self.block as u64;
        self.file.seek(SeekFrom::Start(20)).map_err(err)?;
        for n in [self.header + bytes - 8, bytes, self.frames] {
            self.file.write_all(&n.to_le_bytes()).map_err(err)?;
        }
        self.file.sync_all().map_err(err)
    }
}

fn stamp(ticks: u64, speed: f64) -> String {
    let ms = (ticks as f64 / (10_000.0 * speed)).round() as u64;
    format!("{},{:03}", time((ms / 1000) as f64), ms % 1000)
}

pub fn transcribe(
    stage: &Path,
    duration: f64,
    speed: f64,
    cancel: &AtomicBool,
) -> Result<(), String> {
    let _com = Apartment::enter()?;
    let filename: Vec<u16> = stage
        .join("voice.wav")
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect();
    let help = |e: windows::core::Error| {
        format!("Windows speech recognition failed. Check that a speech language is installed. {e}")
    };
    unsafe {
        let stream: ISpStream = CoCreateInstance(&SpStream, None, CLSCTX_ALL).map_err(help)?;
        stream
            .BindToFile(PCWSTR(filename.as_ptr()), SPFM_OPEN_READONLY, None, None, 0)
            .map_err(help)?;
        let recognizer: ISpRecognizer =
            CoCreateInstance(&SpInprocRecognizer, None, CLSCTX_ALL).map_err(help)?;
        recognizer.SetInput(&stream, true).map_err(help)?;
        let context = recognizer.CreateRecoContext().map_err(help)?;
        context.SetNotifyWin32Event().map_err(help)?;
        let interest = (1u64 << SPEI_END_SR_STREAM.0)
            | (1u64 << SPEI_RECOGNITION.0)
            | (1u64 << 30)
            | (1u64 << 33);
        context.SetInterest(interest, interest).map_err(help)?;
        let grammar = context.CreateGrammar(1).map_err(help)?;
        grammar
            .LoadDictation(PCWSTR::null(), SPLO_STATIC)
            .map_err(help)?;
        grammar.SetDictationState(SPRS_ACTIVE).map_err(help)?;
        recognizer.SetRecoState(SPRST_ACTIVE).map_err(help)?;
        let mut srt = String::new();
        let mut index = 0;
        let started = Instant::now();
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err("Export cancelled.".into());
            }
            if started.elapsed() > Duration::from_secs_f64(60. + duration * 3.) {
                return Err("Windows speech recognition did not finish in time.".into());
            }
            let mut event = SPEVENT::default();
            let mut fetched = 0;
            context
                .GetEvents(1, &mut event, &mut fetched)
                .map_err(help)?;
            if fetched == 0 {
                context.WaitForNotifyEvent(100).map_err(help)?;
                continue;
            }
            let id = event._bitfield & 0xffff;
            if id == SPEI_END_SR_STREAM.0 {
                break;
            }
            if id != SPEI_RECOGNITION.0 || event.lParam.0 == 0 {
                continue;
            }
            // This event owns one reference to the SAPI result. from_raw consumes it.
            let result = ISpRecoResult::from_raw(event.lParam.0 as *mut _);
            let mut times = SPRECORESULTTIMES::default();
            result.GetResultTimes(&mut times).map_err(help)?;
            let mut raw = PWSTR::null();
            result
                .GetText(0, u32::MAX, true, &mut raw, None)
                .map_err(help)?;
            if raw.is_null() {
                continue;
            }
            let text = raw.to_string();
            CoTaskMemFree(Some(raw.0.cast()));
            let text = text.map_err(err)?;
            let line = text.trim();
            if !line.is_empty() {
                index += 1;
                let start = stamp(times.ullStart, speed);
                let end = stamp(times.ullStart.saturating_add(times.ullLength), speed);
                srt.push_str(&format!("{index}\r\n{start} --> {end}\r\n{line}\r\n\r\n"));
            }
        }
        if srt.is_empty() {
            return Err(
                "No speech recognized. Check the audio and Windows speech language.".into(),
            );
        }
        fs::write(stage.join("result.srt"), srt).map_err(err)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn subtitle_times_use_trimmed_playback_speed() {
        assert_eq!(super::stamp(37_231_230_000, 1.), "01:02:03,123");
        assert_eq!(super::stamp(15_000_000, 2.), "00:00:00,750");
    }
}
