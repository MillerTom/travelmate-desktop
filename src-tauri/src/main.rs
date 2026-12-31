#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod config;
mod engine;
mod hotspot;
#[cfg(target_os = "macos")]
mod macwifi;
mod manager;
mod net;
mod system;
mod wifi;

use config::Config;
use engine::{Engine, Outcome};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::menu::{CheckMenuItem, Menu, MenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{Manager, State, WindowEvent};
use tauri_plugin_notification::NotificationExt;

/// The lock keeps the timer and the buttons from logging in at the same time.
type Shared = Arc<Mutex<Engine>>;

fn describe(o: Outcome) -> &'static str {
    match o {
        Outcome::Online => "Online. No welcome page.",
        Outcome::LoggedIn => "Logged in through the welcome page.",
        Outcome::NoPlugin => "Welcome page found, but no plugin handles it. Sign in by hand.",
        Outcome::Failed => "The plugin could not log in. See the log.",
        Outcome::CheckFailed => "No answer from the network.",
    }
}

/// The tray's status line, and what it last said.
struct Status(MenuItem<tauri::Wry>, Mutex<Option<Outcome>>);
struct Unhandled(Arc<Mutex<Option<String>>>);
/// Where the files are, readable while a cycle holds the engine.
struct Dirs {
    resources: PathBuf,
    state: PathBuf,
}

impl Dirs {
    fn engine(&self) -> Engine {
        Engine {
            resources: self.resources.clone(),
            state: self.state.clone(),
            unhandled: Default::default(),
        }
    }
}

fn run_and_show(app: &tauri::AppHandle) -> Outcome {
    let shared = app.state::<Shared>();
    let engine = shared.lock().unwrap();
    let outcome = manager::cycle(&engine);
    let notify = Config::load(&engine.state).is_ok_and(|c| c.notify);
    drop(engine);

    let status = app.state::<Status>();
    let _ = status.0.set_text(describe(outcome));
    if let Some(tray) = app.tray_by_id("main") {
        let _ = tray.set_tooltip(Some(describe(outcome)));
    }
    let before = status.1.lock().unwrap().replace(outcome);
    let news = before != Some(outcome)
        && matches!(
            outcome,
            Outcome::LoggedIn | Outcome::Failed | Outcome::NoPlugin
        );
    if notify && news {
        let _ = app
            .notification()
            .builder()
            .title("Travelmate")
            .body(describe(outcome))
            .show();
    }
    outcome
}

/// What the window shows.
#[derive(serde::Serialize)]
struct View {
    addresses: Vec<String>,
    unhandled: Option<String>,
    log: Vec<String>,
    radios: Vec<String>,
    conflicts: Vec<String>,
    plugins: Vec<String>,
    can_scan: bool,
}

#[tauri::command]
fn view(dirs: State<'_, Dirs>, unhandled: State<'_, Unhandled>) -> View {
    let engine = dirs.engine();
    View {
        addresses: engine::addresses(),
        unhandled: unhandled.0.lock().unwrap().clone(),
        log: engine.tail(50),
        radios: wifi::radios(),
        conflicts: net::conflicts(&net::subnets()),
        plugins: engine.plugins(),
        can_scan: wifi::can_scan(),
    }
}

#[tauri::command]
fn get_config(dirs: State<'_, Dirs>) -> Result<Config, String> {
    Config::load(&dirs.state)
}

#[tauri::command]
fn save_config(dirs: State<'_, Dirs>, config: Config) -> Result<(), String> {
    let config = config.checked()?;
    // a network switched on again by hand gets its full number of attempts back
    for u in config.uplinks.iter().filter(|u| u.enabled) {
        manager::Runtime::forget(&dirs.engine(), &u.ssid);
    }
    config.save(&dirs.state)
}

#[tauri::command]
async fn scan(_app: tauri::AppHandle) -> Result<Vec<wifi::Network>, String> {
    #[cfg(target_os = "macos")]
    if !macwifi::allowed() {
        let _ = _app.run_on_main_thread(macwifi::ask);
        return Err("Allow Travelmate to use your location, then scan again. macOS needs it to name networks.".into());
    }
    tauri::async_runtime::spawn_blocking(|| {
        let radio = wifi::radios().into_iter().next().unwrap_or_default();
        let mut list = wifi::scan(&radio).0;
        list.sort_by_key(|n| std::cmp::Reverse(n.quality));
        list
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
async fn connect_now(app: tauri::AppHandle) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || describe(run_and_show(&app)).to_string())
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn allow_click_through(app: tauri::AppHandle, host: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        app.state::<Dirs>().engine().allow_click_through(&host)?;
        Ok(describe(run_and_show(&app)).to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// A QR code that lets a phone join a saved network, as an SVG image.
#[tauri::command]
fn wifi_qr(ssid: String) -> Result<String, String> {
    let password = engine::load_login(&format!("wifi:{ssid}"))
        .map(|l| l.1)
        .unwrap_or_default();
    let code = qrcode::QrCode::new(wifi::qr_text(&ssid, &password)).map_err(|e| e.to_string())?;
    Ok(code
        .render::<qrcode::render::svg::Color>()
        .min_dimensions(220, 220)
        .build())
}

fn set_hotspot(dirs: &Dirs, on: bool) -> Result<(), String> {
    if !on {
        return hotspot::stop(&dirs.resources);
    }
    let cfg = Config::load(&dirs.state)?;
    let password = engine::load_login(&format!("wifi:{}", cfg.ap_ssid))
        .map(|l| l.1)
        .unwrap_or_default();
    hotspot::start(&dirs.resources, &cfg.ap_radio, &cfg.ap_ssid, &password)
}

#[tauri::command]
async fn switch_hotspot(app: tauri::AppHandle, on: bool) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || set_hotspot(&app.state::<Dirs>(), on))
        .await
        .map_err(|e| e.to_string())?
}

/// Passwords go to the system's keychain, never into `config.json`.
#[tauri::command]
fn save_login(name: String, user: String, password: String) -> Result<(), String> {
    if !(name.starts_with("travelmate-") || name.starts_with("wifi:")) || name.len() > 64 {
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

/// Where the app keeps its settings, log, rules and plugins: the same for the tray and the CLI.
fn state_dir() -> PathBuf {
    const ID: &str = "io.github.millertom.travelmate-desktop";
    let var = |v| PathBuf::from(std::env::var_os(v).unwrap_or_default());
    if let Some(dir) = std::env::var_os("TRM_STATE_DIR") {
        dir.into()
    } else if cfg!(windows) {
        var("APPDATA").join(ID)
    } else if cfg!(target_os = "macos") {
        var("HOME").join("Library/Application Support").join(ID)
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| var("HOME").join(".local/share"))
            .join(ID)
    }
}

/// The command line: no window, for scripts and tests.
fn cli(command: &str) -> ! {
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
    let dirs = Dirs {
        resources,
        state: state_dir(),
    };
    let engine = dirs.engine();
    let config = || {
        Config::load(&engine.state).unwrap_or_else(|why| {
            eprintln!("{why}");
            std::process::exit(4)
        })
    };
    let outcome = match command {
        "--scan" => {
            println!(
                "{}",
                serde_json::to_string_pretty(&{
                    let radios = wifi::chosen(wifi::radios(), &[], false);
                    radios
                        .iter()
                        .flat_map(|r| wifi::scan(r).0)
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default()
            );
            std::process::exit(0)
        }
        "--hotspot-on" | "--hotspot-off" => {
            let result = set_hotspot(&dirs, command == "--hotspot-on");
            if let Err(why) = &result {
                eprintln!("{why}");
            }
            std::process::exit(i32::from(result.is_err()) * 2)
        }
        "--status" => {
            let cfg = config();
            println!("wifi managed: {}", cfg.trm_enabled);
            println!(
                "saved networks: {} ({} enabled)",
                cfg.uplinks.len(),
                cfg.uplinks.iter().filter(|u| u.enabled).count()
            );
            println!("addresses: {}", engine::addresses().join(", "));
            println!("{}", engine.tail(5).join("\n"));
            std::process::exit(0)
        }
        // one full cycle: join a network if managed, then get online
        "--connect" => manager::cycle(&engine),
        _ => engine.check(&config(), None),
    };
    println!("{outcome:?}");
    std::process::exit(match outcome {
        Outcome::Online | Outcome::LoggedIn => 0,
        Outcome::NoPlugin => 1,
        Outcome::Failed => 2,
        Outcome::CheckFailed => 3,
    });
}

fn main() {
    if let Some(command) = std::env::args().find(|a| {
        [
            "--check",
            "--connect",
            "--scan",
            "--status",
            "--hotspot-on",
            "--hotspot-off",
        ]
        .contains(&a.as_str())
    }) {
        cli(&command);
    }
    let background = std::env::args().any(|a| a == "--background");
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| show(app)))
        .plugin(tauri_plugin_notification::init())
        .invoke_handler(tauri::generate_handler![
            connect_now,
            view,
            get_config,
            save_config,
            scan,
            save_login,
            allow_click_through,
            wifi_qr,
            switch_hotspot
        ])
        .setup(move |app| {
            let dirs = Dirs {
                resources: app.path().resource_dir()?.join("resources"),
                state: state_dir(),
            };
            let unhandled = Arc::new(Mutex::new(None));
            let mut engine = dirs.engine();
            engine.unhandled = unhandled.clone();
            app.manage(Unhandled(unhandled));
            let engine: Shared = Arc::new(Mutex::new(engine));
            app.manage(engine);
            // a tray app: no Dock icon on macOS
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);
            let status = MenuItem::new(app, "Checking…", false, None::<&str>)?;
            app.manage(Status(status.clone(), Mutex::new(None)));
            let managed = CheckMenuItem::with_id(
                app,
                "managed",
                "Manage Wi-Fi",
                true,
                Config::load(&dirs.state).is_ok_and(|c| c.trm_enabled),
                None::<&str>,
            )?;
            app.manage(dirs);
            let connect = MenuItem::with_id(app, "connect", "Connect now", true, None::<&str>)?;
            let open = MenuItem::with_id(app, "open", "Open Travelmate", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let item = managed.clone();
            TrayIconBuilder::with_id("main")
                .icon(app.default_window_icon().expect("icon").clone())
                .menu(&Menu::with_items(
                    app,
                    &[&status, &connect, &managed, &open, &quit],
                )?)
                .on_menu_event(move |app, ev| match ev.id().as_ref() {
                    "connect" => {
                        let app = app.clone();
                        std::thread::spawn(move || run_and_show(&app));
                    }
                    "managed" => {
                        let state = app.state::<Dirs>().state.clone();
                        if let Ok(mut cfg) = Config::load(&state) {
                            cfg.trm_enabled = item.is_checked().unwrap_or(false);
                            let _ = cfg.save(&state);
                        }
                    }
                    "open" => show(app),
                    "quit" => app.exit(0),
                    _ => {}
                })
                .build(app)?;
            let timer = app.handle().clone();
            // run at once when the network changes, and every 2 minutes anyway
            std::thread::spawn(move || {
                let mut seen = Vec::new();
                let mut last: Option<Instant> = None;
                loop {
                    let cfg = Config::load(&timer.state::<Dirs>().state).unwrap_or_default();
                    let every = Duration::from_secs(cfg.trm_timeout.max(10).into());
                    let now = engine::addresses();
                    if now != seen || last.is_none_or(|t| t.elapsed() > every) {
                        if now != seen && last.is_some() {
                            std::thread::sleep(Duration::from_secs(cfg.trm_triggerdelay.into()));
                        }
                        seen = now;
                        run_and_show(&timer);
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
