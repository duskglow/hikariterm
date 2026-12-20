mod ai;
mod commands;
mod guide;
mod mcp;
mod settings;
mod sftp;
mod ssh;
mod updates;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use hikari_config::{Config, ConfigStore, LoadReport, SessionTree};
use hikari_core::{SessionId, SessionManager};
use hikari_pty::ShellProfile;
use parking_lot::Mutex;
use tauri::{Manager, RunEvent};

pub struct AppState {
    pub sessions: SessionManager,
    /// Shells found on this machine at startup.
    pub detected_shells: Vec<ShellProfile>,
    /// `None` only if the OS has no config directory; settings then live in
    /// memory for this run.
    pub store: Option<ConfigStore>,
    pub config: Mutex<Config>,
    pub tree: Mutex<SessionTree>,
    pub load_report: LoadReport,
    /// Where SSH keys and known_hosts live (the settings folder).
    pub data_dir: PathBuf,
    pub prompts: ssh::PromptBroker,
    /// Live SSH connections by session, for opening SFTP next to the shell.
    pub ssh_connections: Mutex<HashMap<SessionId, Arc<hikari_ssh::SshConnection>>>,
    /// Open SFTP sessions, created on first use.
    pub sftp: Mutex<HashMap<SessionId, Arc<hikari_ssh::sftp::Sftp>>>,
    pub transfers: sftp::Transfers,
    pub ai: ai::AiRequests,
    pub mcp: mcp::McpState,
}

impl AppState {
    fn load() -> Self {
        let mut report = LoadReport::default();
        let store = match ConfigStore::platform() {
            Ok(s) => Some(s),
            Err(e) => {
                report
                    .warnings
                    .push(format!("Settings will not be saved: {e}"));
                None
            }
        };
        let (config, tree) = match &store {
            Some(s) => (s.load_config(&mut report), s.load_sessions(&mut report)),
            None => Default::default(),
        };
        let data_dir = store
            .as_ref()
            .map(|s| s.dir().to_path_buf())
            .unwrap_or_else(fallback_data_dir);
        Self {
            sessions: SessionManager::new(),
            detected_shells: hikari_pty::detect_shells(),
            store,
            config: Mutex::new(config),
            tree: Mutex::new(tree),
            load_report: report,
            data_dir,
            prompts: ssh::PromptBroker::default(),
            ssh_connections: Mutex::default(),
            sftp: Mutex::default(),
            transfers: sftp::Transfers::default(),
            ai: ai::AiRequests::default(),
            mcp: mcp::McpState::default(),
        }
    }
}

/// Creates a private, unpredictable fallback directory when no OS config
/// directory exists, avoiding a shared predictable `/tmp/hikariterm` path.
fn fallback_data_dir() -> PathBuf {
    let mut bytes = [0u8; 16];
    let _ = getrandom::fill(&mut bytes);
    let suffix: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    let dir = std::env::temp_dir().join(format!("hikariterm-{suffix}"));
    let _ = std::fs::create_dir_all(&dir);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
    }
    dir
}

/// The updater runs only when it was compiled in (the `self-update`
/// feature) and the build was given a key and an address for it.
fn updater_configured(app: &tauri::AppHandle) -> bool {
    cfg!(feature = "self-update") && app.config().plugins.0.contains_key("updater")
}

/// Who packaged this build, for builds whose updates come from a
/// distribution's package manager (`HIKARITERM_PACKAGED_BY` at build time).
fn packaged_by() -> Option<&'static str> {
    option_env!("HIKARITERM_PACKAGED_BY")
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct AppInfo {
    version: String,
    /// Whether this build can check for updates.
    updater: bool,
    /// Built without the updater, for a package manager to update.
    managed_externally: bool,
    packaged_by: Option<&'static str>,
    os: &'static str,
    arch: &'static str,
}

#[tauri::command]
fn app_info(app: tauri::AppHandle) -> AppInfo {
    AppInfo {
        version: app.package_info().version.to_string(),
        updater: updater_configured(&app),
        managed_externally: !cfg!(feature = "self-update"),
        packaged_by: packaged_by(),
        os: std::env::consts::OS,
        arch: std::env::consts::ARCH,
    }
}

pub fn run() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_process::init())
        .manage(AppState::load())
        .setup(|app| {
            // Release builds get an updater section merged into their config
            // (see scripts/ci-config.mjs); other builds have no updater.
            #[cfg(feature = "self-update")]
            if updater_configured(app.handle()) {
                app.handle()
                    .plugin(tauri_plugin_updater::Builder::new().build())?;
            }
            mcp::apply(app.handle());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            app_info,
            updates::latest_release_notes,
            commands::list_sessions,
            commands::open_local_session,
            commands::write_session,
            commands::resize_session,
            commands::close_session,
            commands::session_tail,
            settings::get_settings,
            settings::save_config,
            settings::save_session_tree,
            settings::list_monospace_fonts,
            ssh::open_ssh_session,
            ssh::answer_prompt,
            ssh::generate_key,
            ssh::import_key,
            ssh::delete_key,
            ssh::key_passphrase_saved,
            ssh::forget_key_passphrase,
            ssh::install_public_key,
            ssh::list_known_hosts,
            ssh::remove_known_host,
            ssh::password_saved,
            ssh::save_password,
            ssh::forget_password,
            ssh::ssh_paths,
            sftp::sftp_home,
            sftp::sftp_list,
            sftp::sftp_existing,
            sftp::local_existing,
            sftp::sftp_mkdir,
            sftp::sftp_rename,
            sftp::sftp_delete,
            sftp::downloads_dir,
            sftp::start_upload,
            sftp::start_download,
            sftp::cancel_transfer,
            ai::ai_ask,
            ai::ai_cancel,
            ai::ai_list_models,
            ai::ai_key_saved,
            ai::ai_save_key,
            ai::ai_forget_key,
            ai::ai_redact_preview,
            mcp::mcp_status,
            mcp::mcp_apply,
            mcp::mcp_http_token,
            mcp::mcp_regenerate_token,
            mcp::mcp_revoke,
            mcp::mcp_audit,
        ])
        .build(tauri::generate_context!())
        .expect("failed to build HikariTerm");

    app.run(|handle, event| {
        if let RunEvent::Exit = event {
            // Make sure no shell processes outlive the window.
            let state = handle.state::<AppState>();
            mcp::shutdown(&state);
            state.sessions.close_all();
        }
    });
}
