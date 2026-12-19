//! Detection of published directory releases (#541).
//!
//! A release is the single JSON file at the configured `updateSourcePath`. Its
//! identity is the SHA-256 of the file contents, so republishing identical
//! content is never reported as new and a USB copy that changes mtime is not
//! either. Only that one file is ever read; no directory is listed.

use std::path::{Component, Path, PathBuf};

use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::{
    contacts_settings::{self, MAX_JSON_FILE_SIZE_BYTES},
    data_paths::ManagedPaths,
    fs_json,
};

/// Rejects a source path that cannot be a published release. `backup_directory`
/// is never an update source, so equal-or-inside paths are refused after
/// resolving symlinks.
pub fn validate_source_path(source: &Path, backup_directory: &Path) -> Result<(), String> {
    if !source.is_absolute() {
        return Err("update source path must be absolute".to_owned());
    }
    if source.extension().is_none_or(|extension| extension != "json") {
        return Err("update source path must end in .json".to_owned());
    }
    let source = resolve_lenient(source);
    let backup_directory = resolve_lenient(backup_directory);
    if source.starts_with(&backup_directory) {
        return Err("update source path cannot be inside the backup directory".to_owned());
    }
    Ok(())
}

/// Canonicalizes the longest existing ancestor and appends the rest, so a path
/// that does not exist yet still resolves through any symlinked parent.
fn resolve_lenient(path: &Path) -> PathBuf {
    let mut existing = path;
    let mut missing: Vec<&std::ffi::OsStr> = Vec::new();
    loop {
        if let Ok(canonical) = existing.canonicalize() {
            let mut resolved = canonical;
            for part in missing.iter().rev() {
                resolved.push(part);
            }
            return normalize(&resolved);
        }
        match (existing.parent(), existing.file_name()) {
            (Some(parent), Some(name)) => {
                missing.push(name);
                existing = parent;
            }
            _ => return normalize(path),
        }
    }
}

fn normalize(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::ParentDir => { normalized.pop(); }
            Component::CurDir => {}
            other => normalized.push(other.as_os_str()),
        }
    }
    normalized
}

fn release_id(contents: &[u8]) -> String {
    format!("{:x}", Sha256::digest(contents))
}

/// Reports whether the configured source holds a release this installation has
/// not applied. Source problems are a status, not an error: an unreachable
/// share is routine and must not interrupt the user.
pub fn check_release(paths: &ManagedPaths) -> Result<Value, String> {
    let (_, backup_directory, settings) =
        contacts_settings::configured_paths(paths).map_err(|error| error.to_string())?;
    let Some(source) = settings.get("updateSourcePath").and_then(Value::as_str) else {
        return Ok(json!({ "status": "not-configured" }));
    };
    let source = Path::new(source);
    if let Err(message) = validate_source_path(source, &backup_directory) {
        return Ok(json!({ "status": "unavailable", "message": message }));
    }
    let contents = match fs_json::read_file_up_to(source, MAX_JSON_FILE_SIZE_BYTES) {
        Ok(contents) => contents,
        Err(_) => return Ok(json!({ "status": "unavailable", "message": "update source cannot be read" })),
    };
    let release = release_id(&contents);
    let status = if settings.get("appliedRelease").and_then(Value::as_str) == Some(release.as_str()) {
        "up-to-date"
    } else {
        "available"
    };
    Ok(json!({ "status": status, "release": release }))
}

#[cfg(test)]
mod tests {
    use std::{fs, path::PathBuf, sync::atomic::{AtomicU64, Ordering}};

    use serde_json::{json, Value};

    use super::{check_release, release_id, validate_source_path};
    use crate::{contacts_settings, data_paths::ManagedPaths};

    static SEQUENCE: AtomicU64 = AtomicU64::new(0);

    fn temp_root() -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "hospiagenda-update-{}-{}",
            std::process::id(),
            SEQUENCE.fetch_add(1, Ordering::Relaxed),
        ));
        fs::create_dir_all(&root).unwrap();
        root
    }

    fn paths_with(extra: Value) -> ManagedPaths {
        let paths = crate::data_paths::managed_paths(&temp_root().join("app"));
        fs::create_dir_all(&paths.data_directory).unwrap();
        fs::create_dir_all(&paths.backup_directory).unwrap();
        let mut settings = contacts_settings::default_settings(&paths);
        for (key, value) in extra.as_object().unwrap() {
            settings[key] = value.clone();
        }
        contacts_settings::write_settings(&paths.settings_file_path, &settings).unwrap();
        contacts_settings::write_contacts(&paths.contacts_file_path, &contacts_settings::default_contacts()).unwrap();
        paths
    }

    fn publish(contents: &str) -> PathBuf {
        let source = temp_root().join("published.json");
        fs::write(&source, contents).unwrap();
        source
    }

    #[test]
    fn unconfigured_source_reports_not_configured() {
        let paths = paths_with(json!({}));
        assert_eq!(check_release(&paths).unwrap()["status"], "not-configured");
    }

    #[test]
    fn unapplied_release_is_available_with_its_content_hash() {
        let source = publish("{\"a\":1}");
        let paths = paths_with(json!({ "updateSourcePath": source }));
        let result = check_release(&paths).unwrap();
        assert_eq!(result["status"], "available");
        assert_eq!(result["release"], release_id(b"{\"a\":1}"));
    }

    #[test]
    fn applied_release_is_not_reported_as_new_but_changed_content_is() {
        let source = publish("{\"a\":1}");
        let paths = paths_with(json!({
            "updateSourcePath": source,
            "appliedRelease": release_id(b"{\"a\":1}"),
        }));
        assert_eq!(check_release(&paths).unwrap()["status"], "up-to-date");
        fs::write(&source, "{\"a\":2}").unwrap();
        assert_eq!(check_release(&paths).unwrap()["status"], "available");
    }

    #[test]
    fn missing_source_is_unavailable_not_an_error() {
        let missing = temp_root().join("gone.json");
        let paths = paths_with(json!({ "updateSourcePath": missing }));
        assert_eq!(check_release(&paths).unwrap()["status"], "unavailable");
    }

    #[test]
    fn source_inside_the_backup_directory_is_never_read() {
        let paths = paths_with(json!({}));
        let inside = paths.backup_directory.join("contacts-backup.json");
        fs::write(&inside, "{}").unwrap();
        assert!(validate_source_path(&inside, &paths.backup_directory).is_err());

        let mut settings = contacts_settings::read_settings(&paths.settings_file_path).unwrap();
        settings["updateSourcePath"] = json!(inside);
        contacts_settings::write_settings(&paths.settings_file_path, &settings).unwrap();
        assert_eq!(check_release(&paths).unwrap()["status"], "unavailable");
    }

    #[test]
    fn backup_directory_itself_and_dot_dot_escapes_are_rejected() {
        let paths = paths_with(json!({}));
        let sneaky = paths.backup_directory.join("..").join("backups").join("x.json");
        assert!(validate_source_path(&sneaky, &paths.backup_directory).is_err());
        let outside = temp_root().join("x.json");
        assert!(validate_source_path(&outside, &paths.backup_directory).is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn symlink_into_the_backup_directory_is_rejected() {
        let paths = paths_with(json!({}));
        let link_dir = temp_root().join("link");
        std::os::unix::fs::symlink(&paths.backup_directory, &link_dir).unwrap();
        assert!(validate_source_path(&link_dir.join("x.json"), &paths.backup_directory).is_err());
    }

    #[test]
    fn relative_and_non_json_sources_are_rejected() {
        let backup = temp_root();
        assert!(validate_source_path(std::path::Path::new("release.json"), &backup).is_err());
        assert!(validate_source_path(&temp_root().join("release.txt"), &backup).is_err());
    }

    fn editable_with_source(paths: &ManagedPaths, source: Option<&std::path::Path>) -> Value {
        let mut editable = contacts_settings::editable_settings(
            &contacts_settings::read_settings(&paths.settings_file_path).unwrap(),
        );
        if let Some(source) = source {
            editable["updateSourcePath"] = json!(source);
        }
        editable
    }

    #[test]
    fn saving_settings_persists_the_source_and_keeps_the_applied_release() {
        let applied = release_id(b"applied");
        let paths = paths_with(json!({ "appliedRelease": applied }));
        let source = publish("{}");
        let (saved, _) = crate::save_settings_at_paths(&paths, &editable_with_source(&paths, Some(&source))).unwrap();
        assert_eq!(saved["updateSourcePath"], json!(source));
        assert!(saved.get("appliedRelease").is_none(), "appliedRelease is not editable");
        let persisted = contacts_settings::read_settings(&paths.settings_file_path).unwrap();
        assert_eq!(persisted["appliedRelease"], json!(applied));
    }

    #[test]
    fn saving_a_source_inside_the_backup_directory_is_refused_and_empty_clears_it() {
        let paths = paths_with(json!({}));
        let inside = paths.backup_directory.join("x.json");
        assert!(crate::save_settings_at_paths(&paths, &editable_with_source(&paths, Some(&inside))).is_err());

        let source = publish("{}");
        crate::save_settings_at_paths(&paths, &editable_with_source(&paths, Some(&source))).unwrap();
        let mut cleared = editable_with_source(&paths, None);
        cleared["updateSourcePath"] = json!("  ");
        let (saved, _) = crate::save_settings_at_paths(&paths, &cleared).unwrap();
        assert!(saved.get("updateSourcePath").is_none());
    }
}
