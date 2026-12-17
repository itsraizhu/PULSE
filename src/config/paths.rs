use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppPaths {
    pub config_file: PathBuf,
    pub database_file: PathBuf,
    pub log_file: PathBuf,
}

fn non_empty_env_path(key: &str) -> Option<PathBuf> {
    let value = std::env::var_os(key)?;
    if value.is_empty() {
        None
    } else {
        Some(PathBuf::from(value))
    }
}

pub fn resolve_default_paths() -> AppPaths {
    #[cfg(windows)]
    {
        let config_dir = non_empty_env_path("APPDATA")
            .map(|dir| dir.join("pulse"))
            .unwrap_or_else(|| PathBuf::from(".pulse"));
        let data_dir = non_empty_env_path("LOCALAPPDATA")
            .map(|dir| dir.join("pulse"))
            .unwrap_or_else(|| PathBuf::from(".pulse"));
        let log_dir = data_dir.join("logs");

        AppPaths {
            config_file: config_dir.join("pulse.toml"),
            database_file: data_dir.join("pulse.db"),
            log_file: log_dir.join("pulse.log"),
        }
    }

    #[cfg(target_os = "macos")]
    {
        if let Some(home) = non_empty_env_path("HOME") {
            let app_support = home
                .join("Library")
                .join("Application Support")
                .join("pulse");
            let log_dir = home.join("Library").join("Logs").join("pulse");
            AppPaths {
                config_file: app_support.join("pulse.toml"),
                database_file: app_support.join("pulse.db"),
                log_file: log_dir.join("pulse.log"),
            }
        } else {
            AppPaths {
                config_file: PathBuf::from(".pulse").join("pulse.toml"),
                database_file: PathBuf::from(".pulse").join("pulse.db"),
                log_file: PathBuf::from(".pulse").join("logs").join("pulse.log"),
            }
        }
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let home = non_empty_env_path("HOME");
        let config_dir = non_empty_env_path("XDG_CONFIG_HOME")
            .map(|dir| dir.join("pulse"))
            .or_else(|| home.as_ref().map(|h| h.join(".config").join("pulse")))
            .unwrap_or_else(|| PathBuf::from(".pulse"));
        let data_dir = non_empty_env_path("XDG_DATA_HOME")
            .map(|dir| dir.join("pulse"))
            .or_else(|| {
                home.as_ref()
                    .map(|h| h.join(".local").join("share").join("pulse"))
            })
            .unwrap_or_else(|| PathBuf::from(".pulse"));
        let log_dir = non_empty_env_path("XDG_STATE_HOME")
            .map(|dir| dir.join("pulse"))
            .or_else(|| {
                home.as_ref()
                    .map(|h| h.join(".local").join("state").join("pulse"))
            })
            .unwrap_or_else(|| PathBuf::from(".pulse").join("logs"));

        AppPaths {
            config_file: config_dir.join("pulse.toml"),
            database_file: data_dir.join("pulse.db"),
            log_file: log_dir.join("pulse.log"),
        }
    }

    #[cfg(not(any(windows, unix)))]
    {
        AppPaths {
            config_file: PathBuf::from(".pulse").join("pulse.toml"),
            database_file: PathBuf::from(".pulse").join("pulse.db"),
            log_file: PathBuf::from(".pulse").join("logs").join("pulse.log"),
        }
    }
}
