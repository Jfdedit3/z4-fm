//! Explicit, bounded backups of local profile data (not credentials or downloaded media).
use anyhow::{Context, Result, ensure};
use std::collections::BTreeMap;
use std::fs;
use std::io::{Cursor, Read, Write};
use std::path::Path;

const FILES: &[&str] = &["app.ron", "offline-playlists.json", "downloads.json", "theme.conf"];
const MARKER: &str = "z4-fm-backup-v1";
const PENDING: &str = "restore-pending.zip";
const MAX_FILE: u64 = 32 * 1024 * 1024;
const MAX_ARCHIVE: u64 = 128 * 1024 * 1024;
type Entries = BTreeMap<String, Vec<u8>>;

fn read_file(path: &Path) -> Result<Option<Vec<u8>>> {
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            ensure!(meta.is_file() && meta.len() <= MAX_FILE, "Unsafe or oversized profile file: {}", path.display());
            let mut bytes = Vec::new();
            fs::File::open(path)?.take(MAX_FILE + 1).read_to_end(&mut bytes)?;
            ensure!(bytes.len() as u64 <= MAX_FILE, "Profile file is too large");
            Ok(Some(bytes))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

fn collect(dir: &Path) -> Result<Entries> {
    let mut entries = Entries::new();
    for &name in FILES {
        if let Some(bytes) = read_file(&dir.join(name))? {
            entries.insert(name.to_owned(), bytes);
        }
    }
    Ok(entries)
}

fn encode(entries: &Entries) -> Result<Vec<u8>> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    zip.start_file(MARKER, options)?;
    zip.write_all(b"1\n")?;
    for (name, bytes) in entries {
        zip.start_file(name.as_str(), options)?;
        zip.write_all(bytes)?;
    }
    let bytes = zip.finish()?.into_inner();
    ensure!(bytes.len() as u64 <= MAX_ARCHIVE, "Backup is too large");
    Ok(bytes)
}

fn decode(bytes: &[u8]) -> Result<Entries> {
    ensure!(bytes.len() as u64 <= MAX_ARCHIVE, "Backup is too large");
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes))?;
    ensure!(zip.len() <= FILES.len() + 1, "Too many backup entries");
    let mut entries = Entries::new();
    let mut marker = false;
    for i in 0..zip.len() {
        let entry = zip.by_index(i)?;
        let name = entry.name()?.into_owned();
        ensure!(!entry.is_dir() && entry.size() <= MAX_FILE, "Invalid or oversized backup entry");
        ensure!(name == MARKER || FILES.contains(&name.as_str()), "Unexpected backup entry: {name}");
        let mut data = Vec::new();
        entry.take(MAX_FILE + 1).read_to_end(&mut data)?;
        ensure!(data.len() as u64 <= MAX_FILE, "Backup entry is too large");
        if name == MARKER {
            ensure!(!marker && data == b"1\n", "Invalid backup version");
            marker = true;
        } else {
            ensure!(entries.insert(name, data).is_none(), "Duplicate backup entry");
        }
    }
    ensure!(marker && !entries.is_empty(), "Not a Z4 FM profile backup");
    Ok(entries)
}

fn read_zip(path: &Path) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    fs::File::open(path)?.take(MAX_ARCHIVE + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= MAX_ARCHIVE, "Backup is too large");
    Ok(bytes)
}

fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    let parent = path.parent().context("Backup path has no parent")?;
    let tmp = parent.join(format!(".z4-fm-{}.tmp", uuid::Uuid::new_v4()));
    let result = (|| -> Result<()> {
        let mut opts = fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut file = opts.open(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, path)?;
        Ok(())
    })();
    if result.is_err() { let _ = fs::remove_file(tmp); }
    result
}

pub fn export_dialog(dir: &Path) -> Result<bool> {
    let Some(path) = rfd::FileDialog::new()
        .set_title(crate::tr!("settings-profile-export"))
        .set_file_name("z4-fm-profile.zip").add_filter("ZIP", &["zip"]).save_file()
    else { return Ok(false); };
    ensure!(path.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip")), "Choose a .zip file");
    let entries = collect(dir)?;
    ensure!(!entries.is_empty(), "No saved profile files yet");
    atomic_write(&path, &encode(&entries)?)?;
    Ok(true)
}

pub fn restore_dialog(dir: &Path) -> Result<bool> {
    let Some(path) = rfd::FileDialog::new()
        .set_title(crate::tr!("settings-profile-restore"))
        .add_filter("ZIP", &["zip"]).pick_file()
    else { return Ok(false); };
    let bytes = read_zip(&path)?;
    decode(&bytes)?;
    let choice = rfd::MessageDialog::new()
        .set_title(crate::tr!("settings-profile-restore"))
        .set_description(crate::tr!("settings-profile-restore-confirm"))
        .set_buttons(rfd::MessageButtons::YesNo).show();
    if choice != rfd::MessageDialogResult::Yes { return Ok(false); }
    fs::create_dir_all(dir)?;
    atomic_write(&dir.join(PENDING), &bytes)?;
    Ok(true)
}

/// Called before any profile settings or playback data are loaded, not while the app
/// is writing them. The previous data is saved before replacing anything.
pub fn apply_pending(dir: &Path) -> Result<()> {
    let pending = dir.join(PENDING);
    if !pending.is_file() { return Ok(()); }
    let id = uuid::Uuid::new_v4();
    let working = dir.join(format!("restore-in-progress-{id}.zip"));
    fs::rename(&pending, &working)?;
    let incoming = decode(&read_zip(&working)?)?;
    let previous = collect(dir)?;
    let recovery = dir.join(format!("pre-restore-{id}.zip"));
    if !previous.is_empty() { atomic_write(&recovery, &encode(&previous)?)?; }

    let mut replaced: Vec<&str> = Vec::new();
    for (name, bytes) in &incoming {
        if let Err(error) = atomic_write(&dir.join(name), bytes) {
            for name in replaced {
                let path = dir.join(name);
                let result = if let Some(bytes) = previous.get(name) {
                    atomic_write(&path, bytes)
                } else {
                    fs::remove_file(&path).map_err(Into::into)
                };
                if let Err(e) = result { log::error!("profile rollback failed for {name}: {e:#}"); }
            }
            return Err(error).with_context(|| format!("Restore failed; recovery: {}", recovery.display()));
        }
        replaced.push(name.as_str());
    }
    fs::remove_file(working)?;
    log::info!("Profile restored; previous files: {}", recovery.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn test_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("z4-fm-backup-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn backup_round_trip_and_restore_preserve_secrets() {
        let dir = test_dir();
        fs::write(dir.join("app.ron"), "old").unwrap();
        fs::write(dir.join("google.secret"), "private").unwrap();
        let old = collect(&dir).unwrap();
        assert_eq!(old.len(), 1);
        assert_eq!(decode(&encode(&old).unwrap()).unwrap(), old);
        let mut new = Entries::new();
        new.insert("app.ron".into(), b"new".to_vec());
        atomic_write(&dir.join(PENDING), &encode(&new).unwrap()).unwrap();
        apply_pending(&dir).unwrap();
        assert_eq!(fs::read(dir.join("app.ron")).unwrap(), b"new");
        assert_eq!(fs::read(dir.join("google.secret")).unwrap(), b"private");
        assert!(!dir.join(PENDING).exists());
        let recovery = fs::read_dir(&dir).unwrap().filter_map(|e| e.ok()).find(|e| {
            e.file_name().to_string_lossy().starts_with("pre-restore-")
        }).unwrap().path();
        assert_eq!(decode(&read_zip(&recovery).unwrap()).unwrap(), old);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn unexpected_paths_are_rejected() {
        let mut entries = Entries::new();
        entries.insert("../outside".into(), b"bad".to_vec());
        assert!(decode(&encode(&entries).unwrap()).is_err());
    }
}
