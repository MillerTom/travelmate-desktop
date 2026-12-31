#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod engine;
use engine::{Engine, Outcome};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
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

/// What the window shows besides the log.
#[derive(serde::Serialize)]
struct View {
    networks: Vec<String>,
    unhandled: Option<String>,
}

#[tauri::command]
fn view(unhandled: State<'_, Unhandled>) -> View {
    View {
        networks: engine::addresses(),
        unhandled: unhandled.0.lock().unwrap().clone(),
    }
}

#[tauri::command]
async fn allow_click_through(app: tauri::AppHandle, host: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        app.state::<Shared>()
            .lock()
            .unwrap()
            .allow_click_through(&host)?;
        Ok(describe(check_and_show(&app)).to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn save_login(name: String, user: String, password: String) -> Result<(), String> {
    if !["travelmate-telekom", "travelmate-vodafone"].contains(&name.as_str()) {
        return Err("unknown login".into());
    }
    engine::save_login(&name, &user, &password)
}

struct Unhandled(Arc<Mutex<Option<String>>>);

/// Where the app keeps its log and the user's rules and plugins, the same for the tray and `--check`.
fn state_dir() -> std::path::PathBuf {
    const ID: &str = "io.github.millertom.travelmate-desktop";
    let var = |v| std::path::PathBuf::from(std::env::var_os(v).unwrap_or_default());
    if let Some(dir) = std::env::var_os("TRM_STATE_DIR") {
        dir.into()
    } else if cfg!(windows) {
        var("APPDATA").join(ID)
    } else if cfg!(target_os = "macos") {
        var("HOME").join("Library/Application Support").join(ID)
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| var("HOME").join(".local/share"))
            .join(ID)
    }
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
        let o = Engine {
            resources,
            state: state_dir(),
            unhandled: Default::default(),
        }
        .check();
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
            save_login,
            view,
            allow_click_through
        ])
        .setup(move |app| {
            let unhandled = Arc::new(Mutex::new(None));
            app.manage(Unhandled(unhandled.clone()));
            let engine: Shared = Arc::new(Mutex::new(Engine {
                resources: app.path().resource_dir()?.join("resources"),
                state: state_dir(),
                unhandled,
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
            // check at once when the network changes, and every 2 minutes anyway
            std::thread::spawn(move || {
                let mut seen = Vec::new();
                let mut last: Option<Instant> = None;
                loop {
                    let now = engine::addresses();
                    if now != seen || last.is_none_or(|t| t.elapsed() > Duration::from_secs(120)) {
                        seen = now;
                        check_and_show(&timer);
                        last = Some(Instant::now());
                    }
                    std::thread::sleep(Duration::from_secs(5));
                }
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
