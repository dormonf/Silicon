//! Swap the four portable files only after the signed ZIP has been verified.
use std::{
    fs,
    io::{self, Cursor, Read},
    path::{Path, PathBuf},
    time::SystemTime,
};

// Replace the launcher last. Never derive a destination path from a ZIP name.
const FILES: [&str; 4] = [
    "Start here.txt",
    "THIRD-PARTY-NOTICES.txt",
    "Silicon.Studio.exe",
    "Silicon.exe",
];
const MAX_FILE: u64 = 64 * 1024 * 1024;

fn plain(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return false; // FILE_ATTRIBUTE_REPARSE_POINT, including junctions.
        }
    }
    !meta.is_symlink()
}

fn check_directory(path: &Path) -> io::Result<()> {
    if !path.is_absolute()
        || path
            .components()
            .any(|c| c == std::path::Component::ParentDir)
    {
        return Err(io::Error::other("Invalid application directory"));
    }
    for dir in path.ancestors().filter(|p| p.is_absolute()) {
        let meta = fs::symlink_metadata(dir)?;
        if !plain(&meta) || !meta.is_dir() {
            return Err(io::Error::other("Use a local folder without links"));
        }
    }
    Ok(())
}

#[must_use = "Dropping the replacement rolls back the update"]
pub(super) struct Replacement {
    stage: PathBuf,
    // Each destination is recorded immediately after moving its original.
    changed: Vec<(PathBuf, Option<PathBuf>)>,
}

impl Replacement {
    pub(super) fn commit(mut self) {
        if check_directory(&self.stage).is_err() {
            self.changed.clear();
            return;
        }
        for (_, backup) in self.changed.drain(..) {
            if let Some(path) = backup {
                let _ = fs::remove_file(path);
            }
        }
    }
}

impl Drop for Replacement {
    fn drop(&mut self) {
        if check_directory(&self.stage).is_err() {
            return;
        }
        for (dest, backup) in self.changed.iter().rev() {
            if let Some(path) = backup {
                // Keep the original in the staging folder if restoration fails.
                let _ = fs::rename(path, dest);
            } else {
                let _ = fs::remove_file(dest);
            }
        }
        for name in FILES {
            let _ = fs::remove_file(self.stage.join(name));
        }
        let _ = fs::remove_dir(&self.stage);
    }
}

fn unpack(stage: &Path, bytes: &[u8]) -> io::Result<()> {
    let invalid = || io::Error::other("Unexpected Silicon ZIP contents");
    // ZipArchive indexes by name, hiding duplicates. Our small, single-volume
    // packages have a standard 22-byte end record and no ZIP comment.
    let end = &bytes[bytes.len().saturating_sub(22)..];
    if end.len() != 22
        || &end[..8] != b"PK\x05\x06\0\0\0\0"
        || u16::from_le_bytes([end[8], end[9]]) as usize != FILES.len()
        || end[8..10] != end[10..12]
        || end[20..] != [0, 0]
    {
        return Err(invalid());
    }
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes))?;
    if zip.len() != FILES.len() {
        return Err(invalid());
    }
    for name in FILES {
        let member = zip.by_name(name)?;
        let size = member.size();
        // A DOS reparse point is not represented by ZipFile::unix_mode.
        let attributes = member.central_header_start() as usize + 38;
        let dos = bytes.get(attributes..attributes + 2).ok_or_else(invalid)?;
        if !member.is_file()
            || u16::from_le_bytes([dos[0], dos[1]]) & 0x400 != 0
            || member.name_raw() != name.as_bytes()
            || !(1..=MAX_FILE).contains(&size)
            || !matches!(member.unix_mode().unwrap_or(0) & 0o170000, 0 | 0o100000)
        {
            return Err(invalid());
        }
        let mut output = fs::File::create_new(stage.join(name))?;
        if io::copy(&mut member.take(size + 1), &mut output)? != size {
            return Err(invalid());
        }
        output.sync_all()?;
    }
    Ok(())
}

pub(super) fn apply(home: &Path, zip: &[u8]) -> Result<Replacement, String> {
    replace(home, zip).map_err(|e| format!("Could not update the portable installation. {e}"))
}

fn replace(home: &Path, zip: &[u8]) -> io::Result<Replacement> {
    check_directory(home)?;
    let stamp = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let stage = home.join(format!(".silicon-{}-{stamp}", std::process::id()));
    fs::create_dir(&stage)?;
    let mut swap = Replacement {
        stage,
        changed: Vec::with_capacity(FILES.len()),
    };
    unpack(&swap.stage, zip)?;
    check_directory(&swap.stage)?;
    for name in FILES {
        let dest = home.join(name);
        let backup = match fs::symlink_metadata(&dest) {
            Ok(meta) if meta.is_file() && plain(&meta) => {
                let old = swap.stage.join(format!("{name}.old"));
                fs::rename(&dest, &old)?;
                Some(old)
            }
            Ok(_) => return Err(io::Error::other("Unexpected file type in Silicon folder")),
            Err(e) if e.kind() == io::ErrorKind::NotFound && name.ends_with(".txt") => None,
            Err(e) => return Err(e),
        };
        swap.changed.push((dest.clone(), backup));
        fs::rename(swap.stage.join(name), dest)?;
    }
    Ok(swap)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::{write::SimpleFileOptions, ZipWriter};

    fn package(names: &[&str], link: bool) -> Vec<u8> {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        for &name in names {
            if link && name == FILES[2] {
                zip.add_symlink(name, "other", SimpleFileOptions::default())
                    .unwrap();
            } else {
                zip.start_file(name, SimpleFileOptions::default()).unwrap();
                zip.write_all(b"new").unwrap();
            }
        }
        zip.finish().unwrap().into_inner()
    }

    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
            let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let root = std::env::temp_dir()
                .canonicalize()
                .unwrap()
                .join(format!("silicon-portable-{}-{n}", std::process::id()));
            fs::create_dir(&root).unwrap();
            for name in FILES.into_iter().chain(["personal.png"]) {
                fs::write(root.join(name), b"old").unwrap();
            }
            Self(root)
        }
        fn check(&self, expected: &[u8]) {
            assert_eq!(fs::read_dir(&self.0).unwrap().count(), FILES.len() + 1);
            assert_eq!(fs::read(self.0.join("personal.png")).unwrap(), b"old");
            for name in FILES {
                assert_eq!(fs::read(self.0.join(name)).unwrap(), expected);
            }
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn commit_only_after_relaunch() {
        let home = Fixture::new();
        let bytes = package(&FILES, false);
        drop(apply(&home.0, &bytes).unwrap());
        home.check(b"old");
        apply(&home.0, &bytes).unwrap().commit();
        home.check(b"new");
    }

    #[test]
    fn failed_last_swap_restores_files_and_missing_guide() {
        let home = Fixture::new();
        fs::remove_file(home.0.join(FILES[0])).unwrap();
        fs::remove_file(home.0.join(FILES[3])).unwrap();
        fs::create_dir(home.0.join(FILES[3])).unwrap();
        assert!(apply(&home.0, &package(&FILES, false)).is_err());
        assert!(!home.0.join(FILES[0]).exists());
        assert!(home.0.join(FILES[3]).is_dir());
        for name in &FILES[1..3] {
            assert_eq!(fs::read(home.0.join(name)).unwrap(), b"old");
        }
    }

    #[test]
    fn reject_unexpected_names_links_and_duplicate_members() {
        let home = Fixture::new();
        let mut bad = FILES;
        bad[1] = "../outside.txt";
        let mut names = FILES.to_vec();
        names.push("silicon.exe");
        let mut duplicate = package(&names, false);
        for i in 0..duplicate.len() - 10 {
            if duplicate[i..].starts_with(b"silicon.exe") {
                duplicate[i] = b'S';
            }
        }
        for bytes in [
            package(&bad, false),
            package(&FILES, true),
            duplicate,
            vec![],
        ] {
            assert!(apply(&home.0, &bytes).is_err());
            home.check(b"old");
        }
    }

    #[test]
    fn reject_reparse_attributes_and_oversized_files() {
        let home = Fixture::new();
        let bytes = package(&FILES, false);
        let mut zip = zip::ZipArchive::new(Cursor::new(&bytes)).unwrap();
        let entry = zip.by_name(FILES[0]).unwrap().central_header_start() as usize;
        let mut reparse = bytes.clone();
        reparse[entry + 39] |= 0x04;
        let mut large = bytes.clone();
        large[entry + 24..entry + 28].copy_from_slice(&(MAX_FILE as u32 + 1).to_le_bytes());
        for invalid in [reparse, large] {
            assert!(apply(&home.0, &invalid).is_err());
            home.check(b"old");
        }
    }
}
