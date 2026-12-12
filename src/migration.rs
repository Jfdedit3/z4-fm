/// Migrate data from a previous ytm-rs installation to z4-fm.
/// Called at startup, before the app initializes.
/// Uses a marker file to prevent re-migration on subsequent runs.
pub fn migrate_ytm_rs() {
    let home = match std::env::var("USERPROFILE") {
        Ok(h) => h,
        Err(e) => {
            log::warn!("migration: cannot get USERPROFILE: {e}");
            return;
        }
    };
    let old_dir = std::path::Path::new(&home).join("AppData").join("Roaming").join("ytm-rs");
    let new_dir = std::path::Path::new(&home).join("AppData").join("Roaming").join("z4-fm");
    let marker = new_dir.join(".migrated_from_ytm-rs");

    // Skip if already migrated.
    if marker.exists() {
        log::info!("migration: already migrated, skipping");
        return;
    }
    // Skip if old ytm-rs data doesn't exist.
    if !old_dir.exists() {
        log::info!("migration: no ytm-rs data found, skipping");
        return;
    }

    log::info!("migration: migrating ytm-rs data from {} to {}", old_dir.display(), new_dir.display());

    if let Err(e) = migrate_dir(&old_dir, &new_dir) {
        log::warn!("migration failed: {e}");
        return;
    }

    // Write marker so we don't re-migrate next time.
    if let Err(e) = std::fs::write(&marker, "") {
        log::warn!("migration: could not write marker: {e}");
    }
}

fn migrate_dir(src: &std::path::Path, dst: &std::path::Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    let entries = std::fs::read_dir(src)?;
    for entry in entries {
        let entry = entry?;
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if !to.exists() {
            if from.is_dir() {
                copy_dir_recursive(&from, &to)?;
                log::info!("migration: copied directory {}", from.display());
            } else {
                std::fs::copy(&from, &to)?;
                log::info!("migration: copied file {}", from.display());
            }
        }
    }
    Ok(())
}

fn copy_dir_recursive(src: &std::path::Path, dst: &std::path::Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if from.is_dir() {
            copy_dir_recursive(&from, &to)?;
        } else {
            std::fs::copy(&from, &to)?;
        }
    }
    Ok(())
}