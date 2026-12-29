//! Directory releases: detection (#541) and safe application (#542).
//!
//! A release is the single JSON file at the configured `updateSourcePath`. Its
//! identity is the SHA-256 of the file contents, so republishing identical
//! content is never reported as new and a USB copy that changes mtime is not
//! either. Only that one file is ever read; no directory is listed.

use std::{
    path::{Component, Path, PathBuf},
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

use serde_json::{json, Value};

use crate::{
    audit_log::AuditLog,
    contacts_settings::{self, is_sha256_hex},
    data_paths::ManagedPaths,
    json_import::{self, sha256_hex, PendingJsonImports},
    EditCount,
};

const NOT_A_DIRECTORY: &str = "El archivo publicado no contiene un directorio y no se puede aplicar. No se ha cambiado nada.";
const CHANGED_WHILE_PREVIEWING: &str = "El archivo publicado cambió mientras se preparaba la actualización. Inténtalo de nuevo.";
const NO_RELEASE: &str = "No hay ninguna actualización del directorio pendiente. No se ha cambiado nada.";
const UNREADABLE: &str = "No se pudo leer el archivo de actualizaciones. Comprueba la carpeta compartida e inténtalo de nuevo.";
/// A deferral never lasts longer than one check interval, whatever was stored.
const MAX_DEFERRAL_MS: u64 = 12 * 60 * 60 * 1000;

/// Rejects a source path that cannot be a published release. `backup_directory`
/// is never an update source, so equal-or-inside paths are refused after
/// resolving symlinks.
pub fn validate_source_path(source: &Path, backup_directory: &Path) -> Result<(), String> {
    if !source.is_absolute() {
        return Err("update source path must be absolute".to_owned());
    }
    let is_json = source
        .extension()
        .is_some_and(|extension| extension.to_string_lossy().eq_ignore_ascii_case("json"));
    if !is_json {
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

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |elapsed| elapsed.as_millis() as u64)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ReleaseState {
    Applied,
    Skipped,
    Deferred,
    Available,
}

impl ReleaseState {
    fn status(self) -> &'static str {
        match self {
            ReleaseState::Applied => "up-to-date",
            ReleaseState::Skipped => "skipped",
            ReleaseState::Deferred => "deferred",
            ReleaseState::Available => "available",
        }
    }
}

enum Source {
    NotConfigured,
    Unavailable,
    Found { path: PathBuf, release: String, state: ReleaseState },
}

fn read_source(paths: &ManagedPaths, now_ms: u64) -> Result<Source, String> {
    let (_, backup_directory, settings) =
        contacts_settings::configured_paths_without_writing(paths).map_err(|error| error.to_string())?;
    let Some(source) = settings.get("updateSourcePath").and_then(Value::as_str) else {
        return Ok(Source::NotConfigured);
    };
    let source = PathBuf::from(source);
    if validate_source_path(&source, &backup_directory).is_err() {
        return Ok(Source::Unavailable);
    }
    // The same reader the import uses, so detection and import agree on what a
    // readable source is (symlinks are followed, directories and devices are not).
    let Ok(contents) = json_import::read_source(&source) else {
        return Ok(Source::Unavailable);
    };
    let release = sha256_hex(&contents);
    let is = |field: &str| settings.get(field).and_then(Value::as_str) == Some(release.as_str());
    let deferred = settings.get("deferredRelease").is_some_and(|deferred| {
        deferred.get("release").and_then(Value::as_str) == Some(release.as_str())
            && deferred.get("until").and_then(Value::as_u64).is_some_and(|until| now_ms < until && until - now_ms <= MAX_DEFERRAL_MS)
    });
    let state = if is("appliedRelease") {
        ReleaseState::Applied
    } else if is("skippedRelease") {
        ReleaseState::Skipped
    } else if deferred {
        ReleaseState::Deferred
    } else {
        ReleaseState::Available
    };
    Ok(Source::Found { path: source, release, state })
}

/// Reports whether the configured source holds a release this installation has
/// not applied. Source problems are a status, not an error: an unreachable
/// share is routine and must not interrupt the user.
pub fn check_release(paths: &ManagedPaths) -> Result<Value, String> {
    check_release_at(paths, now_ms())
}

fn check_release_at(paths: &ManagedPaths, now_ms: u64) -> Result<Value, String> {
    Ok(match read_source(paths, now_ms)? {
        Source::NotConfigured => json!({ "status": "not-configured" }),
        Source::Unavailable => json!({ "status": "unavailable" }),
        Source::Found { release, state, .. } => json!({ "status": state.status(), "release": release }),
    })
}

/// The existing JSON preview and confirmation flow (`json_import`). Applying a
/// release goes through it so validation, staging, the safety backup and the
/// write itself are not duplicated here.
pub trait JsonImportFlow {
    /// Stages the file at `source` and returns the preview object, including its import token.
    fn preview(&self, source: &Path) -> Result<Value, String>;
    /// Applies the staged import and returns the result the renderer reloads from.
    /// It runs with `ContactWriteLock` already held by `apply_release`, so an
    /// implementation must call the non-locking import function.
    fn confirm(&self, import_token: &str) -> Result<Value, String>;
    /// Drops a staged import that will not be confirmed.
    fn cancel(&self, import_token: &str);
}

/// `JsonImportFlow` over the real `json_import` functions.
pub struct JsonImportAdapter<'a> {
    pub paths: &'a ManagedPaths,
    pub pending: &'a PendingJsonImports,
    pub audit_log: &'a Mutex<AuditLog>,
    pub edit_count: &'a EditCount,
}

impl JsonImportFlow for JsonImportAdapter<'_> {
    fn preview(&self, source: &Path) -> Result<Value, String> {
        let envelope = json_import::preview_json_file(self.paths, self.pending, source)?;
        Ok(envelope["preview"].clone())
    }

    fn confirm(&self, import_token: &str) -> Result<Value, String> {
        json_import::confirm_json_import(self.paths, self.pending, import_token, self.audit_log, self.edit_count)
    }

    fn cancel(&self, import_token: &str) {
        json_import::cancel_json_import(self.pending, import_token);
    }
}

/// Previews the unapplied release through the JSON import flow. Only a
/// directory dataset is accepted, and a source swapped while staging is
/// refused instead of being recorded under the wrong identity. Every refusal
/// discards the staged import.
pub fn preview_release(paths: &ManagedPaths, flow: &impl JsonImportFlow) -> Result<Value, String> {
    let (path, release, state) = match read_source(paths, now_ms())? {
        Source::Found { path, release, state } => (path, release, state),
        Source::Unavailable => return Err(UNREADABLE.to_owned()),
        Source::NotConfigured => return Err(NO_RELEASE.to_owned()),
    };
    if state == ReleaseState::Applied {
        return Err(NO_RELEASE.to_owned());
    }
    let preview = flow.preview(&path)?;
    let token = preview["importToken"].as_str().unwrap_or_default().to_owned();
    if !matches!(preview["detectedType"].as_str(), Some("contacts" | "combined")) {
        flow.cancel(&token);
        return Err(NOT_A_DIRECTORY.to_owned());
    }
    match read_source(paths, now_ms())? {
        Source::Found { release: after, .. } if after == release => {}
        _ => {
            flow.cancel(&token);
            return Err(CHANGED_WHILE_PREVIEWING.to_owned());
        }
    }
    Ok(json!({ "release": release, "preview": preview }))
}

/// Applies a previewed release. The write lock is held across the import and
/// the record so no other write lands between them. The safety backup is the
/// import's own, taken before it writes. The release is recorded as applied
/// only after the import succeeded.
pub fn apply_release(
    paths: &ManagedPaths,
    write_lock: &Mutex<()>,
    flow: &impl JsonImportFlow,
    release: &str,
    import_token: &str,
) -> Result<Value, String> {
    if !is_sha256_hex(release) {
        return Err("release id is not a SHA-256 digest".to_owned());
    }
    let _guard = write_lock.lock().map_err(|_| "contact write lock failed".to_owned())?;
    match read_source(paths, now_ms())? {
        Source::Unavailable => {
            flow.cancel(import_token);
            return Err(UNREADABLE.to_owned());
        }
        Source::Found { release: current, state, .. } if current == release && state != ReleaseState::Applied => {}
        _ => {
            flow.cancel(import_token);
            return Err(NO_RELEASE.to_owned());
        }
    }
    let mut result = flow.confirm(import_token)?;
    // The data is already replaced, so a failed record is reported on the result
    // (the renderer reloads and warns) instead of as a failed import.
    let recorded = update_settings(paths, |settings| {
        settings["appliedRelease"] = Value::String(release.to_owned());
    });
    if recorded.is_err() {
        result["recordFailed"] = Value::Bool(true);
    }
    Ok(result)
}

/// Hides `release` until `until_ms` (unix milliseconds); it survives restarts.
pub fn defer_release(paths: &ManagedPaths, write_lock: &Mutex<()>, release: &str, until_ms: u64) -> Result<(), String> {
    if !is_sha256_hex(release) {
        return Err("release id is not a SHA-256 digest".to_owned());
    }
    let _guard = write_lock.lock().map_err(|_| "contact write lock failed".to_owned())?;
    update_settings(paths, |settings| {
        let until = until_ms.min(now_ms().saturating_add(MAX_DEFERRAL_MS));
        settings["deferredRelease"] = json!({ "release": release, "until": until });
    })
}

/// Forgets a skipped version so the next check offers it again.
pub fn clear_skipped(paths: &ManagedPaths, write_lock: &Mutex<()>) -> Result<(), String> {
    let _guard = write_lock.lock().map_err(|_| "contact write lock failed".to_owned())?;
    update_settings(paths, |settings| {
        if let Some(object) = settings.as_object_mut() {
            object.remove("skippedRelease");
        }
    })
}

/// Stops offering `release` until a different one is published.
pub fn skip_release(paths: &ManagedPaths, write_lock: &Mutex<()>, release: &str) -> Result<(), String> {
    if !is_sha256_hex(release) {
        return Err("release id is not a SHA-256 digest".to_owned());
    }
    let _guard = write_lock.lock().map_err(|_| "contact write lock failed".to_owned())?;
    update_settings(paths, |settings| {
        settings["skippedRelease"] = Value::String(release.to_owned());
    })
}

fn update_settings(paths: &ManagedPaths, change: impl FnOnce(&mut Value)) -> Result<(), String> {
    let mut settings = contacts_settings::read_managed_settings(paths).map_err(|error| error.to_string())?;
    change(&mut settings);
    contacts_settings::write_settings(&paths.settings_file_path, &settings).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use std::{
        cell::RefCell,
        fs,
        path::{Path, PathBuf},
        sync::{atomic::{AtomicU64, Ordering}, Mutex},
    };

    use serde_json::{json, Value};

    use super::*;
    use crate::{
        contacts_settings::{default_contacts, default_settings, read_settings, write_contacts, write_settings, MAX_JSON_FILE_SIZE_BYTES},
        data_paths::managed_paths,
    };

    static SEQUENCE: AtomicU64 = AtomicU64::new(0);
    const NOW: u64 = 1_000;

    /// A temp workspace removed on drop, with one app data root and a folder
    /// for published files.
    struct Fixture {
        root: PathBuf,
        paths: ManagedPaths,
        pending: PendingJsonImports,
        audit_log: Mutex<AuditLog>,
        edit_count: EditCount,
        lock: Mutex<()>,
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    fn fixture(extra: Value) -> Fixture {
        let root = std::env::temp_dir().join(format!(
            "hospiagenda-update-{}-{}",
            std::process::id(),
            SEQUENCE.fetch_add(1, Ordering::Relaxed),
        ));
        let paths = managed_paths(&root.join("app"));
        fs::create_dir_all(&paths.data_directory).unwrap();
        fs::create_dir_all(&paths.backup_directory).unwrap();
        fs::create_dir_all(root.join("published")).unwrap();
        let mut settings = default_settings(&paths);
        for (key, value) in extra.as_object().unwrap() {
            settings[key] = value.clone();
        }
        write_settings(&paths.settings_file_path, &settings).unwrap();
        write_contacts(&paths.contacts_file_path, &default_contacts()).unwrap();
        Fixture {
            root,
            paths,
            pending: PendingJsonImports::default(),
            audit_log: Mutex::new(AuditLog::new()),
            edit_count: EditCount(Mutex::new(0)),
            lock: Mutex::new(()),
        }
    }

    impl Fixture {
        fn publish(&self, contents: &str) -> PathBuf {
            let source = self.root.join("published").join("directory.json");
            fs::write(&source, contents).unwrap();
            source
        }

        fn point_at(&self, source: &Path) {
            let mut settings = read_settings(&self.paths.settings_file_path).unwrap();
            settings["updateSourcePath"] = json!(source);
            write_settings(&self.paths.settings_file_path, &settings).unwrap();
        }

        fn status(&self) -> String {
            check_release_at(&self.paths, NOW).unwrap()["status"].as_str().unwrap().to_owned()
        }

        fn adapter(&self) -> JsonImportAdapter<'_> {
            JsonImportAdapter { paths: &self.paths, pending: &self.pending, audit_log: &self.audit_log, edit_count: &self.edit_count }
        }
    }

    fn contacts_with_one_record() -> Value {
        let mut contacts = default_contacts();
        let first = contacts["records"][0].clone();
        contacts["records"] = json!([first]);
        contacts["metadata"]["recordCount"] = 1.into();
        contacts
    }

    fn release_of(contents: &str) -> String {
        sha256_hex(contents.as_bytes())
    }

    // Detection

    #[test]
    fn unconfigured_source_reports_not_configured() {
        assert_eq!(fixture(json!({})).status(), "not-configured");
    }

    #[test]
    fn unapplied_release_is_available_with_its_content_hash() {
        let fixture = fixture(json!({}));
        fixture.point_at(&fixture.publish("{\"a\":1}"));
        let result = check_release_at(&fixture.paths, NOW).unwrap();
        assert_eq!(result["status"], "available");
        assert_eq!(result["release"], release_of("{\"a\":1}"));
    }

    #[test]
    fn applied_release_is_not_reported_as_new_but_changed_content_is() {
        let fixture = fixture(json!({ "appliedRelease": release_of("{\"a\":1}") }));
        let source = fixture.publish("{\"a\":1}");
        fixture.point_at(&source);
        assert_eq!(fixture.status(), "up-to-date");
        fs::write(&source, "{\"a\":2}").unwrap();
        assert_eq!(fixture.status(), "available");
    }

    #[test]
    fn missing_source_is_unavailable_not_an_error() {
        let fixture = fixture(json!({}));
        fixture.point_at(&fixture.root.join("published").join("gone.json"));
        assert_eq!(fixture.status(), "unavailable");
    }

    #[test]
    fn source_inside_the_backup_directory_is_never_read() {
        let fixture = fixture(json!({}));
        let inside = fixture.paths.backup_directory.join("contacts-backup.json");
        fs::write(&inside, "{}").unwrap();
        assert!(validate_source_path(&inside, &fixture.paths.backup_directory).is_err());
        fixture.point_at(&inside);
        assert_eq!(fixture.status(), "unavailable");
    }

    #[test]
    fn backup_directory_dot_dot_escapes_are_rejected_and_outside_paths_are_not() {
        let fixture = fixture(json!({}));
        let sneaky = fixture.paths.backup_directory.join("..").join("backups").join("x.json");
        assert!(validate_source_path(&sneaky, &fixture.paths.backup_directory).is_err());
        let outside = fixture.root.join("published").join("x.json");
        assert!(validate_source_path(&outside, &fixture.paths.backup_directory).is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn symlink_into_the_backup_directory_is_rejected() {
        let fixture = fixture(json!({}));
        let link_dir = fixture.root.join("link");
        std::os::unix::fs::symlink(&fixture.paths.backup_directory, &link_dir).unwrap();
        assert!(validate_source_path(&link_dir.join("x.json"), &fixture.paths.backup_directory).is_err());
    }

    #[test]
    fn relative_and_non_json_sources_are_rejected_but_the_extension_is_case_insensitive() {
        let fixture = fixture(json!({}));
        let backup = &fixture.paths.backup_directory;
        assert!(validate_source_path(Path::new("release.json"), backup).is_err());
        assert!(validate_source_path(&fixture.root.join("release.txt"), backup).is_err());
        assert!(validate_source_path(&fixture.root.join("RELEASE.JSON"), backup).is_ok());
    }

    #[test]
    fn an_oversized_source_is_unavailable() {
        let fixture = fixture(json!({}));
        let source = fixture.publish("");
        fs::write(&source, vec![b' '; MAX_JSON_FILE_SIZE_BYTES + 1]).unwrap();
        fixture.point_at(&source);
        let result = check_release_at(&fixture.paths, NOW).unwrap();
        assert_eq!(result["status"], "unavailable");
    }

    #[cfg(unix)]
    #[test]
    fn a_symlinked_source_is_followed_like_the_import_does() {
        let fixture = fixture(json!({}));
        let real = fixture.publish("{\"a\":1}");
        let link = fixture.root.join("published").join("link.json");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        fixture.point_at(&link);
        let result = check_release_at(&fixture.paths, NOW).unwrap();
        assert_eq!(result["status"], "available");
        assert_eq!(result["release"], release_of("{\"a\":1}"));
    }

    #[cfg(unix)]
    #[test]
    fn a_symlinked_source_that_resolves_into_the_backup_directory_is_unavailable() {
        let fixture = fixture(json!({}));
        let inside = fixture.paths.backup_directory.join("contacts-x.json");
        fs::write(&inside, "{}").unwrap();
        let link = fixture.root.join("published").join("link.json");
        std::os::unix::fs::symlink(&inside, &link).unwrap();
        fixture.point_at(&link);
        assert_eq!(fixture.status(), "unavailable");
    }

    // Deferral and skipping

    fn deferred_until(until: u64) -> (Fixture, String) {
        let fixture = fixture(json!({}));
        let source = fixture.publish("{\"a\":1}");
        fixture.point_at(&source);
        let release = release_of("{\"a\":1}");
        let mut settings = read_settings(&fixture.paths.settings_file_path).unwrap();
        settings["deferredRelease"] = json!({ "release": release, "until": until });
        write_settings(&fixture.paths.settings_file_path, &settings).unwrap();
        (fixture, release)
    }

    #[test]
    fn a_deferral_is_clamped_to_one_interval_when_stored() {
        let fixture = fixture(json!({}));
        let source = fixture.publish("{\"a\":1}");
        fixture.point_at(&source);
        defer_release(&fixture.paths, &fixture.lock, &release_of("{\"a\":1}"), u64::MAX).unwrap();
        let stored = read_settings(&fixture.paths.settings_file_path).unwrap()["deferredRelease"]["until"].as_u64().unwrap();
        assert!(stored <= now_ms() + MAX_DEFERRAL_MS);
    }

    #[test]
    fn a_stored_deferral_longer_than_one_interval_is_ignored() {
        let (fixture, _) = deferred_until(NOW + MAX_DEFERRAL_MS + 1);
        assert_eq!(check_release_at(&fixture.paths, NOW).unwrap()["status"], "available");
    }

    #[test]
    fn a_deferral_of_exactly_one_interval_still_hides_the_release() {
        let (fixture, _) = deferred_until(NOW + MAX_DEFERRAL_MS);
        assert_eq!(check_release_at(&fixture.paths, NOW).unwrap()["status"], "deferred");
    }

    #[test]
    fn a_deferral_ends_at_its_deadline() {
        let (fixture, _) = deferred_until(NOW);
        assert_eq!(check_release_at(&fixture.paths, NOW).unwrap()["status"], "available");
    }

    #[test]
    fn clearing_a_skipped_release_offers_it_again() {
        let fixture = fixture(json!({}));
        let source = fixture.publish("{\"a\":1}");
        fixture.point_at(&source);
        skip_release(&fixture.paths, &fixture.lock, &release_of("{\"a\":1}")).unwrap();
        assert_eq!(fixture.status(), "skipped");
        clear_skipped(&fixture.paths, &fixture.lock).unwrap();
        assert_eq!(fixture.status(), "available");
    }

    #[test]
    fn a_deferred_release_stays_hidden_until_its_time_and_survives_a_restart() {
        let fixture = fixture(json!({}));
        let source = fixture.publish("{\"a\":1}");
        fixture.point_at(&source);
        let release = release_of("{\"a\":1}");
        defer_release(&fixture.paths, &fixture.lock, &release, 5_000).unwrap();
        assert_eq!(check_release_at(&fixture.paths, 4_999).unwrap()["status"], "deferred");
        assert_eq!(check_release_at(&fixture.paths, 5_000).unwrap()["status"], "available");
    }

    #[test]
    fn a_deferral_does_not_hide_a_different_release() {
        let fixture = fixture(json!({}));
        let source = fixture.publish("{\"a\":1}");
        fixture.point_at(&source);
        defer_release(&fixture.paths, &fixture.lock, &release_of("{\"a\":1}"), 5_000).unwrap();
        fs::write(&source, "{\"a\":2}").unwrap();
        assert_eq!(check_release_at(&fixture.paths, 1).unwrap()["status"], "available");
    }

    #[test]
    fn a_skipped_release_is_never_offered_again_but_the_next_one_is() {
        let fixture = fixture(json!({}));
        let source = fixture.publish("{\"a\":1}");
        fixture.point_at(&source);
        skip_release(&fixture.paths, &fixture.lock, &release_of("{\"a\":1}")).unwrap();
        assert_eq!(check_release_at(&fixture.paths, u64::MAX).unwrap()["status"], "skipped");
        fs::write(&source, "{\"a\":2}").unwrap();
        assert_eq!(fixture.status(), "available");
    }

    // Settings

    fn editable_with_source(fixture: &Fixture, source: Option<&Path>) -> Value {
        let mut editable = contacts_settings::editable_settings(&read_settings(&fixture.paths.settings_file_path).unwrap());
        if let Some(source) = source {
            editable["updateSourcePath"] = json!(source);
        }
        editable
    }

    #[test]
    fn saving_settings_persists_the_source_and_keeps_the_release_records() {
        let applied = release_of("applied");
        let fixture = fixture(json!({ "appliedRelease": applied, "skippedRelease": release_of("skipped") }));
        let source = fixture.publish("{}");
        let (saved, _) = crate::save_settings_at_paths(&fixture.paths, &editable_with_source(&fixture, Some(&source))).unwrap();
        assert_eq!(saved["updateSourcePath"], json!(source));
        assert!(saved.get("appliedRelease").is_none(), "appliedRelease is not editable");
        let persisted = read_settings(&fixture.paths.settings_file_path).unwrap();
        assert_eq!(persisted["appliedRelease"], json!(applied));
        assert_eq!(persisted["skippedRelease"], json!(release_of("skipped")));
    }

    #[test]
    fn saving_without_the_key_keeps_the_source_and_only_an_explicit_empty_value_clears_it() {
        let fixture = fixture(json!({}));
        let source = fixture.publish("{}");
        crate::save_settings_at_paths(&fixture.paths, &editable_with_source(&fixture, Some(&source))).unwrap();

        let mut without_key = editable_with_source(&fixture, None);
        without_key.as_object_mut().unwrap().remove("updateSourcePath");
        let (saved, _) = crate::save_settings_at_paths(&fixture.paths, &without_key).unwrap();
        assert_eq!(saved["updateSourcePath"], json!(source));

        let mut cleared = editable_with_source(&fixture, None);
        cleared["updateSourcePath"] = json!("  ");
        let (saved, _) = crate::save_settings_at_paths(&fixture.paths, &cleared).unwrap();
        assert!(saved.get("updateSourcePath").is_none());
    }

    #[test]
    fn saving_a_source_inside_the_backup_directory_is_refused() {
        let fixture = fixture(json!({}));
        let inside = fixture.paths.backup_directory.join("x.json");
        assert!(crate::save_settings_at_paths(&fixture.paths, &editable_with_source(&fixture, Some(&inside))).is_err());
    }

    #[test]
    fn malformed_release_records_are_rejected_when_settings_are_written() {
        for (field, value) in [
            ("appliedRelease", json!("nope")),
            ("skippedRelease", json!(7)),
            ("deferredRelease", json!({ "release": "nope", "until": 1 })),
            ("deferredRelease", json!({ "release": release_of("x"), "until": "soon" })),
        ] {
            let fixture = fixture(json!({}));
            let mut settings = read_settings(&fixture.paths.settings_file_path).unwrap();
            settings[field] = value;
            assert!(write_settings(&fixture.paths.settings_file_path, &settings).is_err(), "{field}");
        }
    }

    #[test]
    fn an_imported_settings_file_keeps_the_source_and_release_records() {
        let fixture = fixture(json!({ "appliedRelease": release_of("applied") }));
        let source = fixture.publish("{}");
        fixture.point_at(&source);
        let imported = json!({ "editorName": "Marta", "ui": read_settings(&fixture.paths.settings_file_path).unwrap()["ui"] });
        let parsed = json_import::ParsedJson { kind: json_import::JsonKind::Settings, data: imported };
        json_import::apply_parsed_json(&fixture.paths, &parsed, "settings.json", &fixture.audit_log, &fixture.edit_count).unwrap();
        let persisted = read_settings(&fixture.paths.settings_file_path).unwrap();
        assert_eq!(persisted["editorName"], "Marta");
        assert_eq!(persisted["updateSourcePath"], json!(source));
        assert_eq!(persisted["appliedRelease"], json!(release_of("applied")));
    }

    // Preview and apply with a fake flow

    struct FakeFlow<'a> {
        calls: &'a RefCell<Vec<String>>,
        detected_type: &'static str,
        confirm_fails: bool,
        swap_source_on_preview: Option<PathBuf>,
    }

    fn fake(calls: &RefCell<Vec<String>>) -> FakeFlow<'_> {
        FakeFlow { calls, detected_type: "contacts", confirm_fails: false, swap_source_on_preview: None }
    }

    impl JsonImportFlow for FakeFlow<'_> {
        fn preview(&self, _source: &Path) -> Result<Value, String> {
            self.calls.borrow_mut().push("preview".to_owned());
            if let Some(source) = &self.swap_source_on_preview {
                fs::write(source, "{\"swapped\":true}").unwrap();
            }
            Ok(json!({ "importToken": "token", "detectedType": self.detected_type }))
        }

        fn confirm(&self, _import_token: &str) -> Result<Value, String> {
            self.calls.borrow_mut().push("confirm".to_owned());
            if self.confirm_fails { Err("import failed".to_owned()) } else { Ok(json!({ "kind": "contacts-import" })) }
        }

        fn cancel(&self, import_token: &str) {
            self.calls.borrow_mut().push(format!("cancel:{import_token}"));
        }
    }

    fn published(contents: &str) -> (Fixture, String) {
        let fixture = fixture(json!({}));
        fixture.point_at(&fixture.publish(contents));
        (fixture, release_of(contents))
    }

    #[test]
    fn preview_returns_the_release_and_the_staged_preview() {
        let (fixture, release) = published("{\"a\":1}");
        let calls = RefCell::new(Vec::new());
        let result = preview_release(&fixture.paths, &fake(&calls)).unwrap();
        assert_eq!(result["release"], release);
        assert_eq!(result["preview"]["importToken"], "token");
    }

    #[test]
    fn preview_refuses_an_applied_release_without_staging_it() {
        let fixture = fixture(json!({ "appliedRelease": release_of("{\"a\":1}") }));
        fixture.point_at(&fixture.publish("{\"a\":1}"));
        let calls = RefCell::new(Vec::new());
        assert!(preview_release(&fixture.paths, &fake(&calls)).is_err());
        assert!(calls.borrow().is_empty());
    }

    #[test]
    fn preview_refuses_a_non_directory_release_and_discards_it() {
        let (fixture, _) = published("{\"a\":1}");
        let calls = RefCell::new(Vec::new());
        let flow = FakeFlow { detected_type: "settings", ..fake(&calls) };
        assert!(preview_release(&fixture.paths, &flow).is_err());
        assert_eq!(*calls.borrow(), vec!["preview", "cancel:token"]);
    }

    #[test]
    fn preview_refuses_a_source_swapped_while_staging_and_discards_it() {
        let (fixture, _) = published("{\"a\":1}");
        let calls = RefCell::new(Vec::new());
        let flow = FakeFlow { swap_source_on_preview: Some(fixture.root.join("published").join("directory.json")), ..fake(&calls) };
        assert!(preview_release(&fixture.paths, &flow).is_err());
        assert_eq!(*calls.borrow(), vec!["preview", "cancel:token"]);
    }

    #[test]
    fn preview_and_apply_say_when_the_source_cannot_be_read_instead_of_claiming_no_update() {
        let fixture = fixture(json!({}));
        fixture.point_at(&fixture.root.join("published").join("gone.json"));
        let calls = RefCell::new(Vec::new());
        assert_eq!(preview_release(&fixture.paths, &fake(&calls)).unwrap_err(), UNREADABLE);
        assert_eq!(apply_release(&fixture.paths, &fixture.lock, &fake(&calls), &release_of("x"), "token").unwrap_err(), UNREADABLE);
        assert_eq!(*calls.borrow(), vec!["cancel:token"], "the staged import is discarded");
    }

    #[test]
    fn a_release_imported_but_not_recorded_is_reported_on_the_result_not_as_a_failure() {
        struct CorruptingFlow(PathBuf);
        impl JsonImportFlow for CorruptingFlow {
            fn preview(&self, _source: &Path) -> Result<Value, String> { unreachable!() }
            fn confirm(&self, _token: &str) -> Result<Value, String> {
                fs::write(&self.0, "not json").unwrap();
                Ok(json!({ "kind": "contacts-import" }))
            }
            fn cancel(&self, _token: &str) {}
        }
        let (fixture, release) = published("{\"a\":1}");
        let flow = CorruptingFlow(fixture.paths.settings_file_path.clone());
        let result = apply_release(&fixture.paths, &fixture.lock, &flow, &release, "token").unwrap();
        assert_eq!(result["recordFailed"], true);
    }

    #[test]
    fn apply_imports_then_records_the_release() {
        let (fixture, release) = published("{\"a\":1}");
        let calls = RefCell::new(Vec::new());
        let result = apply_release(&fixture.paths, &fixture.lock, &fake(&calls), &release, "token").unwrap();
        assert_eq!(result["kind"], "contacts-import");
        assert!(result.get("recordFailed").is_none());
        assert_eq!(*calls.borrow(), vec!["confirm"]);
        assert_eq!(fixture.status(), "up-to-date");
    }

    #[test]
    fn a_failed_import_leaves_the_release_unapplied() {
        let (fixture, release) = published("{\"a\":1}");
        let calls = RefCell::new(Vec::new());
        let flow = FakeFlow { confirm_fails: true, ..fake(&calls) };
        assert!(apply_release(&fixture.paths, &fixture.lock, &flow, &release, "token").is_err());
        assert_eq!(fixture.status(), "available");
    }

    #[test]
    fn a_release_that_is_not_the_current_one_is_refused_before_confirming() {
        let (fixture, _) = published("{\"a\":1}");
        let calls = RefCell::new(Vec::new());
        assert!(apply_release(&fixture.paths, &fixture.lock, &fake(&calls), &release_of("other"), "token").is_err());
        assert_eq!(*calls.borrow(), vec!["cancel:token"]);
        assert_eq!(fixture.status(), "available");
    }

    #[test]
    fn an_already_applied_release_is_not_confirmed_again() {
        let fixture = fixture(json!({ "appliedRelease": release_of("{\"a\":1}") }));
        fixture.point_at(&fixture.publish("{\"a\":1}"));
        let calls = RefCell::new(Vec::new());
        assert!(apply_release(&fixture.paths, &fixture.lock, &fake(&calls), &release_of("{\"a\":1}"), "token").is_err());
        assert_eq!(*calls.borrow(), vec!["cancel:token"]);
    }

    #[test]
    fn a_malformed_release_id_is_refused_before_anything_runs() {
        let (fixture, _) = published("{}");
        let calls = RefCell::new(Vec::new());
        assert!(apply_release(&fixture.paths, &fixture.lock, &fake(&calls), "nope", "token").is_err());
        assert!(calls.borrow().is_empty());
    }

    #[test]
    fn apply_holds_the_write_lock_while_confirming() {
        struct LockProbe<'a>(&'a Mutex<()>, &'a RefCell<Option<bool>>);
        impl JsonImportFlow for LockProbe<'_> {
            fn preview(&self, _source: &Path) -> Result<Value, String> { unreachable!() }
            fn confirm(&self, _token: &str) -> Result<Value, String> {
                *self.1.borrow_mut() = Some(self.0.try_lock().is_err());
                Ok(json!({}))
            }
            fn cancel(&self, _token: &str) {}
        }
        let (fixture, release) = published("{\"a\":1}");
        let held = RefCell::new(None);
        apply_release(&fixture.paths, &fixture.lock, &LockProbe(&fixture.lock, &held), &release, "token").unwrap();
        assert_eq!(*held.borrow(), Some(true));
    }

    // Against the real import flow

    fn real_directory(fixture: &Fixture) -> (String, Value) {
        let dataset = contacts_with_one_record();
        let contents = serde_json::to_string(&dataset).unwrap();
        fixture.point_at(&fixture.publish(&contents));
        (release_of(&contents), dataset)
    }

    #[test]
    fn the_real_flow_previews_applies_and_backs_up_the_pre_import_dataset() {
        let fixture = fixture(json!({}));
        let (release, _) = real_directory(&fixture);
        let before = fs::read(&fixture.paths.contacts_file_path).unwrap();

        let previewed = preview_release(&fixture.paths, &fixture.adapter()).unwrap();
        assert_eq!(previewed["release"], release);
        assert_eq!(previewed["preview"]["detectedType"], "contacts");
        let token = previewed["preview"]["importToken"].as_str().unwrap();

        let result = apply_release(&fixture.paths, &fixture.lock, &fixture.adapter(), &release, token).unwrap();
        assert_eq!(result["kind"], "contacts-import");
        assert_eq!(fixture.status(), "up-to-date");

        let stored: Value = serde_json::from_slice(&fs::read(&fixture.paths.contacts_file_path).unwrap()).unwrap();
        assert_eq!(stored["records"].as_array().unwrap().len(), 1);
        let backups: Vec<Vec<u8>> = fs::read_dir(&fixture.paths.backup_directory)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.file_name().unwrap().to_string_lossy().starts_with("contacts-"))
            .map(|path| fs::read(path).unwrap())
            .collect();
        assert_eq!(backups, vec![before], "exactly one contacts backup holding the pre-import dataset");
    }

    #[test]
    fn the_real_flow_refuses_a_settings_shaped_release_and_discards_the_staged_import() {
        let fixture = fixture(json!({}));
        let contents = serde_json::to_string(&json!({
            "editorName": "Marta", "dataFilePath": "<managed-by-app>", "backupDirectoryPath": "<managed-by-app>",
            "ui": { "showInactiveByDefault": true }
        })).unwrap();
        fixture.point_at(&fixture.publish(&contents));
        assert!(preview_release(&fixture.paths, &fixture.adapter()).is_err());
        let parsed_token = fixture.pending_token();
        assert_eq!(parsed_token, None, "the staged import is discarded");
        assert_eq!(fixture.status(), "available");
    }

    impl Fixture {
        fn pending_token(&self) -> Option<String> {
            json_import::pending_token(&self.pending)
        }
    }

    #[test]
    fn user_facing_messages_are_capitalised_sentences() {
        for message in [NOT_A_DIRECTORY, CHANGED_WHILE_PREVIEWING, NO_RELEASE, UNREADABLE] {
            assert!(message.chars().next().is_some_and(char::is_uppercase), "{message}");
        }
    }

    #[test]
    fn checking_for_a_release_leaves_stale_settings_untouched() {
        let fixture = fixture(json!({}));
        fixture.point_at(&fixture.publish("{\"a\":1}"));
        let before = crate::contacts_settings::stale_settings::make_stale(&fixture.paths);

        assert_eq!(fixture.status(), "available");

        before.assert_untouched(&fixture.paths);
    }
}
