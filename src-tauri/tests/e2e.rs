//! End-to-end tests of `travelmate-desktop --check` with the real bundled ucode and plugins and a
//! fake network. This binary is also the fake: copied as `curl`, `route` and so on, it acts as them.
//! Runs the same on Linux, macOS and Windows.
use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs};

const PROBE: &str = "detectportal.firefox.com";

fn main() {
    let me = env::current_exe().unwrap();
    let name = me.file_stem().unwrap().to_string_lossy().into_owned();
    let args: Vec<String> = env::args().skip(1).collect();
    match name.as_str() {
        "curl" => std::process::exit(curl(&args)),
        "route" => println!("  interface: {}", env::var("IFACE").unwrap_or("en0".into())),
        "ip" => println!(
            "default via 192.0.2.254 dev {}",
            env::var("IFACE").unwrap_or("en0".into())
        ),
        "networksetup" => println!("Hardware Port: Wi-Fi\nDevice: en1"),
        "nmcli" => println!("en1:wifi:connected"),
        "dscacheutil" => println!("ip_address: 192.0.2.1"),
        "getent" => println!("192.0.2.1 host"),
        _ => tests(&me),
    }
}

/// The fake network. `MODE` picks the portal, `FAKE_DIR` holds what happened.
fn curl(args: &[String]) -> i32 {
    let mode = env::var("MODE").unwrap_or_default();
    let dir = PathBuf::from(env::var("FAKE_DIR").unwrap());
    let line = args.join(" ");
    let mut seen = fs::read_to_string(dir.join("args")).unwrap_or_default();
    seen += &line;
    seen.push('\n');
    fs::write(dir.join("args"), seen).unwrap();

    let value = |key: &str| {
        args.iter()
            .position(|a| a == key)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    let url = value("--url").unwrap_or_else(|| args.last().cloned().unwrap_or_default());
    let write_out = value("--write-out").unwrap_or_default();
    let granted = dir.join("granted");
    let grant = || fs::write(&granted, "").unwrap();
    let splash = "https://n1.network-auth.com/splash/abc/";

    let mut portal = match mode.as_str() {
        "meraki" | "spoof" | "still" | "splasherror" => format!("{splash}?mauth=x"),
        "telekom" | "telekom-spoof" => "https://hotspot.t-mobile.net/wlan".into(),
        "vodafone" => "https://hotspot.vodafone.de/portal?sid=abc".into(),
        "wifibahn" => "https://wifi.bahn.de/".into(),
        "click" | "asks" => "https://hotel.example/terms".into(),
        "custom" => "https://custom.example/".into(),
        "inline" => format!("http://{PROBE}/"),
        _ => String::new(),
    };
    if granted.exists() {
        portal.clear();
    }

    if url.contains(PROBE) {
        if mode == "down" || (mode == "deadwifi" && line.contains("--interface en1")) {
            print!(
                "{}",
                write_out
                    .replace("\\n", "\n")
                    .replace("%{json}", r#"{"exitcode":7,"response_code":0}"#)
            );
            return 7;
        }
        // what a portal that answers in place of the probe sends
        let form = r#"<html><body><form action="/accept" method="post"><button type="submit">Go</button></form></body></html>"#;
        if write_out.contains("%{json}") {
            let (eff, body) = if portal.is_empty() {
                (format!("http://{PROBE}/"), "success\n")
            } else if mode == "inline" {
                (portal.clone(), form)
            } else if mode == "click" {
                (
                    portal.clone(),
                    r#"<form action="/accept" method="post"><input type="checkbox" name="terms"><input type="submit"></form>"#,
                )
            } else if mode == "asks" {
                (
                    portal.clone(),
                    r#"<form action="/accept" method="post"><input type="text" name="room"><input type="submit"></form>"#,
                )
            } else {
                (portal.clone(), "<html>portal</html>")
            };
            let meta = format!(r#"{{"exitcode":0,"response_code":200,"url_effective":"{eff}"}}"#);
            print!(
                "{body}{}",
                write_out.replace("\\n", "\n").replace("%{json}", &meta)
            );
        } else if write_out.contains("response_code") {
            if portal.is_empty() {
                print!("200 ");
            } else {
                print!("302 {portal}");
            }
        } else if write_out.contains("redirect_url") {
            print!("{portal}");
        } else {
            let host = if mode == "telekom-spoof" {
                "evil.example"
            } else {
                "hotspot.t-mobile.net"
            };
            print!("<loginurl>https://{host}/login?a=1</loginurl>");
        }
        return 0;
    }
    if url.contains("/grant?") {
        if mode != "still" {
            grant();
        }
    } else if url.contains("network-auth.com") {
        if mode == "splasherror" {
            return 22;
        }
        let base = if mode == "spoof" {
            "https://evil.example/"
        } else {
            splash
        };
        print!(r#"<a href="{base}grant?continue_url=x&amp;a=1">Continue</a>"#);
    } else if url.contains("hotspot.t-mobile.net/login") {
        grant();
        print!("<logoffurl>https://x</logoffurl>");
    } else if url.contains("api/v4/session") {
        print!(r#"{{"session":"s1","loginProfiles":[{{"id":4}}]}}"#);
    } else if url.contains("api/v4/login") {
        grant();
        print!(r#"{{"success":true}}"#);
    } else if url.contains("/cna/logon") {
        grant();
        print!(r#"{{"result":"success"}}"#);
    } else if url.contains("hotel.example/accept") {
        // the post of the click-through form
        grant();
    } else if url.contains("custom.example") {
        grant();
    }
    0
}

struct Net {
    dir: PathBuf,
    state: PathBuf,
    admin: PathBuf,
    resources: PathBuf,
}

impl Net {
    fn check(&self, mode: &str, iface: &str) -> String {
        for f in ["granted", "args"] {
            let _ = fs::remove_file(self.dir.join(f));
        }
        let out = Command::new(env!("CARGO_BIN_EXE_travelmate-desktop"))
            .arg("--check")
            .env("MODE", mode)
            .env("IFACE", iface)
            .env("FAKE_DIR", &self.dir)
            .env("TRM_PATH", &self.dir)
            .env("TRM_RESOURCES", &self.resources)
            .env("TRM_STATE_DIR", &self.state)
            .env("TRM_ADMIN_DIR", &self.admin)
            .env("TRM_FAKE_LOGIN", "alice:p&ss")
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    fn sent(&self, text: &str) -> bool {
        fs::read_to_string(self.dir.join("args"))
            .unwrap_or_default()
            .contains(text)
    }
}

fn tests(me: &Path) {
    let dir = env::temp_dir().join(format!("trm-e2e-{}", std::process::id()));
    let net = Net {
        state: dir.join("state"),
        admin: dir.join("admin"),
        resources: Path::new(env!("CARGO_MANIFEST_DIR")).join("resources"),
        dir: dir.clone(),
    };
    fs::create_dir_all(net.state.join("plugins")).unwrap();
    for tool in [
        "curl",
        "route",
        "ip",
        "networksetup",
        "nmcli",
        "dscacheutil",
        "getent",
    ] {
        fs::copy(me, dir.join(format!("{tool}{}", env::consts::EXE_SUFFIX))).unwrap();
    }

    let mut failed = 0;
    let mut expect = |name: &str, ok: bool| {
        println!("{} {name}", if ok { "ok  " } else { "FAIL" });
        failed += u32::from(!ok);
    };
    let show_log = || {
        println!(
            "{}",
            fs::read_to_string(net.state.join("travelmate.log")).unwrap_or_default()
        )
    };

    for (mode, want) in [
        ("online", "Online"),
        ("other", "Online"),
        ("click", "NoPlugin"),
        ("inline", "NoPlugin"),
        ("meraki", "LoggedIn"),
        ("spoof", "Failed"),
        ("splasherror", "Failed"),
        ("still", "Failed"),
        ("down", "CheckFailed"),
        ("telekom", "LoggedIn"),
        ("telekom-spoof", "Failed"),
        ("vodafone", "LoggedIn"),
        ("wifibahn", "LoggedIn"),
    ] {
        let got = net.check(mode, "en0");
        expect(&format!("{mode}: {want}, got {got}"), got == want);
        if got != want {
            show_log();
        }
    }

    net.check("telekom", "en0");
    expect(
        "sends the saved login, encoded",
        net.sent("UserName=alice&Password=p%26ss"),
    );
    net.check("telekom-spoof", "en0");
    expect("no password to a spoofed host", !net.sent("p%26ss"));

    // generic-click runs only once the user has chosen it for a host
    let rule = "^https?://hotel\\.example([:/?]|$) generic-click\n";
    fs::write(net.state.join("portals.conf"), rule).unwrap();
    let got = net.check("click", "en0");
    expect(
        &format!("generic-click logs in, got {got}"),
        got == "LoggedIn",
    );
    expect("ticks the terms box", net.sent("terms=on"));
    let got = net.check("asks", "en0");
    expect(
        &format!("generic-click leaves a question to the user, got {got}"),
        got == "Failed",
    );

    // a plugin of the user's own, with travelmate's plugin API
    fs::write(
        net.state.join("plugins/mine.uc"),
        "import { fetch } from 'travelmate.login';\nexit(fetch('https://custom.example/go').rc);\n",
    )
    .unwrap();
    fs::write(
        net.state.join("portals.conf"),
        "^https://custom\\.example/ mine\n",
    )
    .unwrap();
    let got = net.check("custom", "en0");
    expect(
        &format!("runs the user's own plugin, got {got}"),
        got == "LoggedIn",
    );

    // an administrator's rules replace the user's
    fs::create_dir_all(&net.admin).unwrap();
    fs::write(net.admin.join("portals.conf"), "^https://nothing/ meraki\n").unwrap();
    let got = net.check("custom", "en0");
    expect(
        &format!("administrator rules win, got {got}"),
        got == "NoPlugin",
    );
    fs::remove_dir_all(&net.admin).unwrap();

    if !cfg!(windows) {
        let got = net.check("deadwifi", "en0");
        expect(
            &format!("a dead interface does not hide a working one, got {got}"),
            got == "Online",
        );
        net.check("online", "en0");
        expect("checks Wi-Fi", net.sent("--interface en1"));
        expect("also checks the default route", net.sent("--interface en0"));
        net.check("online", "utun3");
        expect("skips a VPN route", !net.sent("--interface utun3"));
    }

    let _ = fs::remove_dir_all(&dir);
    if failed > 0 {
        show_log();
        println!("{failed} failed");
        std::process::exit(1);
    }
}
