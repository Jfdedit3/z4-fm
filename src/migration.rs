//! Keep existing profiles in place. New profiles use the branded directory.
use std::path::PathBuf;

/// An existing legacy profile is authoritative: previous versions still wrote there,
/// even if an earlier migration attempt also made a stale copy in the branded folder.
/// Never move or delete the original profile, and never merge two live profiles.
pub fn default_data_dir() -> PathBuf {
    let legacy = directories::ProjectDirs::from("", "", "ytm-rs").map(|d| d.data_dir().to_path_buf());
    let branded = directories::ProjectDirs::from("", "", "z4-fm").map(|d| d.data_dir().to_path_buf());
    choose_profile(legacy, branded)
}

fn choose_profile(legacy: Option<PathBuf>, branded: Option<PathBuf>) -> PathBuf {
    if let Some(old) = legacy.filter(|p| p.exists()) {
        old
    } else {
        branded.unwrap_or_else(|| PathBuf::from("data"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn old_profile_wins_and_new_install_uses_brand() {
        let root = std::env::temp_dir().join(format!("z4-fm-migration-{}", uuid::Uuid::new_v4()));
        let old = root.join("ytm-rs");
        let new = root.join("z4-fm");
        assert_eq!(choose_profile(Some(old.clone()), Some(new.clone())), new);
        std::fs::create_dir_all(&old).unwrap();
        std::fs::create_dir_all(&new).unwrap();
        std::fs::write(old.join("app.ron"), "original").unwrap();
        assert_eq!(choose_profile(Some(old.clone()), Some(new)), old);
        assert_eq!(std::fs::read_to_string(old.join("app.ron")).unwrap(), "original");
        std::fs::remove_dir_all(root).unwrap();
    }
}
