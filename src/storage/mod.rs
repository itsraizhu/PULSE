use std::path::{Path, PathBuf};

use crate::config::ResolvedConfig;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StorageDiagnostic {
    pub database_path: PathBuf,
    pub parent_dir_exists: bool,
    pub parent_dir_writable: bool,
    pub retention_days: u32,
    pub max_db_size_mb: u64,
}

pub fn inspect_storage_target(resolved: &ResolvedConfig) -> StorageDiagnostic {
    let parent = resolved
        .database_path
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));

    let parent_dir_exists = parent.is_dir();
    let parent_dir_writable = if parent_dir_exists {
        std::fs::metadata(parent)
            .map(|meta| !meta.permissions().readonly())
            .unwrap_or(false)
    } else {
        false
    };

    StorageDiagnostic {
        database_path: resolved.database_path.clone(),
        parent_dir_exists,
        parent_dir_writable,
        retention_days: resolved.config.storage.retention_days,
        max_db_size_mb: resolved.config.storage.max_db_size_mb,
    }
}
