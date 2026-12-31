#[cfg(windows)]
use super::super::data_dir;
#[cfg(windows)]
use crate::{output, profile::Profile};
#[cfg(windows)]
use std::os::windows::{io::AsRawHandle, process::CommandExt};
use std::{
    env,
    fs::{self, File, OpenOptions},
    io::{self, Read},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
#[cfg(windows)]
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE},
    System::JobObjects::*,
};

fn executable(name: &str) -> Result<PathBuf, String> {
    let mut dirs = Vec::new();
    if let Some(parent) = env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_owned))
    {
        dirs.push(parent);
    }
    if let Some(path) = env::var_os("PATH") {
        dirs.extend(env::split_paths(&path).filter(|p| p.is_absolute()));
    }
    #[cfg(windows)]
    if let Some(local) = env::var_os("LOCALAPPDATA") {
        let winget = PathBuf::from(local).join("Microsoft").join("WinGet");
        dirs.push(winget.join("Links"));
        let packages = winget
            .join("Packages")
            .join("Gyan.FFmpeg_Microsoft.Winget.Source_8wekyb3d8bbwe");
        if let Ok(children) = fs::read_dir(packages) {
            dirs.extend(children.flatten().map(|d| d.path().join("bin")));
        }
    }
    dirs.into_iter()
        .map(|p| p.join(format!("{name}{}", env::consts::EXE_SUFFIX)))
        .find(|p| p.is_file())
        .ok_or_else(|| format!("Install FFmpeg with {name}.exe on PATH, then restart Silicon."))
}

pub fn tool(name: &str) -> Result<Command, String> {
    let mut cmd = Command::new(executable(name)?);
    #[cfg(windows)]
    cmd.creation_flags(0x08000000);
    cmd.stdin(Stdio::null())
        .stderr(Stdio::piped())
        .stdout(Stdio::null());
    Ok(cmd)
}

pub fn ffmpeg(stage: &Path) -> Result<Command, String> {
    let mut cmd = tool("ffmpeg")?;
    cmd.current_dir(stage)
        .args(["-hide_banner", "-loglevel", "error", "-n"]);
    Ok(cmd)
}

// A process started for screen capture must not outlive its visible controller.
#[cfg(windows)]
struct Job(HANDLE);
#[cfg(windows)]
impl Drop for Job {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}

#[cfg(windows)]
impl Job {
    fn attach(child: &Child) -> io::Result<Self> {
        unsafe {
            let handle = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if handle.is_null() {
                return Err(io::Error::last_os_error());
            }
            let job = Self(handle);
            let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            if SetInformationJobObject(
                handle,
                JobObjectExtendedLimitInformation,
                (&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                std::mem::size_of_val(&info) as u32,
            ) == 0
                || AssignProcessToJobObject(handle, child.as_raw_handle()) == 0
            {
                return Err(io::Error::last_os_error());
            }
            Ok(job)
        }
    }
}

pub struct Process {
    pub child: Child,
    #[cfg(windows)]
    _job: Job,
    error: Option<thread::JoinHandle<Vec<u8>>>,
}
impl Process {
    pub fn spawn(cmd: &mut Command) -> Result<Self, String> {
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("Could not start FFmpeg. {e}"))?;
        #[cfg(windows)]
        let job = Job::attach(&child).map_err(|e| {
            let _ = child.kill();
            let _ = child.wait();
            format!("Cannot bind the encoder to the Silicon window. {e}")
        })?;
        let mut stderr = child.stderr.take().ok_or("No error stream from FFmpeg.")?;
        let error = thread::spawn(move || {
            let mut bytes = Vec::new();
            let mut block = [0; 4096];
            while let Ok(n) = stderr.read(&mut block) {
                if n == 0 {
                    break;
                }
                if bytes.len() > 131_072 {
                    bytes.drain(..8192);
                }
                bytes.extend_from_slice(&block[..n]);
            }
            bytes
        });
        Ok(Self {
            child,
            #[cfg(windows)]
            _job: job,
            error: Some(error),
        })
    }
    pub fn diagnostics(&mut self) -> String {
        let bytes = self
            .error
            .take()
            .and_then(|h| h.join().ok())
            .unwrap_or_default();
        let msg = String::from_utf8_lossy(&bytes);
        if msg.trim().is_empty() {
            "The encoder ended before it could write the clip.".into()
        } else {
            msg.trim().to_owned()
        }
    }
    pub fn wait(&mut self, cancel: &AtomicBool, timeout: Option<Duration>) -> Result<(), String> {
        let start = Instant::now();
        loop {
            if let Some(exit) = self.child.try_wait().map_err(err)? {
                return if exit.success() {
                    Ok(())
                } else {
                    Err(self.diagnostics())
                };
            }
            if cancel.load(Ordering::Relaxed) {
                return Err("Export cancelled.".into());
            }
            if timeout.is_some_and(|limit| start.elapsed() > limit) {
                return Err("The encoder stopped responding.".into());
            }
            thread::sleep(Duration::from_millis(35));
        }
    }
}
impl Drop for Process {
    fn drop(&mut self) {
        if !matches!(self.child.try_wait(), Ok(Some(_))) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

pub fn run(cmd: &mut Command, cancel: &AtomicBool) -> Result<(), String> {
    if cancel.load(Ordering::Relaxed) {
        return Err("Export cancelled.".into());
    }
    #[cfg(all(test, not(windows)))]
    {
        // Tiny synthetic clips should finish quickly even on a single-core VM.
        let output = cmd.get_args().last().unwrap_or_default().to_owned();
        eprintln!("Encoding test fixture {output:?}");
        let started = Instant::now();
        Process::spawn(cmd)?
            .wait(cancel, Some(Duration::from_secs(45)))
            .map_err(|e| {
                format!(
                    "{output:?} after {:.2}s: {e}",
                    started.elapsed().as_secs_f32()
                )
            })
    }
    #[cfg(not(all(test, not(windows))))]
    Process::spawn(cmd)?.wait(cancel, None)
}

// Drain stdout concurrently and cap it even if a malformed input lies about its dimensions.
pub fn read(cmd: &mut Command, limit: usize, seconds: u64) -> Result<Vec<u8>, String> {
    let mut process = Process::spawn(cmd.stdout(Stdio::piped()))?;
    let mut pipe = process.child.stdout.take().ok_or("No video stream.")?;
    let reader = thread::spawn(move || {
        let mut bytes = Vec::new();
        (&mut pipe).take(limit as u64 + 1).read_to_end(&mut bytes)?;
        Ok::<_, io::Error>(bytes)
    });
    process.wait(&AtomicBool::new(false), Some(Duration::from_secs(seconds)))?;
    let bytes = reader
        .join()
        .map_err(|_| "Could not read the movie.")?
        .map_err(err)?;
    if bytes.len() > limit {
        return Err("The movie frame is too large.".into());
    }
    Ok(bytes)
}

pub fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

pub fn stage(category: &str) -> Result<PathBuf, String> {
    #[cfg(windows)]
    let root = data_dir().join(category);
    #[cfg(not(windows))]
    let root = env::temp_dir().join(format!("silicon-test-{category}"));
    fs::create_dir_all(&root).map_err(err)?;
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(err)?
        .as_nanos();
    let p = root.join(format!("{}-{nanos}", std::process::id()));
    fs::create_dir(&p).map_err(err)?;
    Ok(p)
}

pub fn publish(source: &Path, folder: &Path, ext: &str) -> Result<PathBuf, String> {
    let mut reader = File::open(source).map_err(err)?;
    if reader.metadata().map_err(err)?.len() == 0 {
        return Err("The encoder produced an empty file.".into());
    }
    fs::create_dir_all(folder).map_err(err)?;
    #[cfg(windows)]
    let dir = data_dir();
    #[cfg(windows)]
    let stem =
        output::LocalTime::now().file_name(&Profile::load(&dir).unwrap_or_default().pattern)?;
    #[cfg(not(windows))]
    let stem = "fixture";
    for n in 0..10000 {
        let target = folder.join(if n == 0 {
            format!("{stem}.{ext}")
        } else {
            format!("{stem}-{n}.{ext}")
        });
        let mut writer = match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&target)
        {
            Ok(f) => f,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(err(e)),
        };
        let copied = io::copy(&mut reader, &mut writer).and_then(|_| writer.sync_all());
        drop(writer);
        if let Err(e) = copied {
            let _ = fs::remove_file(&target);
            return Err(err(e));
        }
        #[cfg(windows)]
        let _ = output::mark_owned(&dir, &target);
        return Ok(target);
    }
    Err("Choose a different file name pattern in Settings.".into())
}

pub fn concat(stage: &Path, clips: &[String], cancel: &AtomicBool) -> Result<(), String> {
    // The list contains our generated basenames only. User paths are always Command arguments.
    let list: String = clips.iter().map(|name| format!("file {name}\n")).collect();
    fs::write(stage.join("clips.txt"), list).map_err(err)?;
    run(
        ffmpeg(stage)?.args([
            "-f",
            "concat",
            "-safe",
            "1",
            "-i",
            "clips.txt",
            "-c",
            "copy",
            "-movflags",
            "+faststart",
            "result.mp4",
        ]),
        cancel,
    )
}
