#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod platform;
mod runtime;
mod updater;

use flitfy_core::config::Config;
use runtime::{feed, Status};
use serde::Serialize;
use std::path::PathBuf;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Emitter, Manager, RunEvent, WebviewUrl, WebviewWindowBuilder, WindowEvent, Wry};
use tauri_plugin_autostart::{MacosLauncher, ManagerExt};

fn config_file(app: &AppHandle) -> PathBuf {
    app.path().app_config_dir().expect("a home folder").join("settings.json")
}

/// None on the first run.
fn load(app: &AppHandle) -> Option<Config> {
    let text = std::fs::read_to_string(config_file(app)).ok()?;
    Some(serde_json::from_str::<Config>(&text).unwrap_or_default().sanitized())
}

fn save(app: &AppHandle, c: &Config) -> std::io::Result<()> {
    let file = config_file(app);
    std::fs::create_dir_all(file.parent().unwrap())?;
    // Written beside and then swapped, so a crash cannot leave half a file.
    let part = file.with_extension("part");
    std::fs::write(&part, serde_json::to_string_pretty(c)?)?;
    std::fs::rename(part, file)
}

fn sync_autostart(app: &AppHandle, on: bool) {
    // From the disk image the app would be registered at a path that soon disappears.
    #[cfg(target_os = "macos")]
    if on && !std::env::current_exe().is_ok_and(|p| p.to_string_lossy().contains("/Applications/")) {
        return;
    }
    if cfg!(debug_assertions) {
        return;
    }
    let a = app.autolaunch();
    if a.is_enabled().unwrap_or(!on) != on {
        let _ = if on { a.enable() } else { a.disable() };
    }
}

fn apply(app: &AppHandle, c: Config) -> Result<Config, String> {
    let c = c.sanitized();
    feed(|e| e.set_config(c.clone()));
    sync_autostart(app, c.autostart);
    build_menu(app, &c).map_err(|e| e.to_string())?;
    let _ = app.emit("config", &c);
    save(app, &c).map_err(|e| e.to_string())?;
    Ok(c)
}

#[derive(Serialize)]
struct Boot {
    config: Config,
    status: Status,
    os: &'static str,
    version: String,
    update: Option<String>,
}

#[tauri::command]
fn boot(app: AppHandle) -> Boot {
    Boot {
        config: runtime::config(),
        status: runtime::status(),
        os: std::env::consts::OS,
        version: app.package_info().version.to_string(),
        update: updater::waiting(),
    }
}

#[tauri::command]
fn status() -> Status {
    runtime::status()
}

#[tauri::command]
fn set_config(app: AppHandle, config: Config) -> Result<Config, String> {
    apply(&app, config)
}

#[tauri::command]
fn reset_config(app: AppHandle) -> Result<Config, String> {
    let lang = runtime::config().lang;
    apply(&app, Config { lang, ..Config::default() })
}

#[tauri::command]
fn record(on: bool) {
    feed(|e| e.record(on));
}

#[tauri::command]
fn ask_permission() {
    platform::ask_permission();
}

fn open_settings(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("settings") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
        return;
    }
    let made = WebviewWindowBuilder::new(app, "settings", WebviewUrl::App("index.html".into()))
        .title("Flitfy")
        .inner_size(980.0, 660.0)
        .min_inner_size(760.0, 560.0)
        .center()
        .build();
    if let Ok(w) = made {
        let _ = w.set_focus();
        feed(|e| e.live = true);
        runtime::probe();
    }
}

fn build_menu(app: &AppHandle, c: &Config) -> tauri::Result<()> {
    let uz = c.lang == "uz";
    let t = |a: &'static str, b: &'static str| if uz { a } else { b };
    let menu: Menu<Wry> = Menu::with_items(
        app,
        &[
            &CheckMenuItem::with_id(app, "enabled", t("Flitfy yoqilgan", "Flitfy is on"), true, c.enabled, None::<&str>)?,
            &CheckMenuItem::with_id(app, "overlay", t("Yordamchi oynani ko'rsatish", "Show the hint window"), true, c.overlay.show, None::<&str>)?,
            &PredefinedMenuItem::separator(app)?,
            &MenuItem::with_id(app, "settings", t("Sozlamalar…", "Settings…"), true, None::<&str>)?,
            &PredefinedMenuItem::separator(app)?,
            &MenuItem::with_id(app, "quit", t("Chiqish", "Quit"), true, None::<&str>)?,
        ],
    )?;
    if let Some(v) = updater::waiting() {
        let label = format!("{} {v}", t("Yangi versiya:", "New version:"));
        menu.prepend(&MenuItem::with_id(app, "settings-update", label, true, None::<&str>)?)?;
    }
    if let Some(tray) = app.tray_by_id("main") {
        return tray.set_menu(Some(menu));
    }
    let icon = if cfg!(target_os = "macos") {
        tauri::include_image!("icons/tray-mac.png")
    } else {
        tauri::include_image!("icons/32x32.png")
    };
    TrayIconBuilder::with_id("main")
        .icon_templated(icon)
        .tooltip("Flitfy")
        .menu(&menu)
        .on_menu_event(|app, e| {
            let mut c = runtime::config();
            match e.id().as_ref() {
                "enabled" => c.enabled = !c.enabled,
                "overlay" => c.overlay.show = !c.overlay.show,
                "settings" | "settings-update" => return open_settings(app),
                "quit" => return app.exit(0),
                _ => return,
            }
            let _ = apply(app, c);
        })
        .build(app)?;
    Ok(())
}

fn main() {
    tauri::Builder::default()
        // Opening the app again while it runs shows the settings.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| open_settings(app)))
        .plugin(tauri_plugin_autostart::init(MacosLauncher::LaunchAgent, Some(vec!["--hidden"])))
        .plugin(tauri_plugin_updater::Builder::new().build())
        .invoke_handler(tauri::generate_handler![boot, status, set_config, reset_config, record, ask_permission, updater::install_update])
        .setup(|app| {
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);
            let app = app.handle();
            let saved = load(app);
            let first = saved.is_none();
            let cfg = saved.unwrap_or_default();
            if first {
                let _ = save(app, &cfg);
            }
            // On Linux this fails for a window that was never shown; there it is only a test build.
            #[cfg(any(target_os = "macos", windows))]
            if let Some(w) = app.get_webview_window("overlay") {
                let _ = w.set_ignore_cursor_events(true);
            }
            build_menu(app, &cfg)?;
            sync_autostart(app, cfg.autostart);
            runtime::start(app.clone(), cfg);
            updater::start(app.clone());
            let open = updater::take_note(app).unwrap_or_else(|| !std::env::args().any(|a| a == "--hidden"));
            if first || open {
                open_settings(app);
            }
            Ok(())
        })
        .on_window_event(|w, e| {
            if w.label() == "settings" && matches!(e, WindowEvent::Destroyed) {
                feed(|e| {
                    e.live = false;
                    e.record(false);
                });
            }
        })
        .build(tauri::generate_context!())
        .expect("Flitfy could not start")
        .run(|app, e| match e {
            // Closing the settings leaves Flitfy running in the menu bar.
            RunEvent::ExitRequested { api, code: None, .. } => api.prevent_exit(),
            #[cfg(target_os = "macos")]
            RunEvent::Reopen { .. } => open_settings(app),
            _ => {
                let _ = app;
            }
        });
}
