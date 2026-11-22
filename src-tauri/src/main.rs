#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[allow(dead_code)]
mod data_paths;
#[allow(dead_code)]
mod fs_json;
#[allow(dead_code)]
mod contacts_settings;

use std::path::{Path, PathBuf};

use data_paths::{managed_paths, resolve_portable_data_root, ManagedPaths};
use tauri::Manager;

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

fn main() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![get_bootstrap_data, get_settings_defaults])
        .run(tauri::generate_context!())
        .expect("error while running HospiAgenda")
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::resolve_app_data_root;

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
}
