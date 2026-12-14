use std::fs;
use std::path::Path;

use tauri::Manager;

use crate::error::{AppError, AppResult};

#[derive(Debug, Clone)]
pub struct AppPaths {
    pub data_dir: String,
    pub logs_dir: String,
    pub backups_dir: String,
    pub receipts_dir: String,
}

impl AppPaths {
    pub fn resolve(app: &tauri::AppHandle) -> AppResult<Self> {
        let data_dir = app
            .path()
            .app_data_dir()
            .map_err(|error| AppError::Internal(error.to_string()))?;
        let logs_dir = data_dir.join("logs");
        let backups_dir = data_dir.join("backups");
        let receipts_dir = data_dir.join("receipts");

        fs::create_dir_all(&logs_dir).map_err(|error| AppError::Internal(error.to_string()))?;
        fs::create_dir_all(&backups_dir).map_err(|error| AppError::Internal(error.to_string()))?;
        fs::create_dir_all(&receipts_dir).map_err(|error| AppError::Internal(error.to_string()))?;

        Ok(Self {
            data_dir: path_to_string(&data_dir)?,
            logs_dir: path_to_string(&logs_dir)?,
            backups_dir: path_to_string(&backups_dir)?,
            receipts_dir: path_to_string(&receipts_dir)?,
        })
    }
}

fn path_to_string(path: &Path) -> AppResult<String> {
    path.to_str()
        .map(|value| value.to_string())
        .ok_or_else(|| AppError::Internal("application path is not valid UTF-8".into()))
}
