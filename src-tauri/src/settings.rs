use std::collections::BTreeSet;
use std::sync::OnceLock;

use hikari_config::{Config, SessionTree};
use hikari_pty::ShellProfile;
use serde::Serialize;
use tauri::State;

use crate::AppState;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsSnapshot {
    pub config: Config,
    pub tree: SessionTree,
    pub detected_shells: Vec<ShellProfile>,
    /// Problems found while loading, shown once to the user.
    pub warnings: Vec<String>,
    pub config_dir: Option<String>,
}

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> SettingsSnapshot {
    SettingsSnapshot {
        config: state.config.lock().clone(),
        tree: state.tree.lock().clone(),
        detected_shells: state.detected_shells.clone(),
        warnings: state.load_report.warnings.clone(),
        config_dir: state.store.as_ref().map(|s| s.dir().display().to_string()),
    }
}

#[tauri::command]
pub fn save_config(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    config: Config,
) -> Result<(), String> {
    let old = {
        let mut guard = state.config.lock();
        if let Some(store) = &state.store {
            store.save_config(&config).map_err(|e| e.to_string())?;
        }
        std::mem::replace(&mut *guard, config.clone()).mcp
    };
    crate::mcp::settings_changed(&app, &old, &config.mcp);
    Ok(())
}

#[tauri::command]
pub fn save_session_tree(state: State<'_, AppState>, tree: SessionTree) -> Result<(), String> {
    let mut guard = state.tree.lock();
    if let Some(store) = &state.store {
        store.save_sessions(&tree).map_err(|e| e.to_string())?;
    }
    *guard = tree;
    Ok(())
}

/// Installed monospace font families, sorted. Scanning takes a moment, so it
/// runs off the main thread once and is cached.
#[tauri::command]
pub async fn list_monospace_fonts() -> Vec<String> {
    static FONTS: OnceLock<Vec<String>> = OnceLock::new();
    if let Some(f) = FONTS.get() {
        return f.clone();
    }
    let fonts = tauri::async_runtime::spawn_blocking(|| {
        let mut db = fontdb::Database::new();
        db.load_system_fonts();
        db.faces()
            .filter(|f| f.monospaced)
            .filter_map(|f| f.families.first().map(|(name, _)| name.clone()))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>()
    })
    .await
    .unwrap_or_default();
    FONTS.get_or_init(|| fonts).clone()
}

/// Finds a shell profile by id among detected and user-defined profiles.
pub fn find_profile(state: &AppState, id: &str) -> Option<ShellProfile> {
    if let Some(p) = state.config.lock().profiles.iter().find(|p| p.id == id) {
        return Some(ShellProfile {
            id: p.id.clone(),
            name: p.name.clone(),
            command: p.command.clone(),
            args: p.args.clone(),
            cwd: p.cwd.clone(),
            env: p
                .env
                .iter()
                .map(|e| (e.name.clone(), e.value.clone()))
                .collect(),
            icon: None,
        });
    }
    state.detected_shells.iter().find(|p| p.id == id).cloned()
}
