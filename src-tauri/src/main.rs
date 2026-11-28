#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[allow(dead_code)]
mod data_paths;
#[allow(dead_code)]
mod fs_json;
#[allow(dead_code)]
mod contacts_settings;
#[allow(dead_code)]
mod audit_log;
#[allow(dead_code)]
mod backups;

use std::{
    path::{Path, PathBuf},
    sync::Mutex,
    thread,
    time::Duration,
};

use data_paths::{managed_paths, resolve_portable_data_root, ManagedPaths};
use tauri::{Emitter, Manager, State};

const AUTO_BACKUP_FAILURE_EVENT: &str = "auto_backup_failure";

fn current_managed_paths(app: &tauri::AppHandle) -> Result<ManagedPaths, String> {
    let executable_path = std::env::current_exe().map_err(|error| error.to_string())?;
    let app_image_path = std::env::var_os("APPIMAGE").map(PathBuf::from);
    let app_data_root = resolve_app_data_root(
        &executable_path,
        app_image_path.as_deref(),
        !cfg!(debug_assertions),
        || app.path().app_data_dir().map_err(|error| error.to_string()),
    )?;

    Ok(managed_paths(&app_data_root))
}

fn resolve_app_data_root(
    executable_path: &Path,
    app_image_path: Option<&Path>,
    is_packaged: bool,
    fallback: impl FnOnce() -> Result<PathBuf, String>,
) -> Result<PathBuf, String> {
    resolve_portable_data_root(executable_path, app_image_path, is_packaged)
        .map_or_else(fallback, Ok)
}

#[tauri::command]
fn get_bootstrap_data(app: tauri::AppHandle) -> Result<serde_json::Value, String> {
    let paths = current_managed_paths(&app)?;
    contacts_settings::bootstrap(&paths).map_err(|error| error.to_string())
}

#[tauri::command]
fn get_settings_defaults(app: tauri::AppHandle) -> Result<serde_json::Value, String> {
    let paths = current_managed_paths(&app)?;
    Ok(contacts_settings::editable_settings(&contacts_settings::default_settings(&paths)))
}

#[tauri::command]
fn create_backup(app: tauri::AppHandle) -> Result<(), String> {
    backups::create_backup(&current_managed_paths(&app)?).map(|_| ()).map_err(|error| error.to_string())
}

#[tauri::command]
fn list_backups(app: tauri::AppHandle) -> Result<Vec<serde_json::Value>, String> {
    backups::list_backups(&current_managed_paths(&app)?)
        .map(|items| items.into_iter().map(backup_item_value).collect())
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn restore_backup(
    app: tauri::AppHandle,
    backup_file_name: String,
    audit_log: State<'_, Mutex<audit_log::AuditLog>>,
) -> Result<serde_json::Value, String> {
    let paths = current_managed_paths(&app)?;
    restore_backup_at_paths(&paths, &backup_file_name, &audit_log)
}

#[tauri::command]
fn reset_dataset(
    app: tauri::AppHandle,
    audit_log: State<'_, Mutex<audit_log::AuditLog>>,
) -> Result<serde_json::Value, String> {
    let paths = current_managed_paths(&app)?;
    reset_dataset_at_paths(&paths, &audit_log)
}

fn restore_backup_at_paths(
    paths: &ManagedPaths,
    backup_file_name: &str,
    audit_log: &Mutex<audit_log::AuditLog>,
) -> Result<serde_json::Value, String> {
    restore_backup_at_paths_with(paths, backup_file_name, audit_log, || {})
}

fn restore_backup_at_paths_with<F>(
    paths: &ManagedPaths,
    backup_file_name: &str,
    audit_log: &Mutex<audit_log::AuditLog>,
    after_restore: F,
) -> Result<serde_json::Value, String>
where
    F: FnOnce(),
{
    let settings = contacts_settings::read_managed_settings(&paths).map_err(|error| error.to_string())?;
    let contacts = backups::restore_backup(paths, backup_file_name).map_err(|error| error.to_string())?;
    after_restore();
    record_restore_audit(audit_log, paths, &settings, contacts["records"].as_array().map_or(0, Vec::len), backup_file_name);
    import_result_value(contacts, &settings)
}

fn reset_dataset_at_paths(
    paths: &ManagedPaths,
    audit_log: &Mutex<audit_log::AuditLog>,
) -> Result<serde_json::Value, String> {
    reset_dataset_at_paths_with(paths, audit_log, || {})
}

fn reset_dataset_at_paths_with<F>(
    paths: &ManagedPaths,
    audit_log: &Mutex<audit_log::AuditLog>,
    after_reset: F,
) -> Result<serde_json::Value, String>
where
    F: FnOnce(),
{
    let settings = contacts_settings::read_managed_settings(paths).map_err(|error| error.to_string())?;
    let (contacts, _) = backups::reset_dataset(paths).map_err(|error| error.to_string())?;
    after_reset();
    record_reset_audit(audit_log, paths, &settings);
    bootstrap_value(contacts, &settings)
}

#[tauri::command]
fn recover_audit_log(app: tauri::AppHandle, audit_log: State<'_, Mutex<audit_log::AuditLog>>) -> Result<(), String> {
    let paths = current_managed_paths(&app)?;
    let mut audit_log = audit_log.lock().map_err(|_| "audit log state is unavailable".to_owned())?;
    match audit_log.read_entries(&paths) {
        Ok(_) => Ok(()),
        Err(audit_log::AuditLogError::Integrity { .. }) => audit_log.recover(&paths).map_err(|error| error.to_string()),
        Err(error) => Err(error.to_string()),
    }
}

fn backup_item_value(item: backups::BackupItem) -> serde_json::Value {
    serde_json::json!({
        "fileName": item.file_name,
        "createdAt": item.created_at,
        "sizeBytes": item.size_bytes,
    })
}

fn bootstrap_value(contacts: contacts_settings::ContactsDataset, settings: &serde_json::Value) -> Result<serde_json::Value, String> {
    Ok(serde_json::json!({
        "contacts": contacts,
        "settings": contacts_settings::editable_settings(settings),
    }))
}

fn import_result_value(contacts: contacts_settings::ContactsDataset, settings: &serde_json::Value) -> Result<serde_json::Value, String> {
    let record_count = contacts["records"].as_array().map_or(0, Vec::len);
    let mut result = bootstrap_value(contacts, settings)?;
    result["recordCount"] = serde_json::Value::from(record_count);
    Ok(result)
}

fn record_restore_audit(
    audit_log: &Mutex<audit_log::AuditLog>,
    paths: &ManagedPaths,
    settings: &serde_json::Value,
    records_affected: usize,
    import_source: &str,
) {
    append_audit_nonblocking(audit_log, paths, settings, "restore-from-backup", records_affected, Some(import_source));
}

fn record_reset_audit(audit_log: &Mutex<audit_log::AuditLog>, paths: &ManagedPaths, settings: &serde_json::Value) {
    append_audit_nonblocking(audit_log, paths, settings, "reset", 0, None);
}

fn append_audit_nonblocking(
    audit_log: &Mutex<audit_log::AuditLog>,
    paths: &ManagedPaths,
    settings: &serde_json::Value,
    action: &str,
    records_affected: usize,
    import_source: Option<&str>,
) {
    let Ok(mut audit_log) = audit_log.lock() else { return; };
    let mut entry = serde_json::json!({
        "timestamp": backups::format_rfc3339(std::time::SystemTime::now()),
        "editor": settings["editorName"].as_str().filter(|name| !name.trim().is_empty()).unwrap_or("Editor local"),
        "action": action,
        "recordsAffected": records_affected,
    });
    if let Some(import_source) = import_source {
        entry["importSource"] = serde_json::Value::String(import_source.to_owned());
    }
    let _ = audit_log.append(paths, entry);
}

fn auto_backup_delay(settings: &serde_json::Value) -> Option<Duration> {
    let backup = settings.pointer("/ui/autoBackup")?;
    if !backup.get("enabled")?.as_bool()? || backup.get("trigger")?.as_str()? != "intervalHours" {
        return None;
    }
    Some(Duration::from_secs(backup.get("intervalHours")?.as_u64()?.saturating_mul(60 * 60)))
}

fn starts_backup_on_launch(settings: &serde_json::Value) -> bool {
    settings.pointer("/ui/autoBackup/enabled").and_then(serde_json::Value::as_bool).unwrap_or(false)
        && settings.pointer("/ui/autoBackup/trigger").and_then(serde_json::Value::as_str) == Some("launch")
}

fn run_auto_backup_schedule<F, S, E>(settings: &serde_json::Value, mut backup: F, mut sleep: S, mut emit_failure: E)
where
    F: FnMut() -> Result<(), String>,
    S: FnMut(Duration) -> bool,
    E: FnMut(serde_json::Value),
{
    if starts_backup_on_launch(settings) {
        emit_auto_backup_result(&mut backup, &mut emit_failure);
        return;
    }

    let Some(delay) = auto_backup_delay(settings) else { return; };
    while sleep(delay) {
        emit_auto_backup_result(&mut backup, &mut emit_failure);
    }
}

fn emit_auto_backup_result<F, E>(backup: &mut F, emit_failure: &mut E)
where
    F: FnMut() -> Result<(), String>,
    E: FnMut(serde_json::Value),
{
    if let Err(message) = backup() {
        emit_failure(serde_json::json!({ "message": message }));
    }
}

fn create_auto_backup(paths: &ManagedPaths) -> Result<(), String> {
    backups::create_auto_backup(paths).map(|_| ()).map_err(|error| error.to_string())
}

fn initialize_auto_backup_settings(paths: &ManagedPaths) -> Result<serde_json::Value, String> {
    contacts_settings::bootstrap(paths).map_err(|error| error.to_string())?;
    contacts_settings::read_managed_settings(paths).map_err(|error| error.to_string())
}

fn initialize_and_run_auto_backup<F, S, E>(
    paths: &ManagedPaths,
    backup: F,
    sleep: S,
    emit_failure: E,
) -> Result<(), String>
where
    F: FnMut() -> Result<(), String>,
    S: FnMut(Duration) -> bool,
    E: FnMut(serde_json::Value),
{
    let settings = initialize_auto_backup_settings(paths)?;
    run_auto_backup_schedule(&settings, backup, sleep, emit_failure);
    Ok(())
}

fn start_auto_backup_once<F>(started: &Mutex<bool>, launch: F) -> Result<(), String>
where
    F: FnOnce(),
{
    let mut started = started.lock().map_err(|_| "automatic backup scheduler is unavailable".to_owned())?;
    if *started {
        return Ok(());
    }
    *started = true;
    drop(started);
    launch();
    Ok(())
}

#[tauri::command]
fn start_auto_backup(app: tauri::AppHandle, started: State<'_, Mutex<bool>>) -> Result<(), String> {
    start_auto_backup_once(&started, || run_auto_backup(app))?;
    Ok(())
}

fn run_auto_backup(app: tauri::AppHandle) {
    thread::spawn(move || {
        let paths = match current_managed_paths(&app) {
            Ok(paths) => paths,
            Err(message) => {
                let _ = app.emit(AUTO_BACKUP_FAILURE_EVENT, serde_json::json!({ "message": message }));
                return;
            }
        };
        let result = initialize_and_run_auto_backup(
            &paths,
            || create_auto_backup(&paths),
            |delay| { thread::sleep(delay); true },
            |payload| { let _ = app.emit(AUTO_BACKUP_FAILURE_EVENT, payload); },
        );
        if let Err(error) = result {
            let _ = app.emit(AUTO_BACKUP_FAILURE_EVENT, serde_json::json!({ "message": error }));
        }
    });
}

fn main() {
    tauri::Builder::default()
        .manage(Mutex::new(audit_log::AuditLog::new()))
        .manage(Mutex::new(false))
        .setup(|app| {
            if let Ok(paths) = current_managed_paths(app.handle()) {
                let _ = app.state::<Mutex<audit_log::AuditLog>>().lock()
                    .map(|mut audit_log| audit_log.ensure_initialized(&paths));
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_bootstrap_data,
            get_settings_defaults,
            create_backup,
            list_backups,
            restore_backup,
            reset_dataset,
            recover_audit_log,
            start_auto_backup,
        ])
        .run(tauri::generate_context!())
        .expect("error while running HospiAgenda")
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        path::{Path, PathBuf},
        sync::{atomic::{AtomicU64, AtomicUsize, Ordering}, Mutex},
    };

    use serde_json::{json, Value};

    use super::{
        auto_backup_delay, initialize_and_run_auto_backup, initialize_auto_backup_settings,
        reset_dataset_at_paths_with, resolve_app_data_root, restore_backup_at_paths_with, run_auto_backup_schedule,
        start_auto_backup_once, starts_backup_on_launch,
    };

    static SEQUENCE: AtomicU64 = AtomicU64::new(0);

    fn initialized_paths() -> crate::data_paths::ManagedPaths {
        let directory = std::env::temp_dir().join(format!(
            "hospiagenda-main-{}-{}",
            std::process::id(),
            SEQUENCE.fetch_add(1, Ordering::Relaxed),
        ));
        let paths = crate::data_paths::managed_paths(&directory);
        fs::create_dir_all(&paths.data_directory).unwrap();
        fs::create_dir_all(&paths.backup_directory).unwrap();
        crate::contacts_settings::write_settings(
            &paths.settings_file_path,
            &crate::contacts_settings::default_settings(&paths),
        )
        .unwrap();
        crate::contacts_settings::write_contacts(
            &paths.contacts_file_path,
            &crate::contacts_settings::default_contacts(),
        )
        .unwrap();
        paths
    }

    #[test]
    fn portable_root_does_not_call_the_platform_fallback() {
        let portable_root = Path::new("/Volumes/HospiAgenda");

        let root = resolve_app_data_root(
            &portable_root.join("HospiAgenda"),
            None,
            true,
            || Err("platform data directory is unavailable".to_owned()),
        )
        .unwrap();

        assert_eq!(root, portable_root.join("portable-data"));
    }

    #[test]
    fn development_uses_the_platform_fallback() {
        let fallback = PathBuf::from("/tmp/hospiagenda-data");

        let root = resolve_app_data_root(
            Path::new("/tmp/HospiAgenda"),
            None,
            false,
            || Ok(fallback.clone()),
        )
        .unwrap();

        assert_eq!(root, fallback);
    }

    #[test]
    fn schedules_enabled_interval_backups() {
        let settings = json!({ "ui": { "autoBackup": { "enabled": true, "trigger": "intervalHours", "intervalHours": 2 } } });

        assert_eq!(auto_backup_delay(&settings), Some(std::time::Duration::from_secs(7_200)));
    }

    #[test]
    fn starts_enabled_launch_backups_once() {
        let settings = json!({ "ui": { "autoBackup": { "enabled": true, "trigger": "launch" } } });

        assert!(starts_backup_on_launch(&settings));
        assert!(auto_backup_delay(&settings).is_none());
    }

    #[test]
    fn fresh_profile_initializes_before_launch_backup_runs() {
        let directory = std::env::temp_dir().join(format!(
            "hospiagenda-scheduler-{}-{}",
            std::process::id(),
            SEQUENCE.fetch_add(1, Ordering::Relaxed),
        ));
        let paths = crate::data_paths::managed_paths(&directory);
        fs::create_dir_all(&paths.app_data_root).unwrap();

        initialize_and_run_auto_backup(
            &paths,
            || panic!("default backup is disabled"),
            |_| panic!("default backup is disabled"),
            |_| panic!("default backup is disabled"),
        )
        .unwrap();

        let mut settings = initialize_auto_backup_settings(&paths).unwrap();
        settings["ui"]["autoBackup"]["enabled"] = Value::Bool(true);
        settings["ui"]["autoBackup"]["trigger"] = Value::String("launch".to_owned());
        crate::contacts_settings::write_settings(&paths.settings_file_path, &settings).unwrap();
        let mut backups = 0;
        initialize_and_run_auto_backup(
            &paths,
            || { backups += 1; Ok(()) },
            |_| panic!("launch must not sleep"),
            |_| panic!("backup must succeed"),
        )
        .unwrap();

        assert_eq!(backups, 1);
        fs::remove_dir_all(paths.app_data_root).unwrap();
    }

    #[test]
    fn does_not_schedule_disabled_or_edit_count_backups() {
        let disabled = json!({ "ui": { "autoBackup": { "enabled": false, "trigger": "intervalHours", "intervalHours": 2 } } });
        let edit_count = json!({ "ui": { "autoBackup": { "enabled": true, "trigger": "editCount", "intervalHours": 2 } } });

        assert!(auto_backup_delay(&disabled).is_none());
        assert!(!starts_backup_on_launch(&edit_count));
        assert!(auto_backup_delay(&edit_count).is_none());
    }

    #[test]
    fn restore_and_reset_record_audit_entries_through_their_operations() {
        let paths = initialized_paths();
        crate::backups::create_backup(&paths).unwrap();
        let backup_name = crate::backups::list_backups(&paths).unwrap().remove(0).file_name;
        let audit_log = Mutex::new(crate::audit_log::AuditLog::new());
        audit_log.lock().unwrap().ensure_initialized(&paths).unwrap();

        let restored = restore_backup_at_paths_with(&paths, &backup_name, &audit_log, || {}).unwrap();
        assert_eq!(restored["recordCount"], restored["contacts"]["records"].as_array().unwrap().len());
        reset_dataset_at_paths_with(&paths, &audit_log, || {}).unwrap();

        let entries = audit_log.lock().unwrap().read_entries(&paths).unwrap();
        assert_eq!(entries.iter().map(|entry| entry["action"].as_str()).collect::<Vec<_>>(), [Some("restore-from-backup"), Some("reset")]);
        fs::remove_dir_all(paths.app_data_root).unwrap();
    }

    #[test]
    fn corrupt_audit_does_not_block_a_completed_reset_operation() {
        let paths = initialized_paths();
        let audit_log = Mutex::new(crate::audit_log::AuditLog::new());
        fs::write(&paths.audit_log_file_path, b"{ corrupt").unwrap();

        let result = reset_dataset_at_paths_with(&paths, &audit_log, || {}).unwrap();

        assert_eq!(result["contacts"]["records"], json!([]));
        assert_eq!(crate::contacts_settings::read_contacts(&paths.contacts_file_path).unwrap()["records"], json!([]));
        fs::remove_dir_all(paths.app_data_root).unwrap();
    }

    #[test]
    fn does_not_reread_settings_after_restore_or_reset() {
        let paths = initialized_paths();
        crate::backups::create_backup(&paths).unwrap();
        let backup_name = crate::backups::list_backups(&paths).unwrap().remove(0).file_name;
        let audit_log = Mutex::new(crate::audit_log::AuditLog::new());

        let restored = restore_backup_at_paths_with(&paths, &backup_name, &audit_log, || {
            fs::remove_file(&paths.settings_file_path).unwrap();
        });

        assert!(restored.is_ok());
        crate::contacts_settings::write_settings(&paths.settings_file_path, &crate::contacts_settings::default_settings(&paths)).unwrap();
        let reset = reset_dataset_at_paths_with(&paths, &audit_log, || {
            fs::remove_file(&paths.settings_file_path).unwrap();
        });
        assert!(reset.is_ok());
        fs::remove_dir_all(paths.app_data_root).unwrap();
    }

    #[test]
    fn launch_and_interval_schedule_execute_automatic_backups() {
        let launch = json!({ "ui": { "autoBackup": { "enabled": true, "trigger": "launch" } } });
        let interval = json!({ "ui": { "autoBackup": { "enabled": true, "trigger": "intervalHours", "intervalHours": 2 } } });
        let mut launches = 0;
        let mut intervals = 0;

        run_auto_backup_schedule(&launch, || { launches += 1; Ok(()) }, |_| panic!("launch must not sleep"), |_| panic!("launch backup succeeded"));
        let mut sleeps = 0;
        run_auto_backup_schedule(&interval, || { intervals += 1; Ok(()) }, |_| {
            sleeps += 1;
            sleeps == 1
        }, |_| panic!("interval backup succeeded"));

        assert_eq!((launches, intervals), (1, 1));
    }

    #[test]
    fn automatic_backup_failures_emit_the_failure_payload() {
        let mut payload = Value::Null;

        run_auto_backup_schedule(
            &json!({ "ui": { "autoBackup": { "enabled": true, "trigger": "launch" } } }),
            || Err("backup unavailable".to_owned()),
            |_| panic!("launch must not sleep"),
            |failure| payload = failure,
        );

        assert_eq!(payload, json!({ "message": "backup unavailable" }));
    }

    #[test]
    fn starts_the_automatic_backup_scheduler_once_after_listener_registration() {
        let started = Mutex::new(false);
        let launches = AtomicUsize::new(0);

        start_auto_backup_once(&started, || { launches.fetch_add(1, Ordering::Relaxed); }).unwrap();
        start_auto_backup_once(&started, || { launches.fetch_add(1, Ordering::Relaxed); }).unwrap();

        assert_eq!(launches.load(Ordering::Relaxed), 1);
    }
}
