/// Migrate data from a previous ytm-rs installation to z4-fm.
/// Called at startup, before the app initializes.
pub fn migrate_ytm_rs() {
    let home = match std::env::var("USERPROFILE") {
        Ok(h) => h,
        Err(_) => return,
    };
    let old_dir = std::path::Path::new(&home).join("AppData").join("Roaming").join("ytm-rs");
    let new_dir = std::path::Path::new(&home).join("AppData").join("Roaming").join("z4-fm");
    migrate_dir(&old_dir, &new_dir);
}

fn migrate_dir(src: &std::path::Path, dst: &std::path::Path) {
    if !src.exists() {
        return;
    }
    if !dst.exists() {
        std::fs::create_dir_all(dst).ok();
    }
    // Copy files that don't already exist in the new location.
    if let Ok(entries) = std::fs::read_dir(src) {
        for entry in entries.flatten() {
            let from = entry.path();
            let to = dst.join(entry.file_name());
            if !to.exists() {
                if from.is_dir() {
                    copy_dir_recursive(&from, &to).ok();
                } else {
                    std::fs::copy(&from, &to).ok();
                }
            }
        }
    }
    log::info!("Migrated ytm-rs data from {} to {}", src.display(), dst.display());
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