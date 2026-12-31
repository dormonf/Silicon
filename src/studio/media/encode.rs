#[cfg(windows)]
use super::audio;
use super::process::*;
use image::RgbaImage;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

pub type Region = [u32; 4];

#[derive(Clone, Copy, Debug)]
pub struct Info {
    pub w: u32,
    pub h: u32,
    pub duration: f64,
    pub sound: bool,
}
impl Info {
    pub fn read(path: &Path) -> Result<Self, String> {
        if !path.is_file() {
            return Err(format!("Cannot find {}", path.display()));
        }
        let bytes = read(
            tool("ffprobe")?
                .args([
                    "-v",
                    "error",
                    "-protocol_whitelist",
                    "file,pipe",
                    "-show_entries",
                    "stream=width,height,codec_type:stream_side_data=rotation:format=duration",
                    "-of",
                    "json",
                ])
                .arg(path),
            2_000_000,
            25,
        )?;
        let data: serde_json::Value = serde_json::from_slice(&bytes).map_err(err)?;
        let streams = data["streams"]
            .as_array()
            .ok_or("This file contains no video track.")?;
        let video = streams
            .iter()
            .find(|s| s["codec_type"] == "video")
            .ok_or("This file contains no video track.")?;
        let mut w = video["width"].as_u64().unwrap_or(0);
        let mut h = video["height"].as_u64().unwrap_or(0);
        let angle = video["side_data_list"]
            .as_array()
            .and_then(|a| a.iter().find_map(|s| s["rotation"].as_i64()))
            .unwrap_or(0);
        if angle.rem_euclid(180) == 90 {
            std::mem::swap(&mut w, &mut h);
        }
        let duration = data["format"]["duration"]
            .as_str()
            .and_then(|s| s.parse::<f64>().ok())
            .unwrap_or(0.);
        if !(1..=32768).contains(&w) || !(1..=32768).contains(&h) || w * h > 72_000_000 {
            return Err("This video’s dimensions are missing or too large for the editor.".into());
        }
        if !duration.is_finite() || duration <= 0. || duration > 60. * 60. * 24. * 31. {
            return Err("Cannot determine a usable duration for this video.".into());
        }
        Ok(Self {
            w: w as u32,
            h: h as u32,
            duration,
            sound: streams.iter().any(|s| s["codec_type"] == "audio"),
        })
    }
    pub fn frame(&self, path: &Path, at: f64) -> Result<RgbaImage, String> {
        let mut cmd = tool("ffmpeg")?;
        let size = self.w as usize * self.h as usize * 4;
        let bytes = read(
            cmd.args(["-hide_banner", "-loglevel", "error", "-nostdin", "-ss"])
                .arg(format!("{at:.6}"))
                .args(["-protocol_whitelist", "file,pipe", "-i"])
                .arg(path)
                .args([
                    "-map",
                    "0:v:0",
                    "-frames:v",
                    "1",
                    "-pix_fmt",
                    "rgba",
                    "-f",
                    "rawvideo",
                    "pipe:1",
                ]),
            size,
            25,
        )?;
        RgbaImage::from_raw(self.w, self.h, bytes)
            .ok_or_else(|| "No frame at this time. Move slightly earlier.".into())
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Mp4,
    Gif,
    Png,
    Srt,
}
impl Format {
    pub fn ext(self) -> &'static str {
        match self {
            Self::Mp4 => "mp4",
            Self::Gif => "gif",
            Self::Png => "png",
            Self::Srt => "srt",
        }
    }
}
#[derive(Clone)]
pub struct Plan {
    pub source: PathBuf,
    pub folder: PathBuf,
    pub info: Info,
    pub start: f64,
    pub end: f64,
    pub cursor: f64,
    pub speed: f64,
    pub width: u32,
    pub mute: bool,
    pub masks: Vec<Region>,
    pub crop: Option<Region>,
    pub append: Option<PathBuf>,
    pub format: Format,
}
impl Plan {
    pub fn new(path: &Path) -> Result<Self, String> {
        let path = std::path::absolute(path).map_err(err)?;
        let info = Info::read(&path)?;
        let folder = path
            .parent()
            .ok_or("Choose a video in a folder.")?
            .to_owned();
        Ok(Self {
            source: path,
            folder,
            info,
            start: 0.,
            end: info.duration,
            cursor: 0.,
            speed: 1.,
            width: 0,
            mute: false,
            masks: Vec::new(),
            crop: None,
            append: None,
            format: Format::Mp4,
        })
    }
    pub fn dimensions(&self) -> (u32, u32) {
        let [_, _, w, h] = self.crop.unwrap_or([0, 0, self.info.w, self.info.h]);
        if self.width != 0 && self.width < w {
            (
                self.width,
                (h as f64 * self.width as f64 / w as f64).round().max(1.) as u32,
            )
        } else {
            (w, h)
        }
    }
    fn filter(&self) -> String {
        // Erase source pixels before the crop and resampling, and map only the
        // selected streams. No source thumbnail or attachment is copied over.
        let mut filter = String::new();
        for [x, y, w, h] in &self.masks {
            filter.push_str(&format!(
                "drawbox=x={x}:y={y}:w={w}:h={h}:color=black:t=fill,"
            ));
        }
        if let Some([x, y, w, h]) = self.crop {
            filter.push_str(&format!("crop={w}:{h}:{x}:{y}:exact=1,"));
        }
        let (w, h) = self.dimensions();
        filter.push_str(&format!("scale={w}:{h}:flags=lanczos,setsar=1"));
        filter
    }
    pub fn export(&self, cancel: &AtomicBool) -> Result<PathBuf, String> {
        if self.format != Format::Png && self.end <= self.start {
            return Err("The out point must be after the in point.".into());
        }
        let dir = stage("VideoEdit")?;
        let ext = self.format.ext();
        let result = self.render(&dir, cancel).and_then(|()| {
            if cancel.load(Ordering::Relaxed) {
                return Err("Export cancelled.".into());
            }
            publish(&dir.join(format!("result.{ext}")), &self.folder, ext)
        });
        let _ = fs::remove_dir_all(&dir);
        result
    }
    fn render(&self, dir: &Path, cancel: &AtomicBool) -> Result<(), String> {
        let mut cmd = ffmpeg(dir)?;
        let start = if self.format == Format::Png {
            self.cursor
        } else {
            self.start
        };
        let duration = self.end - self.start;
        cmd.arg("-ss").arg(format!("{start:.6}"));
        if self.format != Format::Png {
            cmd.arg("-t").arg(format!("{duration:.6}"));
        }
        cmd.args(["-protocol_whitelist", "file,pipe", "-i"])
            .arg(&self.source);
        let filter = self.filter();
        let speed = self.speed;
        match self.format {
            Format::Png => run(
                cmd.args([
                    "-map",
                    "0:v:0",
                    "-map_metadata",
                    "-1",
                    "-vf",
                    &filter,
                    "-frames:v",
                    "1",
                    "-update",
                    "1",
                    "result.png",
                ]),
                cancel,
            ),
            Format::Gif => {
                let gif = format!("[0:v:0]setpts=(PTS-STARTPTS)/{speed},fps=12,{filter},split[p][q];[p]palettegen=stats_mode=single:reserve_transparent=0[pal];[q][pal]paletteuse=new=1:dither=bayer:bayer_scale=3[v]");
                run(
                    cmd.args([
                        "-filter_complex",
                        &gif,
                        "-map",
                        "[v]",
                        "-map_metadata",
                        "-1",
                        "-loop",
                        "0",
                        "result.gif",
                    ]),
                    cancel,
                )
            }
            Format::Srt => {
                if !self.info.sound {
                    return Err("There is no audio track to transcribe.".into());
                }
                run(
                    cmd.args([
                        "-map",
                        "0:a:0",
                        "-vn",
                        "-ac",
                        "1",
                        "-ar",
                        "16000",
                        "-c:a",
                        "pcm_s16le",
                        "voice.wav",
                    ]),
                    cancel,
                )?;
                #[cfg(windows)]
                {
                    audio::transcribe(dir, duration, speed, cancel)
                }
                #[cfg(not(windows))]
                {
                    Err("Local speech recognition requires Windows.".into())
                }
            }
            Format::Mp4 => {
                let (w, h) = self.dimensions();
                let (w, h) = ((w + 1) & !1, (h + 1) & !1);
                let next = self.append.as_deref().map(Info::read).transpose()?;
                let join = next.is_some();
                let audio = !self.mute && (self.info.sound || next.is_some_and(|n| n.sound));
                let encode = |cmd: &mut std::process::Command,
                              scale: &str,
                              sound: bool,
                              rate: f64,
                              seconds: f64,
                              target: &str|
                 -> Result<(), String> {
                    if audio && !sound {
                        // Limit generated silence at the source, including when
                        // the companion video segment has no audio stream.
                        cmd.args(["-f", "lavfi", "-i"])
                            .arg(format!("anullsrc=r=48000:cl=stereo:d={seconds:.6}"));
                    }
                    let fps = if join { ",fps=30" } else { "" };
                    let chain = format!("setpts=(PTS-STARTPTS)/{rate},{scale}{fps}");
                    cmd.args([
                        "-map",
                        "0:v:0",
                        "-map_metadata",
                        "-1",
                        "-map_chapters",
                        "-1",
                        "-vf",
                        &chain,
                        "-c:v",
                        "libx264",
                        "-preset",
                        "veryfast",
                        "-crf",
                        "18",
                        "-pix_fmt",
                        "yuv420p",
                    ]);
                    if audio {
                        let filter = if sound {
                            format!(
                                "asetpts=PTS-STARTPTS,atempo={rate},apad=whole_dur={seconds:.6}"
                            )
                        } else {
                            "asetpts=PTS-STARTPTS".to_owned()
                        };
                        cmd.args(["-map", if sound { "0:a:0" } else { "1:a:0" }, "-af"])
                            .arg(filter)
                            .args([
                                "-c:a",
                                "aac",
                                "-ac",
                                "2",
                                "-ar",
                                "48000",
                                "-b:a",
                                "160k",
                                "-shortest",
                            ]);
                    } else {
                        cmd.arg("-an");
                    }
                    run(
                        cmd.arg("-t").arg(format!("{seconds:.6}")).args([
                            "-movflags",
                            "+faststart",
                            target,
                        ]),
                        cancel,
                    )
                };
                encode(
                    &mut cmd,
                    &format!("{filter},pad={w}:{h}"),
                    self.info.sound,
                    speed,
                    duration / speed,
                    if join { "first.mp4" } else { "result.mp4" },
                )?;
                if let (Some(path), Some(second)) = (&self.append, next) {
                    let mut cmd = ffmpeg(dir)?;
                    cmd.args(["-protocol_whitelist", "file,pipe", "-i"])
                        .arg(path);
                    let fit = format!("scale={w}:{h}:force_original_aspect_ratio=decrease:force_divisible_by=2,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2,setsar=1");
                    encode(
                        &mut cmd,
                        &fit,
                        second.sound,
                        1.,
                        second.duration,
                        "second.mp4",
                    )?;
                    concat(dir, &["first.mp4".into(), "second.mp4".into()], cancel)?;
                }
                Ok(())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn masks_precede_crop_and_resize() {
        let plan = Plan {
            source: PathBuf::new(),
            folder: PathBuf::new(),
            info: Info {
                w: 1920,
                h: 1080,
                duration: 20.,
                sound: true,
            },
            start: 1.,
            end: 14.,
            cursor: 3.,
            speed: 1.5,
            width: 400,
            mute: false,
            masks: vec![[50, 70, 80, 11]],
            crop: Some([30, 50, 800, 420]),
            append: None,
            format: Format::Mp4,
        };
        assert_eq!(plan.dimensions(), (400, 210));
        assert_eq!(plan.filter(), "drawbox=x=50:y=70:w=80:h=11:color=black:t=fill,crop=800:420:30:50:exact=1,scale=400:210:flags=lanczos,setsar=1");
    }
}
