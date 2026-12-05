mod commands;

use hikari_core::SessionManager;
use hikari_pty::ShellProfile;
use tauri::{Manager, RunEvent};

pub struct AppState {
    pub sessions: SessionManager,
    pub shells: Vec<ShellProfile>,
}

pub fn run() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_opener::init())
        .manage(AppState {
            sessions: SessionManager::new(),
            shells: hikari_pty::detect_shells(),
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_shells,
            commands::list_sessions,
            commands::open_local_session,
            commands::write_session,
            commands::resize_session,
            commands::close_session,
            commands::session_tail,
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
