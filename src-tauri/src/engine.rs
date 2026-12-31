//! Find a welcome page, run the travelmate plugin that matches it.
use crate::meraki;
use regex::Regex;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use std::{env, fs, io::Write};

const PROBE: &str = "http://detectportal.firefox.com";

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Outcome {
    Online,
    NoPlugin,
    LoggedIn,
    Failed,
    CheckFailed,
}

pub struct Rule {
    pub re: Regex,
    pub plugin: String,
    pub login: Option<String>,
}

pub fn parse_rules(text: &str) -> Vec<Rule> {
    text.lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .filter_map(|l| {
            let mut f = l.split_whitespace();
            let re = Regex::new(f.next()?).ok()?;
            let plugin = f.next()?.to_string();
            // a plugin name is a file name, never a path
            if !plugin
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-')
            {
                return None;
            }
            Some(Rule {
                re,
                plugin,
                login: f.next().map(str::to_string),
            })
        })
        .collect()
}

pub struct Engine {
    pub resources: PathBuf,
    pub state: PathBuf,
}

const NULL: &str = if cfg!(windows) { "NUL" } else { "/dev/null" };
const USER_AGENT: &str = "Mozilla/5.0 (X11; Linux x86_64; rv:144.0) Gecko/20100101 Firefox/144.0";

/// System directories only, so a `curl` planted on the user's PATH is never run.
fn path_var() -> std::ffi::OsString {
    env::var_os("TRM_PATH").unwrap_or_else(|| {
        if cfg!(windows) {
            let root = env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
            Path::new(&root).join("System32").into()
        } else {
            "/usr/bin:/bin:/usr/sbin:/sbin".into()
        }
    })
}

/// Windows has no ucode, so it runs the Rust port. Debug builds can ask for it, to test it.
fn native_plugins() -> bool {
    cfg!(windows) || (cfg!(debug_assertions) && env::var_os("TRM_NATIVE").is_some())
}

/// Run a command found on our own PATH, killed after `limit`.
fn run(mut cmd: Command, limit: Duration) -> Option<(i32, String)> {
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x0800_0000); // no console window
    let mut child = cmd
        .env("PATH", path_var())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .ok()?;
    let start = Instant::now();
    while child.try_wait().ok()?.is_none() {
        if start.elapsed() > limit {
            let _ = child.kill();
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let out = child.wait_with_output().ok()?;
    let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&out.stderr));
    Some((out.status.code().unwrap_or(-1), text))
}

fn tool(name: &str) -> Command {
    // Command resolves names with the parent PATH, so look them up ourselves
    let file = format!("{name}{}", env::consts::EXE_SUFFIX);
    let found = env::split_paths(&path_var())
        .map(|d| d.join(&file))
        .find(|p| p.is_file());
    Command::new(found.unwrap_or_else(|| name.into()))
}

fn out(name: &str, args: &[&str]) -> String {
    let mut c = tool(name);
    c.args(args);
    run(c, Duration::from_secs(10))
        .map(|r| r.1)
        .unwrap_or_default()
}

/// Interfaces to check: Wi-Fi, plus the default route if it is a different, physical one.
fn interfaces() -> Vec<String> {
    // Windows curl cannot bind to an interface by name: check the default route only
    if cfg!(windows) {
        return vec![String::new()];
    }
    let mut devs: Vec<String> = Vec::new();
    let after = |text: &str, key: &str| -> Option<String> {
        let mut w = text.split_whitespace();
        w.find(|x| *x == key)?;
        w.next().map(str::to_string)
    };
    let default = if cfg!(target_os = "macos") {
        let ports = out("networksetup", &["-listallhardwareports"]);
        if let Some(i) = ports.find("Hardware Port: Wi-Fi") {
            devs.extend(after(&ports[i..], "Device:"));
        }
        after(&out("route", &["-n", "get", "default"]), "interface:")
    } else {
        for line in out("nmcli", &["-t", "-f", "DEVICE,TYPE,STATE", "device"]).lines() {
            let f: Vec<&str> = line.split(':').collect();
            if f.len() == 3 && f[1] == "wifi" && f[2].starts_with("connected") {
                devs.push(f[0].into());
            }
        }
        after(&out("ip", &["route", "show", "default"]), "dev")
    };
    if let Some(d) = default {
        let tunnel = ["utun", "tun", "tap", "wg", "tailscale", "ppp"]
            .iter()
            .any(|p| d.starts_with(p));
        if !tunnel && !devs.contains(&d) {
            devs.push(d);
        }
    }
    devs
}

impl Engine {
    pub fn log(&self, msg: &str) {
        let _ = fs::create_dir_all(&self.state);
        let now = chrono::Local::now().format("%F %T");
        if let Ok(mut f) = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.state.join("travelmate.log"))
        {
            let _ = writeln!(f, "{now} {}", msg.trim());
        }
    }

    pub fn tail(&self, n: usize) -> Vec<String> {
        let text = fs::read_to_string(self.state.join("travelmate.log")).unwrap_or_default();
        let lines: Vec<&str> = text.lines().collect();
        lines[lines.len().saturating_sub(n)..]
            .iter()
            .map(|s| s.to_string())
            .collect()
    }

    /// An admin file (for example pushed by device management) wins over the bundled rules.
    pub fn rules(&self) -> Vec<Rule> {
        let admin = env::var_os("TRM_RULES")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                if cfg!(windows) {
                    PathBuf::from(env::var_os("ProgramData").unwrap_or_default())
                        .join("travelmate-desktop/portals.conf")
                } else {
                    "/etc/travelmate-desktop/portals.conf".into()
                }
            });
        let text = fs::read_to_string(admin)
            .or_else(|_| fs::read_to_string(self.resources.join("portals.conf")))
            .unwrap_or_default();
        parse_rules(&text)
    }

    pub fn check(&self) -> Outcome {
        // "no answer" is reported only if no interface answered
        let mut worst = Outcome::CheckFailed;
        for dev in interfaces() {
            let o = self.check_dev(&dev);
            let rank = |o| match o {
                Outcome::LoggedIn => 4,
                Outcome::Failed => 3,
                Outcome::NoPlugin => 2,
                Outcome::Online => 1,
                Outcome::CheckFailed => 0,
            };
            if rank(o) > rank(worst) {
                worst = o;
            }
        }
        worst
    }

    fn check_dev(&self, dev: &str) -> Outcome {
        let mut c = tool("curl");
        c.args([
            "-sS",
            "-o",
            NULL,
            "-w",
            "%{redirect_url}",
            "--max-time",
            "10",
            "--retry",
            "2",
            "--retry-all-errors",
        ]);
        if !dev.is_empty() {
            c.args(["--interface", dev]);
        }
        c.arg(PROBE);
        let url = match run(c, Duration::from_secs(40)) {
            Some((0, url)) => url.trim().to_string(),
            _ => {
                self.log(&format!("{dev}: check failed, no answer"));
                return Outcome::CheckFailed;
            }
        };
        if url.is_empty() {
            return Outcome::Online;
        }
        let shown = url.split('?').next().unwrap_or("");
        let Some(rule) = self.rules().into_iter().find(|r| r.re.is_match(&url)) else {
            self.log(&format!("{dev}: no plugin for welcome page {shown}"));
            return Outcome::NoPlugin;
        };
        if native_plugins() {
            return self.run_native(dev, &rule.plugin);
        }
        let (user, pass) = rule
            .login
            .as_deref()
            .and_then(load_login)
            .unwrap_or_default();
        let uc = self.resources.join("ucode");
        let mut c = Command::new(uc.join("ucode"));
        c.arg("-L")
            .arg(uc.join("*.so"))
            .arg("-L")
            .arg(self.resources.join("lib").join("*.uc"))
            .arg(
                self.resources
                    .join("plugins")
                    .join(format!("{}.uc", rule.plugin)),
            )
            .args([&user, &pass])
            .env("TRM_DEVICE", dev)
            .env("TRM_STATE", &self.state);
        let _ = fs::create_dir_all(&self.state);
        let (rc, text) =
            run(c, Duration::from_secs(90)).unwrap_or((-1, "could not start ucode".into()));
        self.finish(dev, &rule.plugin, rc, &text)
    }

    fn run_native(&self, dev: &str, plugin: &str) -> Outcome {
        if plugin != "meraki" {
            self.log(&format!("{dev}: {plugin} is not available on this system"));
            return Outcome::NoPlugin;
        }
        let _ = fs::create_dir_all(&self.state);
        let jar = self.state.join("meraki.cookie");
        let rc = meraki::login(PROBE, &jar.to_string_lossy(), NULL, |req| {
            let mut c = tool("curl");
            // the same curl arguments as travelmate's common.uc
            c.args(["--silent", "--fail", "--referer", "http://www.example.com"])
                .args(["--retry", "1", "--retry-delay", "1", "--max-time", "5"])
                .args(["--proto", "=http,https", "--proto-redir", "=http,https"])
                .args(["--user-agent", USER_AGENT]);
            if req.follow {
                c.arg("--location");
            }
            if !dev.is_empty() {
                c.args(["--interface", dev]);
            }
            if let Some(w) = req.write_out {
                c.args(["--write-out", w]);
            }
            c.args(&req.args).args(["--url", req.url]);
            match run(c, Duration::from_secs(20)) {
                Some((0, body)) => Some(body),
                _ => None,
            }
        });
        self.finish(dev, plugin, rc, "")
    }

    fn finish(&self, dev: &str, plugin: &str, rc: i32, text: &str) -> Outcome {
        if rc == meraki::LOGGED_IN {
            self.log(&format!("{dev}: {plugin} logged in"));
            Outcome::LoggedIn
        } else {
            self.log(&format!("{dev}: {plugin} failed (rc {rc}) {text}"));
            Outcome::Failed
        }
    }
}

const SERVICE: &str = "travelmate-desktop";

/// One keychain entry per login name from portals.conf, holding "user\npassword".
pub fn save_login(name: &str, user: &str, pass: &str) -> Result<(), String> {
    keyring::Entry::new(SERVICE, name)
        .and_then(|e| e.set_password(&format!("{user}\n{pass}")))
        .map_err(|e| e.to_string())
}

fn load_login(name: &str) -> Option<(String, String)> {
    if let Ok(fake) = env::var("TRM_FAKE_LOGIN") {
        if cfg!(debug_assertions) {
            return fake.split_once(':').map(|(u, p)| (u.into(), p.into()));
        }
    }
    let secret = keyring::Entry::new(SERVICE, name)
        .ok()?
        .get_password()
        .ok()?;
    secret.split_once('\n').map(|(u, p)| (u.into(), p.into()))
}
