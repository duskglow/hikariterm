use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::de::DeserializeOwned;
use serde::Serialize;
use thiserror::Error;

use crate::{Config, SessionTree};

const CONFIG_FILE: &str = "config.toml";
const SESSIONS_FILE: &str = "sessions.toml";
static TMP_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Error)]
pub enum StoreError {
    #[error("no config directory available on this system")]
    NoConfigDir,
    #[error("{path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("could not serialize settings: {0}")]
    Serialize(#[from] toml::ser::Error),
}

/// Problems found while loading. Loading never fails outright: a file that
/// cannot be parsed is renamed to a `.bak` file and defaults are used, so a
/// bad hand edit cannot stop the app from starting.
#[derive(Debug, Default, Clone, Serialize)]
pub struct LoadReport {
    pub warnings: Vec<String>,
}

pub struct ConfigStore {
    dir: PathBuf,
    save_lock: Mutex<()>,
}

impl ConfigStore {
    /// Store in the platform config directory.
    pub fn platform() -> Result<Self, StoreError> {
        let dir = dirs::config_dir()
            .ok_or(StoreError::NoConfigDir)?
            .join("hikariterm");
        Ok(Self::at(dir))
    }

    pub fn at(dir: impl Into<PathBuf>) -> Self {
        Self {
            dir: dir.into(),
            save_lock: Mutex::new(()),
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn load_config(&self, report: &mut LoadReport) -> Config {
        self.load(CONFIG_FILE, report)
    }

    pub fn load_sessions(&self, report: &mut LoadReport) -> SessionTree {
        self.load(SESSIONS_FILE, report)
    }

    pub fn save_config(&self, config: &Config) -> Result<(), StoreError> {
        self.save(CONFIG_FILE, config)
    }

    pub fn save_sessions(&self, tree: &SessionTree) -> Result<(), StoreError> {
        self.save(SESSIONS_FILE, tree)
    }

    fn load<T: DeserializeOwned + Default>(&self, name: &str, report: &mut LoadReport) -> T {
        let path = self.dir.join(name);
        let text = match fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return T::default(),
            Err(e) => {
                report
                    .warnings
                    .push(format!("Could not read {}: {e}", path.display()));
                return T::default();
            }
        };
        match toml::from_str(&text) {
            Ok(v) => v,
            Err(e) => {
                let backup = self.dir.join(format!("{name}.bak-{}", unix_time()));
                let moved = fs::rename(&path, &backup).is_ok();
                report.warnings.push(format!(
                    "{} has an error and was not loaded{}: {}",
                    path.display(),
                    if moved {
                        format!(" (saved as {})", backup.display())
                    } else {
                        String::new()
                    },
                    e.message()
                ));
                T::default()
            }
        }
    }

    /// Writes to a unique temporary file, syncs it, and renames it over the
    /// target under a lock so concurrent saves cannot collide and a crash
    /// mid-write never leaves a truncated config.
    fn save<T: Serialize>(&self, name: &str, value: &T) -> Result<(), StoreError> {
        let _guard = self.save_lock.lock().unwrap_or_else(|e| e.into_inner());
        let io = |path: &Path| {
            let path = path.to_path_buf();
            move |source| StoreError::Io { path, source }
        };
        fs::create_dir_all(&self.dir).map_err(io(&self.dir))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&self.dir, fs::Permissions::from_mode(0o700));
        }
        let text = toml::to_string_pretty(value)?;
        let path = self.dir.join(name);
        let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp = self
            .dir
            .join(format!("{name}.{}-{seq}.tmp", std::process::id()));
        let mut opts = fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let write_result = (|| -> std::io::Result<()> {
            let mut file = opts.open(&tmp)?;
            file.write_all(text.as_bytes())?;
            file.sync_all()?;
            Ok(())
        })();
        if let Err(e) = write_result {
            let _ = fs::remove_file(&tmp);
            return Err(io(&tmp)(e));
        }
        if let Err(e) = fs::rename(&tmp, &path) {
            let _ = fs::remove_file(&tmp);
            return Err(io(&path)(e));
        }
        Ok(())
    }
}

fn unix_time() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Connection, Folder, SavedSession, TerminalSettings};

    #[test]
    fn missing_files_give_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let store = ConfigStore::at(dir.path());
        let mut report = LoadReport::default();
        assert_eq!(store.load_config(&mut report), Config::default());
        assert_eq!(store.load_sessions(&mut report), SessionTree::default());
        assert!(report.warnings.is_empty());
    }

    #[test]
    fn round_trip_keeps_only_overrides() {
        let dir = tempfile::tempdir().unwrap();
        let store = ConfigStore::at(dir.path());

        let mut config = Config::default();
        config.terminal.font_size = Some(15.0);
        config.terminal.color_scheme = Some("Dracula".into());
        store.save_config(&config).unwrap();

        let text = fs::read_to_string(dir.path().join("config.toml")).unwrap();
        assert!(text.contains("font_size = 15.0"));
        assert!(
            !text.contains("cursor_style"),
            "unset fields must not be written:\n{text}"
        );

        let tree = SessionTree {
            folders: vec![Folder {
                id: "f1".into(),
                name: "Servers".into(),
                parent: None,
                terminal: TerminalSettings {
                    scrollback: Some(50_000),
                    ..Default::default()
                },
            }],
            sessions: vec![
                SavedSession {
                    id: "s1".into(),
                    name: "Build shell".into(),
                    folder: Some("f1".into()),
                    connection: Connection::Local {
                        profile: "pwsh".into(),
                        cwd: Some(r"C:\src".into()),
                    },
                    terminal: TerminalSettings::default(),
                    ai_provider: None,
                },
                SavedSession {
                    id: "s2".into(),
                    name: "web".into(),
                    folder: None,
                    connection: Connection::Ssh {
                        host: "web.example".into(),
                        port: 2222,
                        user: "admin".into(),
                        key: Some("k1".into()),
                        agent: true,
                        jump: Some("s3".into()),
                        keepalive: 30,
                        term: None,
                    },
                    terminal: TerminalSettings::default(),
                    ai_provider: None,
                },
            ],
        };
        store.save_sessions(&tree).unwrap();

        // Minimal hand-written SSH entries get sensible defaults.
        let minimal: SessionTree = toml::from_str(
            "[[sessions]]\nid = \"m\"\nname = \"m\"\n[sessions.connection]\ntype = \"ssh\"\nhost = \"h\"\nuser = \"u\"\n",
        )
        .unwrap();
        assert!(matches!(
            minimal.sessions[0].connection,
            Connection::Ssh {
                port: 22,
                agent: true,
                keepalive: 30,
                ..
            }
        ));

        let mut report = LoadReport::default();
        assert_eq!(store.load_config(&mut report), config);
        assert_eq!(store.load_sessions(&mut report), tree);
        assert!(report.warnings.is_empty());
    }

    #[test]
    fn broken_file_is_backed_up_and_defaults_used() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("config.toml"), "[general\ntheme = ").unwrap();
        let store = ConfigStore::at(dir.path());
        let mut report = LoadReport::default();
        assert_eq!(store.load_config(&mut report), Config::default());
        assert_eq!(report.warnings.len(), 1);
        assert!(!dir.path().join("config.toml").exists());
        let backups = fs::read_dir(dir.path())
            .unwrap()
            .filter(|e| {
                e.as_ref()
                    .unwrap()
                    .file_name()
                    .to_string_lossy()
                    .starts_with("config.toml.bak-")
            })
            .count();
        assert_eq!(backups, 1);
    }

    #[test]
    fn unknown_fields_are_ignored() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("config.toml"),
            "[general]\ntheme = \"dark\"\nfuture_option = 1\n",
        )
        .unwrap();
        let store = ConfigStore::at(dir.path());
        let mut report = LoadReport::default();
        assert_eq!(store.load_config(&mut report).general.theme, "dark");
        assert!(report.warnings.is_empty());
    }
}
