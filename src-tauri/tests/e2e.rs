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
        "nmcli" | "netsh" | "networksetup" | "ipconfig" | "scutil" | "rasdial" | "svc"
        | "msmtp" | "timedatectl" | "sntp" | "w32tm" | "powershell" => {
            std::process::exit(wifi(&name, &args))
        }
        "route" => println!("  interface: {}", env::var("IFACE").unwrap_or("en0".into())),
        "ip" => println!(
            "default via 192.0.2.254 dev {}",
            env::var("IFACE").unwrap_or("en0".into())
        ),
        "dscacheutil" => println!("ip_address: 192.0.2.1"),
        "getent" => println!("192.0.2.1 host"),
        _ => tests(&me),
    }
}

fn record(dir: &Path, line: &str) {
    let mut seen = fs::read_to_string(dir.join("args")).unwrap_or_default();
    seen += line;
    seen.push('\n');
    fs::write(dir.join("args"), seen).unwrap();
}

/// The fake Wi-Fi. `FAKE_DIR/scan` lists `ssid|bssid|quality|open`, `FAKE_DIR/broken` names the
/// networks that cannot be joined, `FAKE_DIR/joined` is where we are.
fn wifi(tool: &str, args: &[String]) -> i32 {
    let dir = PathBuf::from(env::var("FAKE_DIR").unwrap());
    let line = args.join(" ");
    record(&dir, &format!("{tool} {line}"));
    let read = |f: &str| fs::read_to_string(dir.join(f)).unwrap_or_default();
    let joined = read("joined");
    let scan: Vec<Vec<String>> = read("scan")
        .lines()
        .map(|l| l.split('|').map(str::to_string).collect())
        .collect();
    let join = |ssid: &str| {
        if read("broken").lines().any(|l| l == ssid) || !scan.iter().any(|n| n[0] == ssid) {
            println!("Could not find network {ssid}.");
            false
        } else {
            fs::write(dir.join("joined"), ssid).unwrap();
            true
        }
    };
    let arg = |i: usize| args.get(i).cloned().unwrap_or_default();
    match tool {
        "nmcli" if line.ends_with("DEVICE,TYPE device") => {
            println!("wlan0:wifi\nwlan1:wifi\neth0:ethernet")
        }
        "nmcli" if line.contains("DEVICE,TYPE,STATE") => println!("en1:wifi:connected"),
        "nmcli" if line.contains("wifi list") => {
            for n in &scan {
                let used = if n[0] == joined { "*" } else { " " };
                let security = if n[3] == "open" { "" } else { "WPA2" };
                println!(
                    "{used}:{}:{}:{security}:{}",
                    n[1].replace(':', "\\:"),
                    n[2],
                    n[0]
                );
            }
        }
        // no saved connection, so that the app connects by name
        "nmcli" if line.starts_with("connection show") => return 10,
        "nmcli" if line.starts_with("device wifi connect") => return i32::from(!join(&arg(3))),
        "netsh" if line.starts_with("wlan show networks") => {
            for (i, n) in scan.iter().enumerate() {
                let auth = if n[3] == "open" {
                    "Open"
                } else {
                    "WPA2-Personal"
                };
                println!("SSID {} : {}\n    Authentication : {auth}", i + 1, n[0]);
                println!("    BSSID 1 : {}\n         Signal : {}%", n[1], n[2]);
            }
        }
        "netsh" if line.starts_with("wlan show interfaces") => {
            println!("    Name : Wi-Fi");
            if let Some(n) = scan.iter().find(|n| n[0] == joined) {
                println!("    SSID : {joined}\n    Signal : {}%", n[2]);
            }
        }
        "netsh" if line.starts_with("wlan show profile") => return 1,
        "netsh" if line.starts_with("wlan connect") => {
            return i32::from(!join(arg(2).trim_start_matches("name=")))
        }
        "networksetup" if line.starts_with("-listallhardwareports") => {
            println!("Hardware Port: Wi-Fi\nDevice: en1")
        }
        // like the real one: exit 0 and a message when it fails
        "networksetup" => {
            join(&arg(2));
        }
        "ipconfig" => return i32::from(joined.is_empty()),
        "timedatectl" => println!("yes"),
        "powershell" => record(
            &dir,
            &format!(
                "hotspot {} {}",
                env::var("TRM_AP").unwrap_or_default(),
                env::var("TRM_AP_SSID").unwrap_or_default()
            ),
        ),
        "msmtp" => {
            let mut mail = String::new();
            std::io::Read::read_to_string(&mut std::io::stdin(), &mut mail).unwrap();
            fs::write(dir.join("mail"), mail).unwrap();
        }
        _ => {}
    }
    0
}

/// The fake network. `MODE` picks the portal, `FAKE_DIR` holds what happened.
fn curl(args: &[String]) -> i32 {
    let mode = env::var("MODE").unwrap_or_default();
    let dir = PathBuf::from(env::var("FAKE_DIR").unwrap());
    let line = args.join(" ");
    record(&dir, &line);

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
    /// One full cycle as on `os`, with these settings and this Wi-Fi in range.
    fn connect(&self, os: &str, mode: &str, config: &str, scan: &str) -> String {
        for f in ["joined", "broken"] {
            let _ = fs::remove_file(self.dir.join(f));
        }
        let _ = fs::remove_file(self.state.join("runtime.json"));
        fs::write(self.dir.join("scan"), scan).unwrap();
        fs::write(self.state.join("config.json"), config).unwrap();
        self.again(os, mode)
    }

    /// The next cycle: keeps what the last one left.
    fn again(&self, os: &str, mode: &str) -> String {
        for f in ["granted", "args"] {
            let _ = fs::remove_file(self.dir.join(f));
        }
        self.run("--connect", os, mode, "en0")
    }

    fn hotspot_password(&self, password: &str) {
        let file = self.dir.join("password");
        if password.is_empty() {
            let _ = fs::remove_file(file);
        } else {
            fs::write(file, password).unwrap();
        }
    }

    fn config(&self) -> String {
        fs::read_to_string(self.state.join("config.json")).unwrap_or_default()
    }

    fn check(&self, mode: &str, iface: &str) -> String {
        for f in ["granted", "args"] {
            let _ = fs::remove_file(self.dir.join(f));
        }
        self.run("--check", "", mode, iface)
    }

    fn run(&self, command: &str, os: &str, mode: &str, iface: &str) -> String {
        let out = Command::new(env!("CARGO_BIN_EXE_travelmate-desktop"))
            .arg(command)
            .env("TRM_OS", os)
            .env("MODE", mode)
            .env("IFACE", iface)
            .env("FAKE_DIR", &self.dir)
            .env("TRM_PATH", &self.dir)
            .env("TRM_RESOURCES", &self.resources)
            .env("TRM_STATE_DIR", &self.state)
            .env("TRM_ADMIN_DIR", &self.admin)
            .env(
                "TRM_FAKE_LOGIN",
                format!(
                    "alice:{}",
                    fs::read_to_string(self.dir.join("password")).unwrap_or("p&ss".into())
                ),
            )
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
        "netsh",
        "ipconfig",
        "scutil",
        "rasdial",
        "svc",
        "msmtp",
        "timedatectl",
        "sntp",
        "w32tm",
        "powershell",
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

    router_features(&mut expect, &net);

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

/// travelmate's router features, with each system's Wi-Fi commands.
fn router_features(expect: &mut impl FnMut(&str, bool), net: &Net) {
    let _ = fs::remove_file(net.state.join("portals.conf"));
    let svc = net
        .dir
        .join(format!("svc{}", env::consts::EXE_SUFFIX))
        .to_string_lossy()
        .replace('\\', "/");
    let base = |extra: &str, uplinks: &str| {
        format!(r#"{{"trm_enabled":true,"trm_maxwait":1,{extra}"uplinks":[{uplinks}]}}"#)
    };
    let two = r#"{"ssid":"Home"},{"ssid":"Hotel"}"#;
    let near = "Hotel|aa:bb:cc:00:00:01|80|open\nHome|a8:bb:cc:00:00:02|60|wpa";

    for os in ["linux", "windows", "macos"] {
        let got = net.connect(os, "online", &base("", two), near);
        let on = fs::read_to_string(net.dir.join("joined")).unwrap_or_default();
        expect(
            &format!("{os}: joins the highest priority network, got {got} on {on}"),
            got == "Online" && on == "Home",
        );

        // the first is out of range
        let got = net.connect(
            os,
            "online",
            &base("", two),
            "Hotel|aa:bb:cc:00:00:01|80|open",
        );
        let on = fs::read_to_string(net.dir.join("joined")).unwrap_or_default();
        expect(
            &format!("{os}: goes on to the next network, got {got} on {on}"),
            on == "Hotel",
        );

        let unmanaged = r#"{"uplinks":[{"ssid":"Home"}]}"#;
        net.connect(os, "online", unmanaged, near);
        expect(
            &format!("{os}: leaves Wi-Fi alone unless told to manage it"),
            !net.dir.join("joined").exists(),
        );

        // a network with its own plugin, services and VPN, then e-mail
        let hotel =
            r#"{"ssid":"Hotel","script":"generic-click","vpn":"office","services":["mesh"]}"#;
        let extra = format!(
            r#""trm_vpn":true,"trm_mail":true,"trm_mailreceiver":"me@example.com","services":{{"mesh":{{"down":["{svc}","down"],"up":["{svc}","up"]}}}},"#
        );
        let got = net.connect(os, "click", &base(&extra, hotel), near);
        let calls = fs::read_to_string(net.dir.join("args")).unwrap_or_default();
        expect(
            &format!("{os}: the network's own plugin logs in, got {got}"),
            got == "LoggedIn",
        );
        let at = |s: &str| calls.find(s);
        expect(
            &format!("{os}: stops services for the login and starts them after"),
            matches!((at("svc down"), at("terms=on"), at("svc up")), (Some(a), Some(b), Some(c)) if a < b && b < c),
        );
        let vpn = match os {
            "linux" => "nmcli connection up id office",
            "windows" => "rasdial office",
            _ => "scutil --nc start office",
        };
        expect(&format!("{os}: starts the VPN"), at(vpn).is_some());
        let clock = match os {
            "linux" => "timedatectl show",
            "windows" => "w32tm /query",
            _ => "sntp -t",
        };
        expect(
            &format!("{os}: checks the clock before the e-mail"),
            at(clock).is_some() && at(clock) < at("msmtp"),
        );
        expect(
            &format!("{os}: sends the e-mail"),
            at("msmtp -a trm_notify me@example.com").is_some(),
        );
    }

    for os in ["linux", "windows"] {
        let got = net.connect(
            os,
            "online",
            &base(r#""trm_autoadd":true,"trm_ssidfilter":["Chrome*"],"trm_eviltwin":true,"#, ""),
            "Chromecast1|a8:bb:cc:00:00:03|99|open\nTwin|a2:bb:cc:00:00:04|95|open\nCafe|a8:bb:cc:00:00:05|70|open\nLocked|a8:bb:cc:00:00:06|90|wpa",
        );
        let cfg = net.config();
        expect(
            &format!("{os}: adds and joins only the acceptable open network, got {got}"),
            cfg.contains("\"Cafe\"")
                && !cfg.contains("Chromecast1\",\n")
                && !cfg.contains("\"Twin\"")
                && !cfg.contains("\"Locked\""),
        );

        net.connect(
            os,
            "online",
            &base("", two),
            "Home|a8:bb:cc:00:00:02|20|wpa",
        );
        expect(
            &format!("{os}: ignores a signal below the minimum"),
            !net.dir.join("joined").exists(),
        );

        // three failures disable a network, then the next one is used
        net.connect(os, "online", &base("", two), near);
        let _ = fs::remove_file(net.dir.join("joined"));
        let _ = fs::remove_file(net.state.join("runtime.json"));
        fs::write(net.dir.join("broken"), "Home").unwrap();
        for _ in 0..3 {
            let _ = fs::remove_file(net.dir.join("joined"));
            net.again(os, "online");
        }
        let cfg: serde_json::Value = serde_json::from_str(&net.config()).unwrap_or_default();
        expect(
            &format!("{os}: disables a network after 3 failed attempts"),
            cfg["uplinks"][0]["enabled"] == false && cfg["uplinks"][1]["enabled"] == true,
        );
    }

    for os in ["linux", "windows"] {
        net.connect(os, "online", &base("", two), near);
        fs::write(net.dir.join("joined"), "Hotel").unwrap();
        fs::write(
            net.dir.join("scan"),
            "Hotel|aa:bb:cc:00:00:01|10|open\nHome|a8:bb:cc:00:00:02|60|wpa",
        )
        .unwrap();
        net.again(os, "online");
        expect(
            &format!("{os}: gives up a connection that got too weak"),
            fs::read_to_string(net.dir.join("joined")).unwrap_or_default() == "Home",
        );
    }

    let got = net.connect(
        "linux",
        "online",
        &base(r#""trm_proactive":true,"#, two),
        "Home|a8:bb:cc:00:00:02|60|wpa\nHotel|aa:bb:cc:00:00:01|80|open",
    );
    fs::write(net.dir.join("joined"), "Hotel").unwrap();
    net.again("linux", "online");
    expect(
        &format!("proactive: moves to the higher priority network, first run {got}"),
        fs::read_to_string(net.dir.join("joined")).unwrap_or_default() == "Home",
    );

    // which adapters, and in which order
    for (extra, want) in [
        ("", "ifname wlan0"),
        (r#""trm_revradio":true,"#, "ifname wlan1"),
        (r#""trm_radio":["wlan1"],"#, "ifname wlan1"),
    ] {
        net.connect("linux", "online", &base(extra, two), near);
        let calls = fs::read_to_string(net.dir.join("args")).unwrap_or_default();
        let first = calls
            .lines()
            .find(|l| l.contains("wifi connect"))
            .unwrap_or_default();
        expect(
            &format!("radios {extra}: joins with {want}"),
            first.contains(want),
        );
    }
    net.connect(
        "linux",
        "online",
        &base(r#""trm_radio":["gone"],"#, two),
        near,
    );
    expect(
        "never uses an adapter that was not chosen",
        !net.dir.join("joined").exists(),
    );
    net.connect(
        "linux",
        "online",
        &base("", r#"{"ssid":"Home","hidden":true}"#),
        near,
    );
    let calls = fs::read_to_string(net.dir.join("args")).unwrap_or_default();
    expect(
        "joins a hidden network as hidden",
        calls.contains("hidden yes"),
    );

    // travelmate's mail template
    fs::write(
        net.state.join("mail.template"),
        "<p>{% if (station_id): %}on {{ station_id }} via {{ board.system }}{% endif %}</p>\n",
    )
    .unwrap();
    let extra = r#""trm_mail":true,"trm_mailreceiver":"me@example.com","#;
    net.connect("linux", "online", &base(extra, two), near);
    let mail = fs::read_to_string(net.dir.join("mail")).unwrap_or_default();
    expect(
        "renders the user's mail template",
        mail.contains(&format!("<p>on Home via {}</p>", env::consts::OS))
            && mail.contains("Content-Type: text/html"),
    );
    fs::remove_file(net.state.join("mail.template")).unwrap();

    // the access point; TRM_FAKE_LOGIN gives its password as "p&ss", too short
    let ap = r#"{"ap_ssid":"Travel","ap_radio":"wlan1"}"#;
    for os in ["linux", "windows", "macos"] {
        fs::write(net.state.join("config.json"), ap).unwrap();
        let _ = fs::remove_file(net.dir.join("args"));
        net.run("--hotspot-on", os, "online", "en0");
        let calls = fs::read_to_string(net.dir.join("args")).unwrap_or_default();
        expect(
            &format!("{os}: refuses a hotspot with a short password"),
            !calls.contains("hotspot"),
        );
        net.hotspot_password("long enough");
        net.run("--hotspot-on", os, "online", "en0");
        net.run("--hotspot-off", os, "online", "en0");
        net.hotspot_password("");
        let calls = fs::read_to_string(net.dir.join("args")).unwrap_or_default();
        let ok = match os {
            "linux" => {
                calls.contains(
                    "device wifi hotspot ifname wlan1 con-name travelmate-hotspot ssid Travel",
                ) && calls.contains("connection down travelmate-hotspot")
            }
            "windows" => calls.contains("hotspot on Travel") && calls.contains("hotspot off"),
            _ => !calls.contains("hotspot"),
        };
        expect(
            &format!("{os}: starts and stops the hotspot as the system allows"),
            ok,
        );
    }

    let got = net.connect("linux", "online", "{ not json", near);
    expect(
        &format!("a broken config is not overwritten, got {got}"),
        net.config() == "{ not json",
    );
    let _ = fs::remove_file(net.state.join("config.json"));
}
