//! Cloud-only entry point. Compile the same argument builder, filters, media
//! reader, process runner and exporter as Studio without an interactive desktop.
#[path = "encode.rs"]
mod encode;
#[path = "process.rs"]
mod process;

use encode::{Format, Info, Plan};
use process::{ffmpeg, run, stage, tool};
use std::{fs, path::PathBuf, sync::atomic::AtomicBool};

struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn publish_never_overwrites_an_existing_file() {
    let temp = Scratch(stage("Publishing").unwrap());
    let source = temp.0.join("source.mp4");
    fs::write(&source, b"new").unwrap();
    let occupied = temp.0.join("fixture.mp4");
    fs::write(&occupied, b"existing").unwrap();
    let saved = process::publish(&source, &temp.0, "mp4").unwrap();
    assert_ne!(saved, occupied);
    assert_eq!(fs::read(occupied).unwrap(), b"existing");
    assert_eq!(fs::read(saved).unwrap(), b"new");
}

#[test]
fn synthetic_media_pipeline() -> Result<(), String> {
    if tool("ffmpeg").is_err() || tool("ffprobe").is_err() {
        eprintln!("Synthetic movie test needs both ffmpeg and ffprobe on PATH.");
        return Ok(());
    }
    let temp = Scratch(stage("SyntheticMedia")?);
    let dir = &temp.0;
    let active = AtomicBool::new(false);
    let primary = dir.join("white source's original.mp4");
    let appended = dir.join("second.mp4");
    run(
        ffmpeg(dir)?
            .args([
                "-f",
                "lavfi",
                "-i",
                "color=white:size=320x240:rate=25:duration=2",
                "-f",
                "lavfi",
                "-i",
                "anullsrc=r=48000:cl=stereo:d=2",
                "-c:v",
                "libx264",
                "-threads",
                "1",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
                "-t",
                "2",
            ])
            .arg(&primary),
        &active,
    )?;
    run(
        ffmpeg(dir)?
            .args([
                "-f",
                "lavfi",
                "-i",
                "color=red:size=160x90:rate=20:duration=1",
                "-c:v",
                "libx264",
                "-threads",
                "1",
                "-pix_fmt",
                "yuv420p",
            ])
            .arg(&appended),
        &active,
    )?;
    let original = fs::read(&primary).unwrap();
    let mut plan = Plan::new(&primary)?;
    assert_eq!((plan.info.w, plan.info.h), (320, 240));
    assert!(plan.info.sound);
    plan.start = 0.2;
    plan.end = 1.7;
    plan.cursor = 0.7;
    plan.speed = 1.5;
    plan.crop = Some([60, 20, 200, 160]);
    plan.masks.push([80, 40, 80, 60]);
    plan.width = 100;
    plan.format = Format::Png;
    let png = image::open(plan.export(&active)?)
        .map_err(process::err)?
        .to_rgba8();
    assert_eq!(png.dimensions(), (100, 80));
    assert!(png.get_pixel(20, 20)[0] < 12);
    assert!(png.get_pixel(70, 50)[0] > 235);
    plan.format = Format::Gif;
    let gif = plan.export(&active)?;
    let meta = Info::read(&gif)?;
    assert!(!meta.sound && (meta.duration - 1.).abs() < 0.2);
    assert!(meta.frame(&gif, 0.2)?.get_pixel(20, 20)[0] < 15);
    plan.format = Format::Mp4;
    plan.mute = true;
    let short = plan.export(&active)?;
    let meta = Info::read(&short)?;
    assert!(!meta.sound && (meta.duration - 1.).abs() < 0.2);
    assert!(meta.frame(&short, 0.5)?.get_pixel(20, 20)[0] < 15);
    plan.mute = false;
    plan.append = Some(appended);
    let combined = plan.export(&active)?;
    let meta = Info::read(&combined)?;
    assert!(meta.sound && (meta.duration - 2.).abs() < 0.25);
    assert_eq!((meta.w, meta.h), (100, 80));
    let red = meta.frame(&combined, 1.55)?;
    assert!(red.get_pixel(50, 40)[0] > 210 && red.get_pixel(50, 40)[1] < 25);
    assert!(plan.export(&AtomicBool::new(true)).is_err());
    assert_eq!(original, fs::read(primary).unwrap());
    Ok(())
}
