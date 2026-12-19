//! Detection of published directory releases (#541).
//!
//! A release is the single JSON file at the configured `updateSourcePath`. Its
//! identity is the SHA-256 of the file contents, so republishing identical
//! content is never reported as new and a USB copy that changes mtime is not
//! either. Only that one file is ever read; no directory is listed.

use std::{
    path::{Component, Path, PathBuf},
    sync::Mutex,
};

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

enum Source {
    NotConfigured,
    Unavailable(String),
    Found { path: PathBuf, release: String, applied: bool },
}

fn read_source(paths: &ManagedPaths) -> Result<Source, String> {
    let (_, backup_directory, settings) =
        contacts_settings::configured_paths(paths).map_err(|error| error.to_string())?;
    let Some(source) = settings.get("updateSourcePath").and_then(Value::as_str) else {
        return Ok(Source::NotConfigured);
    };
    let source = PathBuf::from(source);
    if let Err(message) = validate_source_path(&source, &backup_directory) {
        return Ok(Source::Unavailable(message));
    }
    let contents = match fs_json::read_file_up_to(&source, MAX_JSON_FILE_SIZE_BYTES) {
        Ok(contents) => contents,
        Err(_) => return Ok(Source::Unavailable("update source cannot be read".to_owned())),
    };
    let release = release_id(&contents);
    let applied = settings.get("appliedRelease").and_then(Value::as_str) == Some(release.as_str());
    Ok(Source::Found { path: source, release, applied })
}

/// Reports whether the configured source holds a release this installation has
/// not applied. Source problems are a status, not an error: an unreachable
/// share is routine and must not interrupt the user.
pub fn check_release(paths: &ManagedPaths) -> Result<Value, String> {
    Ok(match read_source(paths)? {
        Source::NotConfigured => json!({ "status": "not-configured" }),
        Source::Unavailable(message) => json!({ "status": "unavailable", "message": message }),
        Source::Found { release, applied, .. } => {
            json!({ "status": if applied { "up-to-date" } else { "available" }, "release": release })
        }
    })
}

/// The existing JSON preview and confirmation flow (#561). Applying a release
/// goes through it so validation, staging and the write itself are not
/// duplicated here.
pub trait JsonImportFlow {
    /// Stages the file at `source` and returns the preview, including its import token.
    fn preview(&self, source: &Path) -> Result<Value, String>;
    /// Applies the staged import and returns the result the renderer reloads from.
    fn confirm(&self, import_token: &str) -> Result<Value, String>;
}

/// Stand-in until the Rust JSON import commands exist.
pub struct JsonImportUnavailable;

impl JsonImportFlow for JsonImportUnavailable {
    fn preview(&self, _source: &Path) -> Result<Value, String> {
        Err("JSON import is not available yet".to_owned())
    }

    fn confirm(&self, _import_token: &str) -> Result<Value, String> {
        Err("JSON import is not available yet".to_owned())
    }
}

/// Previews the unapplied release through the JSON import flow. The release id
/// is read before and after staging so a file swapped meanwhile is refused
/// instead of being recorded under the wrong identity.
pub fn preview_release(paths: &ManagedPaths, flow: &impl JsonImportFlow) -> Result<Value, String> {
    let Source::Found { path, release, applied: false } = read_source(paths)? else {
        return Err("there is no unapplied directory release".to_owned());
    };
    let preview = flow.preview(&path)?;
    match read_source(paths)? {
        Source::Found { release: after, .. } if after == release => {}
        _ => return Err("the directory release changed while it was being previewed".to_owned()),
    }
    Ok(json!({ "release": release, "preview": preview }))
}

/// Applies a previewed release: safety backup first, then the confirmed import,
/// and only after both succeed the release is recorded as applied.
pub fn apply_release(
    paths: &ManagedPaths,
    write_lock: &Mutex<()>,
    flow: &impl JsonImportFlow,
    backup: impl FnOnce() -> Result<(), String>,
    release: &str,
    import_token: &str,
) -> Result<Value, String> {
    if release.len() != 64 || !release.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f')) {
        return Err("release id is not a SHA-256 digest".to_owned());
    }
    backup()?;
    let result = flow.confirm(import_token)?;
    let _guard = write_lock.lock().map_err(|_| "contact write lock failed".to_owned())?;
    record_applied_release(paths, release)
        .map_err(|error| format!("the directory release was imported but could not be recorded: {error}"))?;
    Ok(result)
}

fn record_applied_release(paths: &ManagedPaths, release: &str) -> Result<(), String> {
    let mut settings = contacts_settings::read_managed_settings(paths).map_err(|error| error.to_string())?;
    settings["appliedRelease"] = Value::String(release.to_owned());
    contacts_settings::write_settings(&paths.settings_file_path, &settings).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use std::{fs, path::PathBuf, sync::atomic::{AtomicU64, Ordering}};

    use serde_json::{json, Value};

    use std::{cell::RefCell, path::Path, sync::Mutex};

    use super::{apply_release, check_release, preview_release, release_id, validate_source_path, JsonImportFlow};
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

    struct FakeFlow<'a> {
        calls: &'a RefCell<Vec<&'static str>>,
        confirm_fails: bool,
        swap_source_on_preview: Option<PathBuf>,
    }

    impl JsonImportFlow for FakeFlow<'_> {
        fn preview(&self, _source: &Path) -> Result<Value, String> {
            self.calls.borrow_mut().push("preview");
            if let Some(source) = &self.swap_source_on_preview {
                fs::write(source, "{\"swapped\":true}").unwrap();
            }
            Ok(json!({ "importToken": "token" }))
        }

        fn confirm(&self, _import_token: &str) -> Result<Value, String> {
            self.calls.borrow_mut().push("confirm");
            if self.confirm_fails { Err("import failed".to_owned()) } else { Ok(json!({ "kind": "contacts-import" })) }
        }
    }

    fn flow<'a>(calls: &'a RefCell<Vec<&'static str>>) -> FakeFlow<'a> {
        FakeFlow { calls, confirm_fails: false, swap_source_on_preview: None }
    }

    #[test]
    fn preview_returns_the_release_and_the_staged_preview() {
        let source = publish("{\"a\":1}");
        let paths = paths_with(json!({ "updateSourcePath": source }));
        let calls = RefCell::new(Vec::new());
        let result = preview_release(&paths, &flow(&calls)).unwrap();
        assert_eq!(result["release"], release_id(b"{\"a\":1}"));
        assert_eq!(result["preview"]["importToken"], "token");
    }

    #[test]
    fn preview_refuses_an_applied_release_and_never_stages_it() {
        let source = publish("{\"a\":1}");
        let paths = paths_with(json!({ "updateSourcePath": source, "appliedRelease": release_id(b"{\"a\":1}") }));
        let calls = RefCell::new(Vec::new());
        assert!(preview_release(&paths, &flow(&calls)).is_err());
        assert!(calls.borrow().is_empty());
    }

    #[test]
    fn preview_refuses_a_source_swapped_while_staging() {
        let source = publish("{\"a\":1}");
        let paths = paths_with(json!({ "updateSourcePath": source }));
        let calls = RefCell::new(Vec::new());
        let swapping = FakeFlow { calls: &calls, confirm_fails: false, swap_source_on_preview: Some(source) };
        assert!(preview_release(&paths, &swapping).is_err());
    }

    #[test]
    fn apply_backs_up_then_imports_then_records_the_release() {
        let source = publish("{\"a\":1}");
        let paths = paths_with(json!({ "updateSourcePath": source }));
        let release = release_id(b"{\"a\":1}");
        let calls = RefCell::new(Vec::new());
        let result = apply_release(&paths, &Mutex::new(()), &flow(&calls), || { calls.borrow_mut().push("backup"); Ok(()) }, &release, "token").unwrap();
        assert_eq!(result["kind"], "contacts-import");
        assert_eq!(*calls.borrow(), vec!["backup", "confirm"]);
        assert_eq!(check_release(&paths).unwrap()["status"], "up-to-date");
    }

    #[test]
    fn a_failed_import_leaves_the_release_unapplied() {
        let source = publish("{\"a\":1}");
        let paths = paths_with(json!({ "updateSourcePath": source }));
        let release = release_id(b"{\"a\":1}");
        let calls = RefCell::new(Vec::new());
        let failing = FakeFlow { calls: &calls, confirm_fails: true, swap_source_on_preview: None };
        assert!(apply_release(&paths, &Mutex::new(()), &failing, || Ok(()), &release, "token").is_err());
        assert_eq!(check_release(&paths).unwrap()["status"], "available");
    }

    #[test]
    fn a_failed_backup_stops_before_the_import() {
        let source = publish("{\"a\":1}");
        let paths = paths_with(json!({ "updateSourcePath": source }));
        let release = release_id(b"{\"a\":1}");
        let calls = RefCell::new(Vec::new());
        assert!(apply_release(&paths, &Mutex::new(()), &flow(&calls), || Err("disk full".to_owned()), &release, "token").is_err());
        assert!(calls.borrow().is_empty());
        assert_eq!(check_release(&paths).unwrap()["status"], "available");
    }

    #[test]
    fn a_malformed_release_id_is_refused_before_any_write() {
        let paths = paths_with(json!({}));
        let calls = RefCell::new(Vec::new());
        let backed_up = RefCell::new(false);
        assert!(apply_release(&paths, &Mutex::new(()), &flow(&calls), || { *backed_up.borrow_mut() = true; Ok(()) }, "nope", "token").is_err());
        assert!(!*backed_up.borrow());
        assert!(calls.borrow().is_empty());
    }
}
