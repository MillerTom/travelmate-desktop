#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod engine;
mod meraki;
use engine::{Engine, Outcome};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{Manager, State, WindowEvent};

/// The lock keeps the timer and the button from logging in at the same time.
type Shared = Arc<Mutex<Engine>>;

/// The tray's status line and tooltip.
struct Status(MenuItem<tauri::Wry>);

fn check_and_show(app: &tauri::AppHandle) -> Outcome {
    let o = app.state::<Shared>().lock().unwrap().check();
    let _ = app.state::<Status>().0.set_text(describe(o));
    if let Some(tray) = app.tray_by_id("main") {
        let _ = tray.set_tooltip(Some(describe(o)));
    }
    o
}

fn describe(o: Outcome) -> &'static str {
    match o {
        Outcome::Online => "Online. No welcome page.",
        Outcome::LoggedIn => "Logged in through the welcome page.",
        Outcome::NoPlugin => "Welcome page found, but no plugin handles it. Sign in by hand.",
        Outcome::Failed => "The plugin could not log in. See the log.",
        Outcome::CheckFailed => "No answer from the network.",
    }
}

#[tauri::command]
async fn connect_now(app: tauri::AppHandle) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || describe(check_and_show(&app)).to_string())
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn recent_log(engine: State<'_, Shared>) -> Result<Vec<String>, String> {
    let e = engine.inner().clone();
    tauri::async_runtime::spawn_blocking(move || e.lock().unwrap().tail(20))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn save_login(name: String, user: String, password: String) -> Result<(), String> {
    if !["travelmate-telekom", "travelmate-vodafone"].contains(&name.as_str()) {
        return Err("unknown login".into());
    }
    engine::save_login(&name, &user, &password)
}

fn show(app: &tauri::AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.set_focus();
    }
}

fn main() {
    // `--check`: one check without a window, for scripts and tests
    if std::env::args().any(|a| a == "--check") {
        let exe = std::env::current_exe().expect("own path");
        let resources = std::env::var_os("TRM_RESOURCES")
            .map(Into::into)
            .unwrap_or_else(|| {
                let dir = exe.parent().expect("parent");
                if cfg!(windows) {
                    dir.join("resources")
                } else if cfg!(target_os = "macos") {
                    dir.join("../Resources/resources")
                } else {
                    dir.join("../lib/Travelmate Desktop/resources")
                }
            });
        let state = std::env::var_os("TRM_STATE_DIR")
            .map(Into::into)
            .unwrap_or_else(|| {
                let home = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
                std::path::PathBuf::from(std::env::var_os(home).unwrap_or_default())
                    .join(".travelmate-desktop")
            });
        let o = Engine { resources, state }.check();
        println!("{o:?}");
        std::process::exit(match o {
            Outcome::Online | Outcome::LoggedIn => 0,
            Outcome::NoPlugin => 1,
            Outcome::Failed => 2,
            Outcome::CheckFailed => 3,
        });
    }
    let background = std::env::args().any(|a| a == "--background");
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| show(app)))
        .invoke_handler(tauri::generate_handler![
            connect_now,
            recent_log,
            save_login
        ])
        .setup(move |app| {
            let engine: Shared = Arc::new(Mutex::new(Engine {
                resources: app.path().resource_dir()?.join("resources"),
                state: app.path().app_data_dir()?,
            }));
            app.manage(engine);
            // a tray app: no Dock icon on macOS
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);
            let status = MenuItem::new(app, "Checking…", false, None::<&str>)?;
            app.manage(Status(status.clone()));
            let connect = MenuItem::with_id(app, "connect", "Connect now", true, None::<&str>)?;
            let open = MenuItem::with_id(app, "open", "Open Travelmate", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            TrayIconBuilder::with_id("main")
                .icon(app.default_window_icon().expect("icon").clone())
                .menu(&Menu::with_items(app, &[&status, &connect, &open, &quit])?)
                .on_menu_event(|app, ev| match ev.id().as_ref() {
                    "connect" => {
                        let app = app.clone();
                        std::thread::spawn(move || check_and_show(&app));
                    }
                    "open" => show(app),
                    "quit" => app.exit(0),
                    _ => {}
                })
                .build(app)?;
            let timer = app.handle().clone();
            std::thread::spawn(move || loop {
                check_and_show(&timer);
                std::thread::sleep(Duration::from_secs(120));
            });
            if !background {
                show(app.handle());
            }
            Ok(())
        })
        .on_window_event(|w, ev| {
            if let WindowEvent::CloseRequested { api, .. } = ev {
                api.prevent_close();
                let _ = w.hide();
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running Travelmate Desktop");
}
