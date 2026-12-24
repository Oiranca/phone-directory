use std::{
    fmt,
    io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use cap_std::fs::Dir;

use serde_json::Value;

use crate::{
    contacts_settings::{configured_paths, configured_paths_without_writing, default_contacts, parse_contacts_bytes as parse_dataset_bytes, write_contacts, AppSettings, ContactsDataset, ContactsSettingsError},
    data_paths::ManagedPaths,
    fs_json::{ensure_private_directory, filesystem_error, open_verified_directory, read_file, write_new_file, FileAccessError},
};

const CONTACTS_PREFIX: &str = "contacts-";
const AUTO_BACKUP_PREFIX: &str = "auto-backup-";
const BEEPERS_DELETE_PREFIX: &str = "beepers-before-delete-";
static BACKUP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

#[derive(Debug)]
pub enum BackupError {
    File(FileAccessError),
    Contacts(ContactsSettingsError),
    InvalidBackupName,
    EmptyBackup,
}

impl fmt::Display for BackupError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::File(error) => error.fmt(formatter),
            Self::Contacts(error) => error.fmt(formatter),
            Self::InvalidBackupName => write!(formatter, "backup file name is invalid"),
            Self::EmptyBackup => write!(formatter, "backup file is empty"),
        }
    }
}

impl std::error::Error for BackupError {}
impl From<FileAccessError> for BackupError { fn from(error: FileAccessError) -> Self { Self::File(error) } }
impl From<ContactsSettingsError> for BackupError { fn from(error: ContactsSettingsError) -> Self { Self::Contacts(error) } }

impl BackupError {
    /// Operation, I/O kind and raw OS code when there is one; never a file or directory name.
    pub fn technical_detail(&self) -> String {
        match self {
            Self::File(error) | Self::Contacts(ContactsSettingsError::File(error)) => error.technical_detail(),
            Self::Contacts(_) => "datos de configuración no válidos".to_owned(),
            Self::InvalidBackupName => "nombre de copia de seguridad no válido".to_owned(),
            Self::EmptyBackup => "copia de seguridad vacía".to_owned(),
        }
    }
}

pub struct BackupItem {
    pub file_name: String,
    pub created_at: String,
    pub size_bytes: usize,
}

pub fn create_backup(paths: &ManagedPaths) -> Result<String, BackupError> {
    let (contacts_path, backup_directory, settings) = configured_paths(paths)?;
    create_backup_from(&contacts_path, &backup_directory, CONTACTS_PREFIX, retention_count(&settings))
}

pub fn create_auto_backup(paths: &ManagedPaths) -> Result<String, BackupError> {
    let (contacts_path, backup_directory, settings) = configured_paths(paths)?;
    create_backup_from(&contacts_path, &backup_directory, AUTO_BACKUP_PREFIX, retention_count(&settings))
}

pub fn create_beepers_delete_backup(paths: &ManagedPaths) -> Result<String, BackupError> {
    let (_, backup_directory, settings) = configured_paths(paths)?;
    create_backup_from(
        &paths.beepers_file_path,
        &backup_directory,
        BEEPERS_DELETE_PREFIX,
        retention_count(&settings),
    )
}

pub fn list_backups(paths: &ManagedPaths) -> Result<Vec<BackupItem>, BackupError> {
    let (_, backup_directory, _) = configured_paths_without_writing(paths)?;
    // Listing is read-only: a missing directory means no backups yet, and is not created.
    let directory = match open_verified_directory(&backup_directory) {
        Ok(directory) => directory,
        // Only an existing parent proves the directory is simply absent; a missing ancestor
        // (an unplugged drive) stays an error.
        Err(error) if error.kind() == io::ErrorKind::NotFound && backup_directory.parent().is_some_and(Path::is_dir) => {
            return Ok(Vec::new())
        }
        Err(error) => return Err(error.into()),
    };
    let mut backups = Vec::new();
    for entry in directory.entries().map_err(|error| file_error("list backups", &backup_directory, error))? {
        let entry = entry.map_err(|error| file_error("list backups", &backup_directory, error))?;
        let file_name = entry.file_name().to_string_lossy().into_owned();
        if !is_backup_name(&file_name) { continue; }
        if !entry.file_type().map_err(|error| file_error("inspect backup", &backup_directory, error))?.is_file() { continue; }
        let path = backup_directory.join(&file_name);
        let metadata = entry.metadata().map_err(|error| file_error("inspect backup", &path, error))?;
        if metadata.len() == 0 { continue; }
        let size_bytes = usize::try_from(metadata.len())
            .map_err(|_| file_error("inspect backup", &path, io::Error::from(io::ErrorKind::FileTooLarge)))?;
        let created_at = metadata.created().or_else(|_| metadata.modified())
            .map(|time| format_rfc3339(time.into_std()))
            .map_err(|error| file_error("inspect backup", &path, error))?;
        backups.push(BackupItem { file_name, created_at, size_bytes });
    }
    backups.sort_by(|left, right| right.created_at.cmp(&left.created_at).then_with(|| right.file_name.cmp(&left.file_name)));
    Ok(backups)
}

pub fn restore_backup(paths: &ManagedPaths, file_name: &str) -> Result<ContactsDataset, BackupError> {
    restore_backup_with_write(paths, file_name, write_contacts)
}

fn restore_backup_with_write<F>(
    paths: &ManagedPaths,
    file_name: &str,
    write: F,
) -> Result<ContactsDataset, BackupError>
where
    F: FnOnce(&Path, &ContactsDataset) -> Result<(), ContactsSettingsError>,
{
    let (contacts_path, backup_directory, settings) = configured_paths(paths)?;
    let source = backup_path(&backup_directory, file_name)?;
    let contents = read_file(&source)?;
    if contents.is_empty() { return Err(BackupError::EmptyBackup); }
    let restored = parse_contacts_bytes(&source, &contents)?;
    create_backup_from(&contacts_path, &backup_directory, CONTACTS_PREFIX, retention_count(&settings))?;
    write(&contacts_path, &restored)?;
    Ok(restored)
}

pub fn reset_dataset(paths: &ManagedPaths) -> Result<(ContactsDataset, Option<String>), BackupError> {
    let (contacts_path, backup_directory, settings) = configured_paths(paths)?;
    let backup = match read_file(&contacts_path) {
        Ok(_) => Some(create_backup_from(&contacts_path, &backup_directory, CONTACTS_PREFIX, retention_count(&settings))?),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(error.into()),
    };
    let empty = empty_dataset(&settings);
    write_contacts(&contacts_path, &empty)?;
    Ok((empty, backup))
}

fn create_backup_from(source: &Path, backup_directory: &Path, prefix: &str, retention: usize) -> Result<String, BackupError> {
    create_backup_from_bytes(&read_file(source)?, backup_directory, prefix, retention)
}

/// Writes `contents` as a new backup named after `prefix` in the configured backup directory.
pub(crate) fn create_prefixed_backup(paths: &ManagedPaths, prefix: &str, contents: &[u8]) -> Result<String, BackupError> {
    let (_, backup_directory, settings) = configured_paths(paths)?;
    create_backup_from_bytes(contents, &backup_directory, prefix, retention_count(&settings))
}

fn create_backup_from_bytes(contents: &[u8], backup_directory: &Path, prefix: &str, retention: usize) -> Result<String, BackupError> {
    ensure_private_directory(backup_directory)?;
    for _ in 0..100 {
        let file_name = backup_file_name(prefix);
        let path = backup_directory.join(&file_name);
        match write_new_file(&path, contents) {
            Ok(()) => {
                // A completed backup still protects the data if retention cannot run.
                let _ = prune_backups(backup_directory, prefix, retention, &file_name);
                return Ok(file_name);
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error.into()),
        }
    }
    Err(BackupError::File(file_error("create backup", backup_directory, io::Error::from(io::ErrorKind::AlreadyExists))))
}

fn backup_file_name(prefix: &str) -> String {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
    let sequence = BACKUP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    format!("{prefix}{nanos}-{}-{sequence}.json", std::process::id())
}

fn backup_path(directory: &Path, file_name: &str) -> Result<PathBuf, BackupError> {
    if !is_backup_name(file_name) || Path::new(file_name).file_name().is_none_or(|name| name != file_name) {
        return Err(BackupError::InvalidBackupName);
    }
    Ok(directory.join(file_name))
}

fn is_backup_name(file_name: &str) -> bool {
    file_name.ends_with(".json") && (file_name.starts_with(CONTACTS_PREFIX) || file_name.starts_with(AUTO_BACKUP_PREFIX))
}

fn prune_backups(directory_path: &Path, prefix: &str, retention: usize, newest: &str) -> Result<(), BackupError> {
    let directory = open_directory(directory_path)?;
    prune_open_directory(&directory, directory_path, prefix, retention, newest)
}

fn prune_open_directory(directory: &Dir, directory_path: &Path, prefix: &str, retention: usize, newest: &str) -> Result<(), BackupError> {
    let mut entries = Vec::new();
    for entry in directory.entries().map_err(|error| file_error("list backups", directory_path, error))? {
        let entry = entry.map_err(|error| file_error("list backups", directory_path, error))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with(prefix) && name.ends_with(".json") && entry.file_type().map_err(|error| file_error("inspect backup", directory_path, error))?.is_file() {
            let metadata = entry.metadata().map_err(|error| file_error("inspect backup", directory_path, error))?;
            let created = metadata.created().or_else(|_| metadata.modified())
                .map_err(|error| file_error("inspect backup", directory_path, error))?;
            entries.push((name, created, entry));
        }
    }
    entries.sort_by(|left, right| right.1.cmp(&left.1).then_with(|| right.0.cmp(&left.0)));
    let keep = retention.max(1).min(5);
    for (index, (name, _, entry)) in entries.into_iter().enumerate() {
        if index >= keep && name != newest { entry.remove_file().map_err(|error| file_error("remove backup", directory_path, error))?; }
    }
    Ok(())
}

fn open_directory(path: &Path) -> Result<Dir, BackupError> {
    ensure_private_directory(path)?;
    open_verified_directory(path).map_err(BackupError::from)
}

fn retention_count(settings: &AppSettings) -> usize {
    settings.pointer("/ui/autoBackup/retentionCount").and_then(Value::as_u64).unwrap_or(5) as usize
}

fn parse_contacts_bytes(path: &Path, contents: &[u8]) -> Result<ContactsDataset, BackupError> {
    parse_dataset_bytes(contents, path).map_err(BackupError::from)
}

pub(crate) fn format_rfc3339(time: SystemTime) -> String {
    let seconds = time.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() as i64;
    let days = seconds.div_euclid(86_400);
    let seconds_of_day = seconds.rem_euclid(86_400);
    let (year, month, day) = civil_date(days);
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z", seconds_of_day / 3600, (seconds_of_day / 60) % 60, seconds_of_day % 60)
}

fn civil_date(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    (year + (mp >= 10) as i64, mp + if mp < 10 { 3 } else { -9 }, doy - (153 * mp + 2) / 5 + 1)
}

fn empty_dataset(settings: &AppSettings) -> Value {
    let mut empty = default_contacts();
    empty["exportedAt"] = Value::String(format_rfc3339(SystemTime::now()));
    empty["metadata"]["recordCount"] = Value::from(0);
    empty["metadata"]["generatedFrom"] = Value::String("recovery-reset".to_owned());
    empty["metadata"]["generatedBy"] = Value::String("app-recovery-reset".to_owned());
    empty["metadata"]["editorName"] = Value::String(settings["editorName"].as_str().filter(|value| !value.trim().is_empty()).unwrap_or("Editor local").to_owned());
    empty["metadata"]["typeCounts"] = serde_json::json!({});
    empty["metadata"]["areaCounts"] = serde_json::json!({});
    empty["records"] = Value::Array(Vec::new());
    empty
}

fn file_error(operation: &'static str, path: &Path, error: io::Error) -> FileAccessError {
    filesystem_error(operation, path, error)
}

#[cfg(test)]
mod tests {
    use std::{fs, io, path::{Path, PathBuf}, sync::atomic::{AtomicU64, Ordering}};

    use serde_json::{json, Value};

    use crate::{
        contacts_settings::{default_contacts, default_settings, is_rfc3339_without_leap_second, read_contacts, write_contacts, write_settings},
        data_paths::managed_paths,
    };

    use super::{create_auto_backup, create_backup, file_error, list_backups, open_directory, prune_open_directory, reset_dataset, restore_backup, restore_backup_with_write, BackupError, CONTACTS_PREFIX};

    static SEQUENCE: AtomicU64 = AtomicU64::new(0);

    fn temporary_directory() -> PathBuf {
        std::env::temp_dir().join(format!("hospiagenda-backups-{}-{}", std::process::id(), SEQUENCE.fetch_add(1, Ordering::Relaxed)))
    }

    fn initialized_paths() -> crate::data_paths::ManagedPaths {
        let directory = temporary_directory();
        let paths = managed_paths(&directory);
        fs::create_dir_all(&paths.data_directory).unwrap();
        fs::create_dir_all(&paths.backup_directory).unwrap();
        write_contacts(&paths.contacts_file_path, &default_contacts()).unwrap();
        write_settings(&paths.settings_file_path, &default_settings(&paths)).unwrap();
        paths
    }

    #[test]
    fn creates_distinct_backups_and_skips_empty_orphans_when_listing() {
        let paths = initialized_paths();

        let first = create_backup(&paths).unwrap();
        let second = create_backup(&paths).unwrap();
        fs::write(paths.backup_directory.join("contacts-crash-orphan.json"), b"").unwrap();
        let listed = list_backups(&paths).unwrap();

        assert_ne!(first, second);
        assert_eq!(listed.len(), 2);
        assert!(listed.iter().all(|backup| backup.size_bytes > 0));
        fs::remove_dir_all(paths.app_data_root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn lists_non_empty_backups_without_reading_their_contents() {
        use std::os::unix::fs::PermissionsExt;

        let paths = initialized_paths();
        let backup = paths.backup_directory.join("contacts-unreadable.json");
        fs::write(&backup, b"backup").unwrap();
        fs::set_permissions(&backup, fs::Permissions::from_mode(0o000)).unwrap();

        let listed = list_backups(&paths).unwrap();

        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].file_name, "contacts-unreadable.json");
        fs::set_permissions(&backup, fs::Permissions::from_mode(0o600)).unwrap();
        fs::remove_dir_all(paths.app_data_root).unwrap();
    }

    #[test]
    fn creates_auto_backups_with_their_own_prefix() {
        let paths = initialized_paths();

        let backup = create_auto_backup(&paths).unwrap();

        assert!(backup.starts_with("auto-backup-"));
        assert!(paths.backup_directory.join(backup).is_file());
        fs::remove_dir_all(paths.app_data_root).unwrap();
    }

    #[test]
    fn listing_rebases_legacy_stale_paths_in_memory_without_rewriting_settings() {
        // A legacy settings file (no managedPaths) from the same-named root on a drive that is gone.
        let paths = managed_paths(&temporary_directory().join("mac"));
        fs::create_dir_all(&paths.data_directory).unwrap();
        fs::create_dir_all(&paths.backup_directory).unwrap();
        write_contacts(&paths.contacts_file_path, &default_contacts()).unwrap();
        let stale_root = temporary_directory().join("mac");
        let mut settings = default_settings(&paths);
        settings["dataFilePath"] = json!(stale_root.join("data").join("contacts.json"));
        settings["backupDirectoryPath"] = json!(stale_root.join("backups"));
        settings.as_object_mut().unwrap().remove("managedPaths");
        fs::write(&paths.settings_file_path, serde_json::to_vec_pretty(&settings).unwrap()).unwrap();
        let before = fs::read(&paths.settings_file_path).unwrap();
        fs::write(paths.backup_directory.join("contacts-current.json"), b"{}").unwrap();

        let listed = list_backups(&paths).unwrap();

        assert_eq!(fs::read(&paths.settings_file_path).unwrap(), before);
        assert_eq!(listed.len(), 1, "the rebased backup directory is the one listed");
        fs::remove_dir_all(paths.app_data_root.parent().unwrap()).unwrap();
    }

    #[test]
    fn listing_a_missing_backup_directory_is_empty_and_does_not_create_it() {
        let paths = initialized_paths();
        fs::remove_dir_all(&paths.backup_directory).unwrap();

        let listed = list_backups(&paths).unwrap();

        assert!(listed.is_empty());
        assert!(!paths.backup_directory.exists());
        fs::remove_dir_all(paths.app_data_root).unwrap();
    }

    #[test]
    fn technical_detail_names_operation_kind_and_raw_os_code_but_no_path_name() {
        let error = BackupError::File(file_error("list backups", Path::new("/home/alice-secret/backups/alice-secret.json"), io::Error::from_raw_os_error(13)));

        assert_eq!(error.technical_detail(), "operación: listar copias de seguridad; tipo de error: permiso denegado (PermissionDenied); código del sistema: 13");
    }

    #[test]
    fn technical_detail_names_common_kinds_in_spanish_with_the_raw_identifier() {
        let label = |kind: io::ErrorKind| BackupError::File(file_error("list backups", Path::new("x"), io::Error::from(kind))).technical_detail();

        for (kind, expected) in [
            (io::ErrorKind::PermissionDenied, "permiso denegado (PermissionDenied)"),
            (io::ErrorKind::NotFound, "no encontrado (NotFound)"),
            (io::ErrorKind::AlreadyExists, "ya existe (AlreadyExists)"),
            (io::ErrorKind::InvalidInput, "entrada no válida (InvalidInput)"),
            (io::ErrorKind::InvalidData, "datos no válidos (InvalidData)"),
            (io::ErrorKind::ReadOnlyFilesystem, "sistema de archivos de solo lectura (ReadOnlyFilesystem)"),
            (io::ErrorKind::TimedOut, "tiempo de espera agotado (TimedOut)"),
            (io::ErrorKind::Interrupted, "operación interrumpida (Interrupted)"),
            (io::ErrorKind::WouldBlock, "recurso ocupado (WouldBlock)"),
            (io::ErrorKind::UnexpectedEof, "fin de archivo inesperado (UnexpectedEof)"),
            (io::ErrorKind::BrokenPipe, "otro (BrokenPipe)"),
        ] {
            assert_eq!(label(kind), format!("operación: listar copias de seguridad; tipo de error: {expected}"));
        }
    }

    #[test]
    fn technical_detail_omits_the_os_code_when_there_is_none() {
        let error = BackupError::File(file_error("list backups", Path::new("/home/alice-secret"), io::Error::from(io::ErrorKind::InvalidInput)));

        assert_eq!(error.technical_detail(), "operación: listar copias de seguridad; tipo de error: entrada no válida (InvalidInput)");
    }

    #[test]
    fn technical_detail_covers_file_errors_wrapped_by_the_settings_layer() {
        let file = file_error("open directory", Path::new("/home/alice-secret"), io::Error::from_raw_os_error(13));
        let error = BackupError::Contacts(crate::contacts_settings::ContactsSettingsError::File(file));

        assert_eq!(error.technical_detail(), "operación: abrir directorio; tipo de error: permiso denegado (PermissionDenied); código del sistema: 13");
    }

    #[test]
    fn technical_detail_falls_back_to_a_spanish_message_for_other_errors() {
        assert_eq!(BackupError::InvalidBackupName.technical_detail(), "nombre de copia de seguridad no válido");
    }

    #[test]
    fn listing_under_a_missing_parent_directory_is_an_error() {
        let paths = initialized_paths();
        let mut settings = default_settings(&paths);
        settings["backupDirectoryPath"] = json!(paths.app_data_root.join("unplugged").join("backups"));
        settings["managedPaths"]["backupDirectoryPath"] = json!(false);
        write_settings(&paths.settings_file_path, &settings).unwrap();

        assert!(list_backups(&paths).is_err());
        assert!(!paths.app_data_root.join("unplugged").exists());
        fs::remove_dir_all(paths.app_data_root).unwrap();
    }

    #[test]
    fn a_backup_directory_that_is_a_file_fails_with_a_technical_detail() {
        let paths = initialized_paths();
        fs::remove_dir_all(&paths.backup_directory).unwrap();
        fs::write(&paths.backup_directory, b"x").unwrap();

        let error = list_backups(&paths).err().expect("listing fails");

        let detail = error.technical_detail();
        assert!(detail.contains("tipo de error:"), "{detail}");
        assert!(detail.contains("código del sistema:"), "{detail}");
        assert!(!detail.contains("backups"), "{detail}");
        fs::remove_dir_all(paths.app_data_root).unwrap();
    }

    #[test]
    fn restore_validates_before_creating_a_pre_restore_backup() {
        let paths = initialized_paths();
        let original = fs::read(&paths.contacts_file_path).unwrap();
        fs::write(paths.backup_directory.join("contacts-empty.json"), b"").unwrap();

        let error = restore_backup(&paths, "contacts-empty.json").unwrap_err();

        assert!(matches!(error, BackupError::EmptyBackup));
        assert_eq!(fs::read(&paths.contacts_file_path).unwrap(), original);
        assert!(list_backups(&paths).unwrap().is_empty());
        fs::remove_dir_all(paths.app_data_root).unwrap();
    }

    #[test]
    fn restore_rejects_invalid_schema_without_touching_current_or_creating_a_backup() {
        let paths = initialized_paths();
        let original = fs::read(&paths.contacts_file_path).unwrap();
        fs::write(
            paths.backup_directory.join("contacts-invalid.json"),
            br#"{"records":[]}"#,
        ).unwrap();

        let backups_before = list_backups(&paths).unwrap().len();

        assert!(restore_backup(&paths, "contacts-invalid.json").is_err());

        assert_eq!(fs::read(&paths.contacts_file_path).unwrap(), original);
        assert_eq!(list_backups(&paths).unwrap().len(), backups_before);
        fs::remove_dir_all(paths.app_data_root).unwrap();
    }

    #[test]
    fn restore_replaces_contacts_only_after_preserving_the_current_dataset() {
        let paths = initialized_paths();
        let mut backup_dataset = default_contacts();
        backup_dataset["records"][0]["displayName"] = json!("Backup record");
        write_contacts(&paths.backup_directory.join("contacts-legacy.json"), &backup_dataset).unwrap();
        let mut current = default_contacts();
        current["records"][0]["displayName"] = json!("Current record");
        write_contacts(&paths.contacts_file_path, &current).unwrap();

        let restored = restore_backup(&paths, "contacts-legacy.json").unwrap();

        assert_eq!(restored["records"][0]["displayName"], "Backup record");
        assert_eq!(read_contacts(&paths.contacts_file_path).unwrap()["records"][0]["displayName"], "Backup record");
        assert!(list_backups(&paths).unwrap().iter().any(|backup| backup.file_name.starts_with("contacts-")));
        fs::remove_dir_all(paths.app_data_root).unwrap();
    }

    #[test]
    fn restore_keeps_current_data_and_pre_restore_backup_when_final_write_fails() {
        let paths = initialized_paths();
        let original = fs::read(&paths.contacts_file_path).unwrap();
        write_contacts(&paths.backup_directory.join("contacts-restore.json"), &default_contacts()).unwrap();

        let error = restore_backup_with_write(&paths, "contacts-restore.json", |_, _| {
            Err(crate::contacts_settings::ContactsSettingsError::from(file_error(
                "replace file", Path::new("contacts.json"), io::Error::other("disk full"),
            )))
        })
        .unwrap_err();

        assert!(matches!(error, BackupError::Contacts(_)));
        assert_eq!(fs::read(&paths.contacts_file_path).unwrap(), original);
        assert!(list_backups(&paths).unwrap().iter().any(|backup| fs::read(paths.backup_directory.join(&backup.file_name)).unwrap() == original));
        fs::remove_dir_all(paths.app_data_root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn pruning_uses_the_opened_directory_after_its_path_is_substituted() {
        let paths = initialized_paths();
        let held_directory = open_directory(&paths.backup_directory).unwrap();
        let retained_directory = paths.app_data_root.join("retained-backups");
        let outside_directory = paths.app_data_root.join("outside-backups");
        fs::write(paths.backup_directory.join("contacts-old.json"), b"old").unwrap();
        fs::write(paths.backup_directory.join("contacts-new.json"), b"new").unwrap();
        fs::create_dir(&outside_directory).unwrap();
        fs::write(outside_directory.join("contacts-outside.json"), b"outside").unwrap();
        fs::rename(&paths.backup_directory, &retained_directory).unwrap();
        std::os::unix::fs::symlink(&outside_directory, &paths.backup_directory).unwrap();

        prune_open_directory(&held_directory, &paths.backup_directory, CONTACTS_PREFIX, 1, "contacts-new.json").unwrap();

        assert!(!retained_directory.join("contacts-old.json").exists());
        assert!(retained_directory.join("contacts-new.json").exists());
        assert_eq!(fs::read(outside_directory.join("contacts-outside.json")).unwrap(), b"outside");
        fs::remove_file(&paths.backup_directory).unwrap();
        fs::remove_dir_all(paths.app_data_root).unwrap();
    }

    #[test]
    fn reset_preserves_corrupt_bytes_before_writing_an_empty_dataset() {
        let paths = initialized_paths();
        let corrupt = b"{ not-json";
        fs::write(&paths.contacts_file_path, corrupt).unwrap();

        let (reset, backup) = reset_dataset(&paths).unwrap();
        let backup = backup.expect("corrupt contacts are backed up before reset");

        assert_eq!(fs::read(paths.backup_directory.join(backup)).unwrap(), corrupt);
        assert!(reset["records"].as_array().unwrap().is_empty());
        assert!(read_contacts(&paths.contacts_file_path).unwrap()["records"].as_array().unwrap().is_empty());
        fs::remove_dir_all(paths.app_data_root).unwrap();
    }

    #[test]
    fn restore_rejects_names_that_escape_the_backup_directory() {
        let paths = initialized_paths();

        let error = restore_backup(&paths, "../contacts.json").unwrap_err();

        assert!(matches!(error, BackupError::InvalidBackupName));
        fs::remove_dir_all(paths.app_data_root).unwrap();
    }

    #[test]
    fn retains_only_configured_contacts_backups_without_pruning_auto_backups() {
        let paths = initialized_paths();
        let mut settings = default_settings(&paths);
        settings["ui"]["autoBackup"]["retentionCount"] = json!(1);
        write_settings(&paths.settings_file_path, &settings).unwrap();
        write_contacts(&paths.backup_directory.join("contacts-legacy.json"), &default_contacts()).unwrap();
        write_contacts(&paths.backup_directory.join("auto-backup-legacy.json"), &default_contacts()).unwrap();

        let newest = create_backup(&paths).unwrap();
        let listed = list_backups(&paths).unwrap();

        assert!(listed.iter().any(|backup| backup.file_name == newest));
        assert!(listed.iter().any(|backup| backup.file_name == "auto-backup-legacy.json"));
        assert_eq!(listed.iter().filter(|backup| backup.file_name.starts_with("contacts-")).count(), 1);
        fs::remove_dir_all(paths.app_data_root).unwrap();
    }

    #[test]
    fn reset_uses_a_current_rfc3339_export_time() {
        let paths = initialized_paths();

        let (reset, _) = reset_dataset(&paths).unwrap();

        assert!(is_rfc3339_without_leap_second(reset["exportedAt"].as_str().unwrap()));
        assert_ne!(reset["exportedAt"], "1970-01-01T00:00:00Z");
        fs::remove_dir_all(paths.app_data_root).unwrap();
    }

    #[test]
    fn creates_a_backup_at_configured_custom_paths() {
        let paths = initialized_paths();
        let custom_data = paths.app_data_root.join("custom").join("contacts.json");
        let custom_backups = paths.app_data_root.join("custom-backups");
        fs::create_dir_all(custom_data.parent().unwrap()).unwrap();
        write_contacts(&custom_data, &default_contacts()).unwrap();
        let mut settings = default_settings(&paths);
        settings["dataFilePath"] = Value::String(custom_data.to_string_lossy().into_owned());
        settings["backupDirectoryPath"] = Value::String(custom_backups.to_string_lossy().into_owned());
        settings["managedPaths"] = json!({ "dataFilePath": false, "backupDirectoryPath": false });
        write_settings(&paths.settings_file_path, &settings).unwrap();

        let backup = create_backup(&paths).unwrap();

        assert!(custom_backups.join(backup).is_file());
        fs::remove_dir_all(paths.app_data_root).unwrap();
    }
}
