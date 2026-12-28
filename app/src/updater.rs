//! Small updates (0.2.3 → 0.2.4) install themselves while the settings are closed.
//! Large ones (0.2 → 0.3) wait for the person, in the settings and in the menu.
use crate::{build_menu, config_file, runtime};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_updater::{Update, UpdaterExt};

static WAITING: Mutex<Option<String>> = Mutex::new(None);

/// The version that waits for the person.
pub fn waiting() -> Option<String> {
    WAITING.lock().unwrap().clone()
}

async fn check(app: &AppHandle) -> tauri_plugin_updater::Result<Option<Update>> {
    #[allow(unused_mut)]
    let mut b = app.updater_builder();
    #[cfg(debug_assertions)]
    if let Some(u) = std::env::var("FLITFY_UPDATE_URL").ok().and_then(|u| u.parse().ok()) {
        b = b.endpoints(vec![u])?;
    }
    b.build()?.check().await
}

fn large(from: &str, to: &str) -> bool {
    let main = |v: &str| v.split('.').take(2).map(|p| p.parse::<u32>().unwrap_or(0)).collect::<Vec<_>>();
    main(from) != main(to)
}

/// Whether the settings should open after the restart.
fn leave_note(app: &AppHandle, open: bool) {
    let _ = std::fs::write(config_file(app).with_file_name("updated"), if open { "open" } else { "hidden" });
}

pub fn take_note(app: &AppHandle) -> Option<bool> {
    let f = config_file(app).with_file_name("updated");
    let open = std::fs::read_to_string(&f).ok()? == "open";
    let _ = std::fs::remove_file(f);
    Some(open)
}

fn announce(app: &AppHandle, version: String) {
    *WAITING.lock().unwrap() = Some(version.clone());
    let _ = app.emit("update", version);
    let _ = build_menu(app, &runtime::config());
}

async fn quietly(app: &AppHandle, u: Update) -> tauri_plugin_updater::Result<()> {
    let bytes = u.download(|_, _| {}, || {}).await?;
    let pause = || std::thread::sleep(Duration::from_secs(2));
    while app.get_webview_window("settings").is_some() || !runtime::idle() {
        pause();
    }
    if !runtime::config().auto_update {
        return Ok(());
    }
    leave_note(app, false);
    if let Err(e) = u.install(bytes) {
        take_note(app);
        return Err(e);
    }
    app.restart()
}

pub fn start(app: AppHandle) {
    std::thread::spawn(move || {
        let first = if cfg!(debug_assertions) { 2 } else { 20 };
        std::thread::sleep(Duration::from_secs(first));
        loop {
            if runtime::config().auto_update {
                tauri::async_runtime::block_on(async {
                    let Ok(Some(u)) = check(&app).await else { return };
                    let version = u.version.clone();
                    // One that did not install by itself is offered too.
                    if large(&u.current_version, &version) || quietly(&app, u).await.is_err() {
                        announce(&app, version);
                    }
                });
            }
            std::thread::sleep(Duration::from_secs(6 * 3600));
        }
    });
}

#[tauri::command]
pub async fn install_update(app: AppHandle) -> Result<(), String> {
    let u = check(&app).await.map_err(|e| e.to_string())?;
    let Some(u) = u else { return Err("no update".into()) };
    let bytes = u.download(|_, _| {}, || {}).await.map_err(|e| e.to_string())?;
    leave_note(&app, true);
    if let Err(e) = u.install(bytes) {
        take_note(&app);
        return Err(e.to_string());
    }
    app.restart()
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_the_last_number_is_small() {
        assert!(!super::large("0.2.3", "0.2.14"));
        assert!(super::large("0.2.3", "0.3.0"));
        assert!(super::large("0.2.3", "1.2.3"));
    }
}
