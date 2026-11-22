use std::{
    fmt,
    fs::{self},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    thread,
    time::Duration,
};
use cap_std::{
    ambient_authority,
    fs::{Dir, DirBuilder, File as CapFile, OpenOptions as CapOpenOptions},
};

#[cfg(unix)]
use cap_std::fs::{DirBuilderExt as CapDirBuilderExt, OpenOptionsExt as CapOpenOptionsExt};
#[cfg(unix)]
use std::os::unix::fs::{MetadataExt, PermissionsExt};

const PRIVATE_DIRECTORY_MODE: u32 = 0o700;
const SENSITIVE_FILE_MODE: u32 = 0o600;
const RENAME_RETRY_ATTEMPTS: usize = 5;
const RENAME_RETRY_DELAY: Duration = Duration::from_millis(50);
static TEMPORARY_FILE_SEQUENCE: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Eq, PartialEq)]
pub struct FileAccessError {
    operation: &'static str,
    file_name: String,
    kind: io::ErrorKind,
}

impl FileAccessError {
    pub fn kind(&self) -> io::ErrorKind {
        self.kind
    }
}

impl fmt::Display for FileAccessError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{} failed for {}", self.operation, self.file_name)
    }
}

impl std::error::Error for FileAccessError {}

pub type FileAccessResult<T> = Result<T, FileAccessError>;

pub fn ensure_private_directory(directory: &Path) -> FileAccessResult<()> {
    assert_path_chain_is_not_symlink(directory, true)?;
    let parent_path = directory.parent().unwrap_or_else(|| Path::new("."));
    let name = directory.file_name().unwrap_or_else(|| std::ffi::OsStr::new("data"));
    let parent = Dir::open_ambient_dir(parent_path, ambient_authority())
        .map_err(|error| filesystem_error("open directory", parent_path, error))?;
    let mut options = DirBuilder::new();
    options.recursive(true);

    #[cfg(unix)]
    options.mode(PRIVATE_DIRECTORY_MODE);

    parent
        .create_dir_with(name, &options)
        .map_err(|error| filesystem_error("create directory", directory, error))?;
    let _verified = parent
        .open_dir(name)
        .map_err(|error| filesystem_error("open directory", directory, error))?;

    #[cfg(unix)]
    _verified
        .into_std_file()
        .set_permissions(fs::Permissions::from_mode(PRIVATE_DIRECTORY_MODE))
        .map_err(|error| filesystem_error("secure directory", directory, error))?;

    Ok(())
}

pub fn read_file(path: &Path) -> FileAccessResult<Vec<u8>> {
    read_file_up_to(path, usize::MAX)
}

pub fn read_file_up_to(path: &Path, maximum_bytes: usize) -> FileAccessResult<Vec<u8>> {
    let (parent, name) = open_verified_parent(path, false)?;
    let file = parent
        .open(&name)
        .map_err(|error| filesystem_error("read file", path, error))?;
    assert_relative_path_matches_open_file(&parent, &name, &file)
        .map_err(|error| filesystem_error("read file", path, error))?;
    let file = file.into_std();
    let mut contents = Vec::new();
    file.take(maximum_bytes.saturating_add(1) as u64)
        .read_to_end(&mut contents)
        .map_err(|error| filesystem_error("read file", path, error))?;
    if contents.len() > maximum_bytes {
        return Err(filesystem_error(
            "read file",
            path,
            io::Error::from(io::ErrorKind::FileTooLarge),
        ));
    }
    Ok(contents)
}

pub fn write_file_atomically(path: &Path, contents: &[u8]) -> FileAccessResult<()> {
    let (parent, name) = open_verified_parent(path, true)?;
    write_file_atomically_inner(&parent, &name, contents)
        .map_err(|error| filesystem_error("replace file", path, error))
}

fn write_file_atomically_inner(parent: &Dir, name: &Path, contents: &[u8]) -> io::Result<()> {
    write_file_atomically_with_replace(
        parent,
        name,
        contents,
        RENAME_RETRY_ATTEMPTS,
        RENAME_RETRY_DELAY,
        &mut |source, target| parent.rename(source, parent, target),
    )
}

fn write_file_atomically_with_replace<F>(
    parent: &Dir,
    name: &Path,
    contents: &[u8],
    attempts: usize,
    delay: Duration,
    replace: &mut F,
) -> io::Result<()>
where
    F: FnMut(&Path, &Path) -> io::Result<()>,
{
    write_file_atomically_with_replace_and_write(
        parent,
        name,
        contents,
        attempts,
        delay,
        replace,
        &mut |file, contents| {
            file.write_all(contents)?;
            file.sync_all()
        },
    )
}

fn write_file_atomically_with_replace_and_write<F, W>(
    parent: &Dir,
    name: &Path,
    contents: &[u8],
    attempts: usize,
    delay: Duration,
    replace: &mut F,
    write: &mut W,
) -> io::Result<()>
where
    F: FnMut(&Path, &Path) -> io::Result<()>,
    W: FnMut(&mut CapFile, &[u8]) -> io::Result<()>,
{
    let (temporary_path, mut temporary_file) = create_adjacent_file(parent, name, "tmp")?;
    let result = (|| {
        write(&mut temporary_file, contents)?;
        assert_relative_path_matches_open_file(parent, &temporary_path, &temporary_file)?;
        match rename_with_retry(&temporary_path, name, attempts, delay, replace) {
            Ok(()) => sync_parent_directory(parent),
            Err(error) if is_transient_replace_error(&error) => {
                replace_through_staging_file(parent, name, contents, attempts, delay, replace, write)
            }
            Err(error) => Err(error),
        }
    })();

    remove_open_file_if_unchanged(parent, &temporary_path, &temporary_file);
    result
}

fn replace_through_staging_file<F, W>(
    parent: &Dir,
    name: &Path,
    contents: &[u8],
    attempts: usize,
    delay: Duration,
    replace: &mut F,
    write: &mut W,
) -> io::Result<()>
where
    F: FnMut(&Path, &Path) -> io::Result<()>,
    W: FnMut(&mut CapFile, &[u8]) -> io::Result<()>,
{
    let (staging_path, mut staging_file) = create_adjacent_file(parent, name, "new")?;
    let result = (|| {
        write(&mut staging_file, contents)?;
        assert_relative_path_matches_open_file(parent, &staging_path, &staging_file)?;
        rename_with_retry(&staging_path, name, attempts, delay, replace)?;
        sync_parent_directory(parent)
    })();

    remove_open_file_if_unchanged(parent, &staging_path, &staging_file);
    result
}

fn remove_open_file_if_unchanged(parent: &Dir, path: &Path, file: &CapFile) {
    if assert_relative_path_matches_open_file(parent, path, file).is_ok() {
        let _ = parent.remove_file(path);
    }
}

fn create_adjacent_file(parent: &Dir, name: &Path, suffix: &str) -> io::Result<(PathBuf, CapFile)> {
    let file_name = name.file_name().unwrap_or_else(|| std::ffi::OsStr::new("data"));

    for _ in 0..RENAME_RETRY_ATTEMPTS {
        let sequence = TEMPORARY_FILE_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let temporary_path = PathBuf::from(format!(
            ".{}.{}.{}.{}",
            file_name.to_string_lossy(),
            std::process::id(),
            sequence,
            suffix
        ));
        let mut options = CapOpenOptions::new();
        options.read(true).write(true).create_new(true);

        #[cfg(unix)]
        options.mode(SENSITIVE_FILE_MODE);

        match parent.open_with(&temporary_path, &options) {
            Ok(file) => return Ok((temporary_path, file)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }

    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "could not reserve an adjacent temporary file",
    ))
}

fn rename_with_retry<F>(
    source: &Path,
    target: &Path,
    attempts: usize,
    delay: Duration,
    replace: &mut F,
) -> io::Result<()>
where
    F: FnMut(&Path, &Path) -> io::Result<()>,
{
    retry_transient_replace(attempts, delay, || replace(source, target))
}

fn retry_transient_replace<F>(attempts: usize, delay: Duration, mut operation: F) -> io::Result<()>
where
    F: FnMut() -> io::Result<()>,
{
    let mut last_error = None;

    for attempt in 0..attempts.max(1) {
        match operation() {
            Ok(()) => return Ok(()),
            Err(error) if is_transient_replace_error(&error) => {
                last_error = Some(error);
                if attempt + 1 < attempts {
                    thread::sleep(delay.saturating_mul(1_u32 << attempt));
                }
            }
            Err(error) => return Err(error),
        }
    }

    Err(last_error.expect("at least one rename attempt is required"))
}

fn assert_path_chain_is_not_symlink(path: &Path, allow_missing_leaf: bool) -> FileAccessResult<()> {
    let components: Vec<_> = path.ancestors().collect();

    for (index, current) in components.iter().rev().enumerate() {
        if current.as_os_str().is_empty() {
            continue;
        }

        if is_allowed_system_alias_root(current, index) {
            continue;
        }

        match fs::symlink_metadata(current) {
            Ok(metadata) => {
                #[cfg(windows)]
                let is_reparse_point = is_windows_reparse_point(current)
                    .map_err(|error| filesystem_error("verify path", current, error))?;
                #[cfg(not(windows))]
                let is_reparse_point = false;

                if metadata.file_type().is_symlink() || is_reparse_point {
                    return Err(filesystem_error(
                        "verify path",
                        current,
                        io::Error::from(io::ErrorKind::InvalidInput),
                    ));
                }
            }
            Err(error)
                if allow_missing_leaf
                    && index + 1 == components.len()
                    && error.kind() == io::ErrorKind::NotFound =>
            {
                return Ok(());
            }
            Err(error) => return Err(filesystem_error("verify path", current, error)),
        }
    }

    Ok(())
}

#[cfg(windows)]
fn is_windows_reparse_point(path: &Path) -> io::Result<bool> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
            GetFileAttributesW, FILE_ATTRIBUTE_REPARSE_POINT, INVALID_FILE_ATTRIBUTES,
    };

    let path: Vec<_> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let attributes = unsafe { GetFileAttributesW(path.as_ptr()) };
    if attributes == INVALID_FILE_ATTRIBUTES {
        return Err(io::Error::last_os_error());
    }

    Ok(attributes & FILE_ATTRIBUTE_REPARSE_POINT != 0)
}

fn is_allowed_system_alias_root(path: &Path, index: usize) -> bool {
    #[cfg(unix)]
    return index == 1 && (path == Path::new("/tmp") || path == Path::new("/var"));

    #[cfg(not(unix))]
    {
        let _ = (path, index);
        false
    }
}

fn open_verified_parent(path: &Path, allow_missing_leaf: bool) -> FileAccessResult<(Dir, PathBuf)> {
    assert_path_chain_is_not_symlink(path, allow_missing_leaf)?;
    let parent_path = path.parent().unwrap_or_else(|| Path::new("."));
    let name = path
        .file_name()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("data"));
    let parent = Dir::open_ambient_dir(parent_path, ambient_authority())
        .map_err(|error| filesystem_error("open directory", parent_path, error))?;
    let metadata = fs::symlink_metadata(parent_path)
        .map_err(|error| filesystem_error("verify path", parent_path, error))?;
    if metadata.file_type().is_symlink() {
        return Err(filesystem_error(
            "verify path",
            parent_path,
            io::Error::from(io::ErrorKind::InvalidInput),
        ));
    }

    Ok((parent, name))
}

fn assert_relative_path_matches_open_file(parent: &Dir, path: &Path, file: &CapFile) -> io::Result<()> {
    let metadata = parent.symlink_metadata(path)?;
    let current = parent.open(path)?;

    if metadata.file_type().is_symlink() || !matches_open_file(file, &current)? {
        return Err(io::Error::from(io::ErrorKind::InvalidInput));
    }

    Ok(())
}

fn matches_open_file(opened: &CapFile, current: &CapFile) -> io::Result<bool> {
    #[cfg(unix)]
    {
        let opened = opened.try_clone()?.into_std().metadata()?;
        let current = current.try_clone()?.into_std().metadata()?;
        return Ok(opened.dev() == current.dev() && opened.ino() == current.ino());
    }

    #[cfg(windows)]
    {
        return Ok(windows_file_identity(&opened.try_clone()?.into_std())?
            == windows_file_identity(&current.try_clone()?.into_std())?);
    }

    #[cfg(not(any(unix, windows)))]
    Ok(false)
}

#[cfg(windows)]
fn windows_file_identity(file: &std::fs::File) -> io::Result<(u32, u64)> {
    use std::{mem::MaybeUninit, os::windows::io::AsRawHandle};
    use windows_sys::Win32::{
        Foundation::HANDLE,
        Storage::FileSystem::{GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION},
    };

    let mut information = MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::zeroed();
    // GetFileInformationByHandle is required because std's Windows file-index metadata is unstable.
    let succeeded = unsafe {
        GetFileInformationByHandle(file.as_raw_handle() as HANDLE, information.as_mut_ptr())
    };
    if succeeded == 0 {
        return Err(io::Error::last_os_error());
    }

    let information = unsafe { information.assume_init() };
    let index = (u64::from(information.nFileIndexHigh) << 32) | u64::from(information.nFileIndexLow);
    Ok((information.dwVolumeSerialNumber, index))
}

fn sync_parent_directory(parent: &Dir) -> io::Result<()> {
    #[cfg(unix)]
    {
        parent.try_clone()?.into_std_file().sync_all()
    }

    #[cfg(not(unix))]
    {
        let _ = parent;
        Ok(())
    }
}

fn is_transient_replace_error(error: &io::Error) -> bool {
    #[cfg(windows)]
    return matches!(error.raw_os_error(), Some(5 | 80 | 183));

    #[cfg(not(windows))]
    matches!(error.raw_os_error(), Some(1 | 17))
}

fn filesystem_error(operation: &'static str, path: &Path, error: io::Error) -> FileAccessError {
    FileAccessError {
        operation,
        file_name: path
            .file_name()
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| std::ffi::OsStr::new("<root>"))
            .to_string_lossy()
            .into_owned(),
        kind: error.kind(),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        read_file, read_file_up_to, retry_transient_replace, write_file_atomically,
        write_file_atomically_with_replace_and_write,
    };
    #[cfg(unix)]
    use super::{ensure_private_directory, write_file_atomically_with_replace};
    use cap_std::{ambient_authority, fs::{Dir, File as CapFile}};
    use std::{
        fs,
        io,
        path::{Path, PathBuf},
        sync::{
            atomic::{AtomicU64, Ordering},
            Mutex,
        },
        time::Duration,
    };

    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt;

    static TEST_DIRECTORY_SEQUENCE: AtomicU64 = AtomicU64::new(0);

    fn test_directory() -> PathBuf {
        let sequence = TEST_DIRECTORY_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!("hospiagenda-fs-json-{}-{sequence}", std::process::id()))
    }

    fn remove_test_directory(directory: &Path) {
        let _ = fs::remove_dir_all(directory);
    }

    #[cfg(unix)]
    const TRANSIENT_RENAME_ERROR: i32 = 1;
    #[cfg(windows)]
    const TRANSIENT_RENAME_ERROR: i32 = 5;

    #[test]
    fn retries_transient_replace_errors_before_succeeding() {
        let calls = Mutex::new(0);

        retry_transient_replace(3, Duration::ZERO, || {
            let mut calls = calls.lock().unwrap();
            *calls += 1;
            if *calls < 3 {
                Err(io::Error::from_raw_os_error(TRANSIENT_RENAME_ERROR))
            } else {
                Ok(())
            }
        })
        .unwrap();

        assert_eq!(*calls.lock().unwrap(), 3);
    }

    #[cfg(unix)]
    #[test]
    fn preserves_the_existing_target_and_cleans_up_when_replacements_fail() {
        let directory = test_directory();
        let target = directory.join("contacts.json");
        fs::create_dir(&directory).unwrap();
        fs::write(&target, b"original").unwrap();
        let parent = Dir::open_ambient_dir(&directory, ambient_authority()).unwrap();
        let calls = Mutex::new(0);
        let mut replace = |_: &Path, _: &Path| {
            *calls.lock().unwrap() += 1;
            Err(io::Error::from_raw_os_error(1))
        };

        write_file_atomically_with_replace(
            &parent,
            Path::new("contacts.json"),
            b"updated",
            1,
            Duration::ZERO,
            &mut replace,
        )
        .unwrap_err();

        assert_eq!(*calls.lock().unwrap(), 2);
        assert_eq!(fs::read(&target).unwrap(), b"original");
        assert_eq!(fs::read_dir(&directory).unwrap().count(), 1);
        remove_test_directory(&directory);
    }

    #[test]
    fn writes_with_no_leftover_staging_files() {
        let directory = test_directory();
        fs::create_dir(&directory).unwrap();
        let path = directory.join("contacts.json");

        write_file_atomically(&path, b"updated").unwrap();

        assert_eq!(fs::read(&path).unwrap(), b"updated");
        assert_eq!(fs::read_dir(&directory).unwrap().count(), 1);
        remove_test_directory(&directory);
    }

    #[test]
    fn rejects_files_larger_than_the_requested_read_limit() {
        let directory = test_directory();
        let path = directory.join("contacts.json");
        fs::create_dir(&directory).unwrap();
        fs::write(&path, b"12345").unwrap();

        let error = read_file_up_to(&path, 4).unwrap_err();

        assert_eq!(error.kind(), io::ErrorKind::FileTooLarge);
        remove_test_directory(&directory);
    }

    #[test]
    fn preserves_existing_contents_and_cleans_up_when_writing_fails() {
        let directory = test_directory();
        let target = directory.join("contacts.json");
        fs::create_dir(&directory).unwrap();
        fs::write(&target, b"original").unwrap();
        let parent = Dir::open_ambient_dir(&directory, ambient_authority()).unwrap();
        let mut replace = |_: &Path, _: &Path| unreachable!("replace after a failed write");
        let mut write = |_: &mut CapFile, _: &[u8]| Err(io::Error::other("disk full"));

        write_file_atomically_with_replace_and_write(
            &parent,
            Path::new("contacts.json"),
            b"updated",
            1,
            Duration::ZERO,
            &mut replace,
            &mut write,
        )
        .unwrap_err();

        assert_eq!(fs::read(&target).unwrap(), b"original");
        assert_eq!(fs::read_dir(&directory).unwrap().count(), 1);
        remove_test_directory(&directory);
    }

    #[cfg(unix)]
    #[test]
    fn keeps_a_substituted_temporary_file_during_staging_fallback_cleanup() {
        let directory = test_directory();
        let target = directory.join("contacts.json");
        let parent = {
            fs::create_dir(&directory).unwrap();
            fs::write(&target, b"original").unwrap();
            Dir::open_ambient_dir(&directory, ambient_authority()).unwrap()
        };
        let calls = Mutex::new(0);
        let mut replace = |source: &Path, target: &Path| {
            let mut calls = calls.lock().unwrap();
            *calls += 1;

            if *calls == 1 {
                parent.remove_file(source).unwrap();
                fs::write(directory.join(source), b"substituted").unwrap();
                return Err(io::Error::from_raw_os_error(1));
            }

            parent.rename(source, &parent, target)
        };

        write_file_atomically_with_replace(
            &parent,
            Path::new("contacts.json"),
            b"updated",
            1,
            Duration::ZERO,
            &mut replace,
        )
        .unwrap();

        assert_eq!(fs::read(&target).unwrap(), b"updated");
        assert_eq!(
            fs::read_dir(&directory)
                .unwrap()
                .find_map(|entry| {
                    let entry = entry.unwrap();
                    entry.file_name().to_string_lossy().ends_with(".tmp").then_some(entry.path())
                })
                .map(fs::read)
                .transpose()
                .unwrap(),
            Some(b"substituted".to_vec())
        );
        remove_test_directory(&directory);
    }

    #[cfg(unix)]
    #[test]
    fn keeps_a_substituted_staging_file_after_a_failed_replacement() {
        let directory = test_directory();
        let target = directory.join("contacts.json");
        let parent = {
            fs::create_dir(&directory).unwrap();
            fs::write(&target, b"original").unwrap();
            Dir::open_ambient_dir(&directory, ambient_authority()).unwrap()
        };
        let calls = Mutex::new(0);
        let mut replace = |source: &Path, _: &Path| {
            let mut calls = calls.lock().unwrap();
            *calls += 1;

            if *calls == 2 {
                parent.remove_file(source).unwrap();
                fs::write(directory.join(source), b"substituted").unwrap();
            }

            Err(io::Error::from_raw_os_error(1))
        };

        write_file_atomically_with_replace(
            &parent,
            Path::new("contacts.json"),
            b"updated",
            1,
            Duration::ZERO,
            &mut replace,
        )
        .unwrap_err();

        assert_eq!(fs::read(&target).unwrap(), b"original");
        assert_eq!(
            fs::read_dir(&directory)
                .unwrap()
                .find_map(|entry| {
                    let entry = entry.unwrap();
                    entry.file_name().to_string_lossy().ends_with(".new").then_some(entry.path())
                })
                .map(fs::read)
                .transpose()
                .unwrap(),
            Some(b"substituted".to_vec())
        );
        remove_test_directory(&directory);
    }

    #[cfg(unix)]
    #[test]
    fn replaces_through_staging_when_the_primary_rename_fails() {
        let directory = test_directory();
        let target = directory.join("contacts.json");
        fs::create_dir(&directory).unwrap();
        fs::write(&target, b"original").unwrap();
        let parent = Dir::open_ambient_dir(&directory, ambient_authority()).unwrap();
        let calls = Mutex::new(0);
        let mut replace = |source: &Path, target: &Path| {
            let mut calls = calls.lock().unwrap();
            *calls += 1;
            if *calls == 1 {
                Err(io::Error::from_raw_os_error(1))
            } else {
                parent.rename(source, &parent, target)
            }
        };

        write_file_atomically_with_replace(
            &parent,
            Path::new("contacts.json"),
            b"updated",
            1,
            Duration::ZERO,
            &mut replace,
        )
        .unwrap();

        assert_eq!(fs::read(&target).unwrap(), b"updated");
        assert_eq!(fs::read_dir(&directory).unwrap().count(), 1);
        remove_test_directory(&directory);
    }

    #[test]
    fn preserves_existing_contents_when_the_parent_directory_is_missing() {
        let directory = test_directory();
        fs::create_dir(&directory).unwrap();
        let existing = directory.join("contacts.json");
        fs::write(&existing, b"original").unwrap();

        let error = write_file_atomically(&directory.join("missing").join("contacts.json"), b"updated")
            .unwrap_err();

        assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
        assert_eq!(fs::read(existing).unwrap(), b"original");
        remove_test_directory(&directory);
    }

    #[test]
    fn sanitizes_file_errors() {
        let directory = test_directory();
        let path = directory.join("contacts.json");
        fs::create_dir(&directory).unwrap();
        let error = read_file(&path).unwrap_err();

        assert!(!error.to_string().contains(directory.to_string_lossy().as_ref()));
        assert!(error.to_string().contains("contacts.json"));
        remove_test_directory(&directory);
    }

    #[test]
    fn reads_a_regular_file_after_validating_its_path() {
        let directory = test_directory();
        let path = directory.join("contacts.json");
        fs::create_dir(&directory).unwrap();
        fs::write(&path, b"private").unwrap();

        assert_eq!(read_file(&path).unwrap(), b"private");
        remove_test_directory(&directory);
    }

    #[cfg(unix)]
    #[test]
    fn rejects_a_symlinked_path_component() {
        let directory = test_directory();
        let real_directory = directory.join("real");
        let linked_directory = directory.join("linked");
        fs::create_dir_all(&real_directory).unwrap();
        std::os::unix::fs::symlink(&real_directory, &linked_directory).unwrap();

        let error = write_file_atomically(&linked_directory.join("contacts.json"), b"updated")
            .unwrap_err();

        assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput);
        remove_test_directory(&directory);
    }

    #[cfg(unix)]
    #[test]
    fn rejects_a_symlinked_directory_leaf() {
        let directory = test_directory();
        let target = directory.join("target");
        let link = directory.join("data");
        fs::create_dir_all(&target).unwrap();
        std::os::unix::fs::symlink(&target, &link).unwrap();

        let error = ensure_private_directory(&link).unwrap_err();

        assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput);
        remove_test_directory(&directory);
    }

    #[cfg(windows)]
    #[test]
    fn regular_directories_are_not_reparse_points() {
        use super::is_windows_reparse_point;

        let directory = test_directory();
        fs::create_dir(&directory).unwrap();

        assert!(!is_windows_reparse_point(&directory).unwrap());
        remove_test_directory(&directory);
    }

    #[cfg(windows)]
    #[test]
    fn rejects_a_reparse_point_path_component_without_touching_its_target() {
        use super::is_windows_reparse_point;
        use std::process::Command;

        let directory = test_directory();
        let outside = directory.join("outside");
        let reparse_point = directory.join("reparse-point");
        let target = outside.join("contacts.json");
        fs::create_dir_all(&outside).unwrap();
        fs::write(&target, b"original").unwrap();
        let status = Command::new("cmd.exe")
            .args(["/C", "mklink", "/J"])
            .arg(&reparse_point)
            .arg(&outside)
            .status()
            .unwrap();
        assert!(status.success());
        assert!(!fs::symlink_metadata(&reparse_point).unwrap().file_type().is_symlink());
        assert!(is_windows_reparse_point(&reparse_point).unwrap());

        let path = reparse_point.join("contacts.json");
        assert_eq!(read_file(&path).unwrap_err().kind(), io::ErrorKind::InvalidInput);
        assert_eq!(
            write_file_atomically(&path, b"updated").unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
        assert_eq!(fs::read(&target).unwrap(), b"original");
        fs::remove_dir(&reparse_point).unwrap();
        remove_test_directory(&directory);
    }

    #[cfg(unix)]
    #[test]
    fn writes_private_files_and_directories_on_posix() {
        let directory = test_directory();
        let private_directory = directory.join("data");
        fs::create_dir(&directory).unwrap();

        ensure_private_directory(&private_directory).unwrap();
        write_file_atomically(&private_directory.join("contacts.json"), b"updated").unwrap();

        assert_eq!(fs::metadata(&private_directory).unwrap().permissions().mode() & 0o777, 0o700);
        assert_eq!(fs::metadata(private_directory.join("contacts.json")).unwrap().permissions().mode() & 0o777, 0o600);
        remove_test_directory(&directory);
    }

    #[cfg(unix)]
    #[test]
    fn rejects_a_symlink_leaf_for_reads() {
        let directory = test_directory();
        let target = directory.join("target.json");
        let link = directory.join("contacts.json");
        fs::create_dir(&directory).unwrap();
        fs::write(&target, b"private").unwrap();
        std::os::unix::fs::symlink(&target, &link).unwrap();

        let error = read_file(&link).unwrap_err();

        assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput);
        remove_test_directory(&directory);
    }
}
