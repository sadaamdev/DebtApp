use serde::Serialize;
use tauri::State;

use crate::error::AppResult;
use crate::settings::AppPaths;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub version: String,
    pub data_dir: String,
    pub logs_dir: String,
    pub backups_dir: String,
}

#[tauri::command]
pub fn get_app_info(app: tauri::AppHandle, paths: State<'_, AppPaths>) -> AppResult<AppInfo> {
    Ok(AppInfo {
        version: app.package_info().version.to_string(),
        data_dir: paths.data_dir.clone(),
        logs_dir: paths.logs_dir.clone(),
        backups_dir: paths.backups_dir.clone(),
    })
}
