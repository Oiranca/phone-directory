use std::{
    fmt,
    io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use serde_json::Value;

use crate::{
    contacts_settings::is_rfc3339_without_leap_second,
    data_paths::ManagedPaths,
    fs_json::{ensure_private_directory, read_file, write_file_atomically, FileAccessError},
};

const ROTATION_THRESHOLD_ENTRIES: usize = 5_000;
const AUDIT_ACTIONS: [&str; 8] = [
    "create",
    "update",
    "delete",
    "bulk-import",
    "bulk-merge",
    "dataset-replace",
    "restore-from-backup",
    "reset",
];
static SIDECAR_SEQUENCE: AtomicU64 = AtomicU64::new(0);

#[derive(Debug)]
pub enum AuditLogError {
    File(FileAccessError),
    InvalidData,
    Integrity { quarantine_file: Option<PathBuf> },
}

impl fmt::Display for AuditLogError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::File(error) => error.fmt(formatter),
            Self::InvalidData => write!(formatter, "invalid data in audit-log.json"),
            Self::Integrity { quarantine_file: Some(path) } => write!(
                formatter,
                "audit-log.json is corrupt; original bytes preserved in {}",
                path.file_name().unwrap_or_default().to_string_lossy(),
            ),
            Self::Integrity { quarantine_file: None } => write!(
                formatter,
                "audit-log.json is corrupt; manual recovery required",
            ),
        }
    }
}

impl std::error::Error for AuditLogError {}

impl From<FileAccessError> for AuditLogError {
    fn from(error: FileAccessError) -> Self {
        Self::File(error)
    }
}

pub struct AuditLog {
    integrity_error: Option<Option<PathBuf>>,
    rotation_threshold_entries: usize,
    #[cfg(test)]
    archive_override: Option<fn(&Path, &[Value]) -> Result<(), AuditLogError>>,
}

impl AuditLog {
    pub fn new() -> Self {
        Self {
            integrity_error: None,
            rotation_threshold_entries: ROTATION_THRESHOLD_ENTRIES,
            #[cfg(test)]
            archive_override: None,
        }
    }

    pub fn ensure_initialized(&mut self, paths: &ManagedPaths) -> Result<(), AuditLogError> {
        ensure_private_directory(&paths.data_directory)?;
        match read_file(&paths.audit_log_file_path) {
            Ok(_) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                write_file_atomically(&paths.audit_log_file_path, b"[]")?;
                Ok(())
            }
            Err(error) => Err(error.into()),
        }
    }

    pub fn read_entries(&mut self, paths: &ManagedPaths) -> Result<Vec<Value>, AuditLogError> {
        if let Some(quarantine_file) = &self.integrity_error {
            return Err(AuditLogError::Integrity { quarantine_file: quarantine_file.clone() });
        }

        let contents = match read_file(&paths.audit_log_file_path) {
            Ok(contents) => contents,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) if error.is_transient() => return Err(error.into()),
            Err(_) => return Err(self.latch(paths, None)),
        };
        let value: Value = serde_json::from_slice(&contents).map_err(|_| self.latch(paths, Some(&contents)))?;
        let entries = value.as_array().ok_or_else(|| self.latch(paths, Some(&contents)))?;
        if entries.iter().all(is_audit_entry) {
            Ok(entries.clone())
        } else {
            Err(self.latch(paths, Some(&contents)))
        }
    }

    pub fn append(&mut self, paths: &ManagedPaths, entry: Value) -> Result<(), AuditLogError> {
        if !is_audit_entry(&entry) {
            return Err(AuditLogError::InvalidData);
        }
        let mut entries = self.read_entries(paths)?;
        if entries.len() >= self.rotation_threshold_entries {
            self.archive(&paths.audit_log_file_path, &entries)?;
            entries.clear();
        }
        entries.push(entry);
        let contents = serde_json::to_vec_pretty(&entries).expect("audit entries are serializable");
        write_file_atomically(&paths.audit_log_file_path, &contents)?;
        Ok(())
    }

    pub fn recover(&mut self, paths: &ManagedPaths) -> Result<(), AuditLogError> {
        if self.integrity_error.is_none() {
            return Ok(());
        }
        write_file_atomically(&paths.audit_log_file_path, b"[]")?;
        self.integrity_error = None;
        Ok(())
    }

    fn latch(&mut self, paths: &ManagedPaths, contents: Option<&[u8]>) -> AuditLogError {
        let quarantine_file = contents.and_then(|contents| quarantine(&paths.audit_log_file_path, contents).ok());
        self.integrity_error = Some(quarantine_file.clone());
        AuditLogError::Integrity { quarantine_file }
    }

    fn archive(&self, path: &Path, entries: &[Value]) -> Result<(), AuditLogError> {
        #[cfg(test)]
        if let Some(archive) = self.archive_override {
            return archive(path, entries);
        }

        archive(path, entries)
    }
}

fn archive(path: &Path, entries: &[Value]) -> Result<(), AuditLogError> {
    let contents = serde_json::to_vec_pretty(entries).expect("audit entries are serializable");
    write_file_atomically(&sidecar_path(path, "archived"), &contents)?;
    Ok(())
}

fn is_audit_entry(value: &Value) -> bool {
    let Some(entry) = value.as_object() else { return false; };
    entry.get("timestamp").and_then(Value::as_str).is_some_and(is_rfc3339_without_leap_second)
        && entry.get("editor").is_some_and(Value::is_string)
        && entry.get("action").and_then(Value::as_str).is_some_and(|value| AUDIT_ACTIONS.contains(&value))
        && optional_string(entry, "recordId")
        && optional_string(entry, "recordName")
        && optional_nullable_string(entry, "reason")
        && optional_string(entry, "importSource")
        && entry.get("recordsAffected").is_none_or(Value::is_number)
        && entry.get("changes").is_none_or(valid_changes)
}

fn optional_string(entry: &serde_json::Map<String, Value>, field: &str) -> bool {
    entry.get(field).is_none_or(Value::is_string)
}

fn optional_nullable_string(entry: &serde_json::Map<String, Value>, field: &str) -> bool {
    entry.get(field).is_none_or(|value| value.is_null() || value.is_string())
}

fn valid_changes(value: &Value) -> bool {
    value.is_null() || value.as_object().is_some_and(|changes| {
        changes.values().all(|change| {
            change.as_object().is_some_and(|change| change.contains_key("new"))
        })
    })
}

fn quarantine(path: &Path, contents: &[u8]) -> Result<PathBuf, AuditLogError> {
    ensure_private_directory(path.parent().unwrap_or_else(|| Path::new(".")))?;
    let sidecar = sidecar_path(path, "corrupt");
    write_file_atomically(&sidecar, contents)?;
    Ok(sidecar)
}

fn sidecar_path(path: &Path, kind: &str) -> PathBuf {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let sequence = SIDECAR_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    path.with_file_name(format!("audit-log.{kind}-{nonce}-{}-{sequence}.json", std::process::id()))
}

#[cfg(test)]
mod tests {
    use std::{fs, path::PathBuf, sync::atomic::{AtomicU64, Ordering}};

    use serde_json::json;

    use crate::data_paths::managed_paths;

    use super::{AuditLog, AuditLogError};

    static SEQUENCE: AtomicU64 = AtomicU64::new(0);

    fn temporary_directory() -> PathBuf {
        std::env::temp_dir().join(format!("hospiagenda-audit-log-{}-{}", std::process::id(), SEQUENCE.fetch_add(1, Ordering::Relaxed)))
    }

    fn entry() -> serde_json::Value {
        json!({ "timestamp": "2026-06-01T00:00:00.000Z", "editor": "Admin", "action": "create" })
    }

    fn audit_log_with_rotation_threshold(rotation_threshold_entries: usize) -> AuditLog {
        AuditLog { integrity_error: None, rotation_threshold_entries, archive_override: None }
    }

    #[test]
    fn initializes_and_reads_existing_audit_entries() {
        let directory = temporary_directory();
        let paths = managed_paths(&directory);
        let mut audit_log = AuditLog::new();

        fs::create_dir_all(&directory).unwrap();
        audit_log.ensure_initialized(&paths).unwrap();
        audit_log.append(&paths, entry()).unwrap();

        assert_eq!(audit_log.read_entries(&paths).unwrap(), vec![entry()]);
        let _ = fs::remove_dir_all(directory);
    }

    #[test]
    fn initialization_preserves_an_existing_audit_log() {
        let directory = temporary_directory();
        let paths = managed_paths(&directory);
        fs::create_dir_all(&paths.data_directory).unwrap();
        fs::write(&paths.audit_log_file_path, serde_json::to_vec(&vec![entry()]).unwrap()).unwrap();
        let mut audit_log = AuditLog::new();

        audit_log.ensure_initialized(&paths).unwrap();

        assert_eq!(fs::read(&paths.audit_log_file_path).unwrap(), serde_json::to_vec(&vec![entry()]).unwrap());
        let _ = fs::remove_dir_all(directory);
    }

    #[test]
    fn corrupt_log_is_quarantined_and_latched_without_overwriting_original() {
        let directory = temporary_directory();
        let paths = managed_paths(&directory);
        fs::create_dir_all(&paths.data_directory).unwrap();
        let corrupt = b"{ invalid json";
        fs::write(&paths.audit_log_file_path, corrupt).unwrap();
        let mut audit_log = AuditLog::new();

        let error = audit_log.read_entries(&paths).unwrap_err();
        let AuditLogError::Integrity { quarantine_file: Some(sidecar) } = error else { panic!("expected quarantine"); };

        assert_eq!(fs::read(&paths.audit_log_file_path).unwrap(), corrupt);
        assert_eq!(fs::read(sidecar).unwrap(), corrupt);
        assert!(matches!(audit_log.read_entries(&paths), Err(AuditLogError::Integrity { .. })));
        let _ = fs::remove_dir_all(directory);
    }

    #[test]
    fn invalid_audit_schema_is_quarantined_like_malformed_json() {
        let directory = temporary_directory();
        let paths = managed_paths(&directory);
        fs::create_dir_all(&paths.data_directory).unwrap();
        fs::write(&paths.audit_log_file_path, br#"[{"timestamp":"2026-06-01T00:00:00.000Z","editor":"Admin","action":"create","changes":{"name":{}}}]"#).unwrap();
        let mut audit_log = AuditLog::new();

        assert!(matches!(audit_log.read_entries(&paths), Err(AuditLogError::Integrity { quarantine_file: Some(_) })));
        assert!(matches!(audit_log.append(&paths, entry()), Err(AuditLogError::Integrity { .. })));
        let _ = fs::remove_dir_all(directory);
    }

    #[test]
    fn reads_a_valid_log_larger_than_ten_mebibytes() {
        let directory = temporary_directory();
        let paths = managed_paths(&directory);
        fs::create_dir_all(&paths.data_directory).unwrap();
        let large_entry = json!({
            "timestamp": "2026-06-01T00:00:00.000Z",
            "editor": "x".repeat(10 * 1024 * 1024 + 1),
            "action": "create"
        });
        fs::write(&paths.audit_log_file_path, serde_json::to_vec(&vec![large_entry]).unwrap()).unwrap();
        let mut audit_log = AuditLog::new();

        assert_eq!(audit_log.read_entries(&paths).unwrap().len(), 1);
        let _ = fs::remove_dir_all(directory);
    }

    #[test]
    fn archives_the_active_log_at_the_rotation_threshold() {
        let directory = temporary_directory();
        let paths = managed_paths(&directory);
        fs::create_dir_all(&directory).unwrap();
        let mut audit_log = audit_log_with_rotation_threshold(2);
        let first = entry();
        let mut second = entry();
        second["action"] = json!("update");
        let mut third = entry();
        third["action"] = json!("delete");

        audit_log.ensure_initialized(&paths).unwrap();
        audit_log.append(&paths, first.clone()).unwrap();
        audit_log.append(&paths, second.clone()).unwrap();
        audit_log.append(&paths, third.clone()).unwrap();

        assert_eq!(audit_log.read_entries(&paths).unwrap(), vec![third]);
        let archive = fs::read_dir(&paths.data_directory).unwrap()
            .find_map(|entry| {
                let entry = entry.unwrap();
                entry.file_name().to_string_lossy().starts_with("audit-log.archived-").then_some(entry.path())
            })
            .expect("archive exists");
        assert_eq!(serde_json::from_slice::<Vec<serde_json::Value>>(&fs::read(archive).unwrap()).unwrap(), vec![first, second]);
        let _ = fs::remove_dir_all(directory);
    }

    #[test]
    fn archive_failure_during_rotation_preserves_the_active_log_bytes() {
        let directory = temporary_directory();
        let paths = managed_paths(&directory);
        fs::create_dir_all(&directory).unwrap();
        let mut audit_log = audit_log_with_rotation_threshold(1);
        audit_log.archive_override = Some(|_, _| Err(AuditLogError::InvalidData));
        audit_log.ensure_initialized(&paths).unwrap();
        audit_log.append(&paths, entry()).unwrap();
        let active_bytes = fs::read(&paths.audit_log_file_path).unwrap();

        assert!(audit_log.append(&paths, entry()).is_err());
        assert_eq!(fs::read(&paths.audit_log_file_path).unwrap(), active_bytes);
        let _ = fs::remove_dir_all(directory);
    }

    #[cfg(unix)]
    #[test]
    fn nontransient_read_errors_latch_the_log_without_overwriting_it() {
        let directory = temporary_directory();
        let paths = managed_paths(&directory);
        fs::create_dir_all(&paths.data_directory).unwrap();
        let target = directory.join("elsewhere.json");
        fs::write(&target, b"[]").unwrap();
        std::os::unix::fs::symlink(&target, &paths.audit_log_file_path).unwrap();
        let mut audit_log = AuditLog::new();

        assert!(matches!(audit_log.read_entries(&paths), Err(AuditLogError::Integrity { quarantine_file: None })));
        assert!(matches!(audit_log.append(&paths, entry()), Err(AuditLogError::Integrity { .. })));
        assert_eq!(fs::read(&target).unwrap(), b"[]");
        let _ = fs::remove_dir_all(directory);
    }

    #[test]
    fn recovery_replaces_a_latched_log_only_after_a_successful_write() {
        let directory = temporary_directory();
        let paths = managed_paths(&directory);
        fs::create_dir_all(&paths.data_directory).unwrap();
        fs::write(&paths.audit_log_file_path, b"bad json").unwrap();
        let mut audit_log = AuditLog::new();

        assert!(matches!(audit_log.read_entries(&paths), Err(AuditLogError::Integrity { .. })));
        audit_log.recover(&paths).unwrap();
        audit_log.append(&paths, entry()).unwrap();

        assert_eq!(audit_log.read_entries(&paths).unwrap(), vec![entry()]);
        let _ = fs::remove_dir_all(directory);
    }

    #[test]
    fn failed_recovery_keeps_the_integrity_latch() {
        let directory = temporary_directory();
        let paths = managed_paths(&directory);
        fs::create_dir_all(&paths.data_directory).unwrap();
        fs::write(&paths.audit_log_file_path, b"bad json").unwrap();
        let mut audit_log = AuditLog::new();

        assert!(matches!(audit_log.read_entries(&paths), Err(AuditLogError::Integrity { .. })));
        fs::remove_dir_all(&paths.data_directory).unwrap();
        assert!(audit_log.recover(&paths).is_err());

        assert!(matches!(audit_log.append(&paths, entry()), Err(AuditLogError::Integrity { .. })));
        let _ = fs::remove_dir_all(directory);
    }

    #[test]
    fn recovery_is_a_no_op_without_an_integrity_error() {
        let directory = temporary_directory();
        let paths = managed_paths(&directory);
        fs::create_dir_all(&paths.data_directory).unwrap();
        fs::write(&paths.audit_log_file_path, serde_json::to_vec(&vec![entry()]).unwrap()).unwrap();
        let mut audit_log = AuditLog::new();

        audit_log.recover(&paths).unwrap();

        assert_eq!(audit_log.read_entries(&paths).unwrap(), vec![entry()]);
        let _ = fs::remove_dir_all(directory);
    }
}
