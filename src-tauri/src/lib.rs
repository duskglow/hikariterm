mod commands;
mod settings;
mod ssh;

use std::path::PathBuf;

use hikari_config::{Config, ConfigStore, LoadReport, SessionTree};
use hikari_core::SessionManager;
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
}

impl AppState {
    fn load() -> Self {
        let mut report = LoadReport::default();
        let store = match ConfigStore::platform() {
            Ok(s) => Some(s),
            Err(e) => {
                report.warnings.push(format!("Settings will not be saved: {e}"));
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
            .unwrap_or_else(|| std::env::temp_dir().join("hikariterm"));
        Self {
            sessions: SessionManager::new(),
            detected_shells: hikari_pty::detect_shells(),
            store,
            config: Mutex::new(config),
            tree: Mutex::new(tree),
            load_report: report,
            data_dir,
            prompts: ssh::PromptBroker::default(),
        }
    }
}

pub fn run() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState::load())
        .invoke_handler(tauri::generate_handler![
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
        ])
        .build(tauri::generate_context!())
        .expect("failed to build HikariTerm");

    app.run(|handle, event| {
        if let RunEvent::Exit = event {
            // Make sure no shell processes outlive the window.
            handle.state::<AppState>().sessions.close_all();
        }
    });
}
