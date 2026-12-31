//! Check the connection with travelmate's own logic and run the plugin that matches the welcome page.
use regex::Regex;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use std::{env, fs, io::Read, io::Write};

/// The plugin travelmate never picks on its own: it accepts any page's terms.
const CLICK_THROUGH: &str = "generic-click";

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
    /// The last welcome page no plugin was chosen for.
    pub unhandled: Arc<Mutex<Option<String>>>,
}

/// Where administrators put `portals.conf` and `plugins/`.
fn admin_dir() -> PathBuf {
    env::var_os("TRM_ADMIN_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            if cfg!(windows) {
                PathBuf::from(env::var_os("ProgramData").unwrap_or_default())
                    .join("travelmate-desktop")
            } else {
                "/etc/travelmate-desktop".into()
            }
        })
}

/// System directories only, so a `curl` planted on the user's PATH is never run.
fn system_path() -> std::ffi::OsString {
    env::var_os("TRM_PATH").unwrap_or_else(|| {
        if cfg!(windows) {
            let root = env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
            Path::new(&root).join("System32").into()
        } else {
            "/usr/bin:/bin:/usr/sbin:/sbin".into()
        }
    })
}

/// Run a command, killed after `limit`. Returns the exit code, stdout and stderr.
fn run(mut cmd: Command, limit: Duration) -> Option<(i32, String, String)> {
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x0800_0000); // no console window
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .ok()?;
    // drain both pipes while waiting, a large page must not block the child
    let drain = |mut pipe: Box<dyn Read + Send>| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = pipe.read_to_end(&mut buf);
            String::from_utf8_lossy(&buf).into_owned()
        })
    };
    let out = drain(Box::new(child.stdout.take()?));
    let err = drain(Box::new(child.stderr.take()?));
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().ok()? {
            break status;
        }
        if start.elapsed() > limit {
            let _ = child.kill();
            break child.wait().ok()?;
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    Some((
        status.code().unwrap_or(-1),
        out.join().unwrap_or_default(),
        err.join().unwrap_or_default(),
    ))
}

/// Output of a system tool looked up on `system_path`.
fn out(name: &str, args: &[&str]) -> String {
    let file = format!("{name}{}", env::consts::EXE_SUFFIX);
    let found = env::split_paths(&system_path())
        .map(|d| d.join(&file))
        .find(|p| p.is_file());
    let mut c = Command::new(found.unwrap_or_else(|| name.into()));
    c.args(args).env("PATH", system_path());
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

/// Addresses of all interfaces that are up, to notice that the network changed.
pub fn addresses() -> Vec<String> {
    let mut list: Vec<String> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter(|i| !i.is_loopback() && !i.ip().is_ipv6())
        .map(|i| format!("{} {}", i.name, i.ip()))
        .collect();
    list.sort();
    list
}

/// A path as the bundled ucode reads it. Its MSYS runtime takes `C:\x` for a relative path, so on
/// Windows drive paths become `/proc/cygdrive/c/x`, which needs no mount table.
fn posix(path: &str) -> String {
    if !cfg!(windows) && !cfg!(test) {
        return path.to_string();
    }
    let p = path.replace('\\', "/");
    let p = p.strip_prefix("//?/").unwrap_or(&p);
    match p.as_bytes() {
        [drive, b':', b'/', ..] if drive.is_ascii_alphabetic() => format!(
            "/proc/cygdrive/{}{}",
            drive.to_ascii_lowercase() as char,
            &p[2..]
        ),
        _ => p.to_string(),
    }
}

/// A host name that is safe to put into a rule.
fn valid_host(h: &str) -> bool {
    !h.is_empty()
        && h.len() <= 253
        && h.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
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

    /// An administrator file replaces everything, otherwise the user's rules come before the bundled ones.
    pub fn rules(&self) -> Vec<Rule> {
        if let Ok(text) = fs::read_to_string(admin_dir().join("portals.conf")) {
            return parse_rules(&text);
        }
        let mut text = fs::read_to_string(self.state.join("portals.conf")).unwrap_or_default();
        text.push('\n');
        text += &fs::read_to_string(self.resources.join("portals.conf")).unwrap_or_default();
        parse_rules(&text)
    }

    /// Accept the terms of this host's welcome page from now on.
    pub fn allow_click_through(&self, host: &str) -> Result<(), String> {
        if !valid_host(host) {
            return Err("not a host name".into());
        }
        fs::create_dir_all(&self.state).map_err(|e| e.to_string())?;
        let rule = format!(
            "^https?://{}([:/?]|$) {CLICK_THROUGH}\n",
            regex::escape(host)
        );
        fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.state.join("portals.conf"))
            .and_then(|mut f| f.write_all(rule.as_bytes()))
            .map_err(|e| e.to_string())
    }

    /// Plugins of the administrator, then the user's own, then the bundled ones.
    fn plugin(&self, name: &str) -> PathBuf {
        let file = format!("{name}.uc");
        [admin_dir(), self.state.clone(), self.resources.clone()]
            .iter()
            .map(|d| d.join("plugins").join(&file))
            .find(|p| p.is_file())
            .unwrap_or_else(|| self.resources.join("plugins").join(&file))
    }

    /// The bundled interpreter, set up to run `script` on the interface `dev`.
    fn ucode(&self, dev: &str, script: &Path) -> Command {
        let slashed = |p: PathBuf| posix(&p.to_string_lossy());
        let uc = self.resources.join("ucode");
        let module = if cfg!(windows) { "*.dll" } else { "*.so" };
        let mut c = Command::new(uc.join(format!("ucode{}", env::consts::EXE_SUFFIX)));
        // on Windows the bundled curl sits next to ucode, it understands the plugins' paths
        let path = match env::var_os("TRM_PATH") {
            Some(p) => p,
            None if cfg!(windows) => uc.clone().into(),
            None => system_path(),
        };
        if cfg!(windows) {
            // MSYS would expand the '*' of the module patterns into file names
            c.env("MSYS", "noglob");
            c.env("CURL_CA_BUNDLE", uc.join("etc").join("ca-bundle.crt"));
        }
        c.arg("-L")
            .arg(slashed(uc.join(module)))
            .arg("-L")
            .arg(slashed(self.resources.join("lib").join("*.uc")))
            .arg(slashed(script.to_path_buf()))
            .env("PATH", path)
            .env("TRM_DEVICE", dev)
            .env("TRM_STATE", slashed(self.state.clone()));
        c
    }

    pub fn check(&self) -> Outcome {
        // "no answer" is reported only if no interface answered
        let mut worst = Outcome::CheckFailed;
        *self.unhandled.lock().unwrap() = None;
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
        let _ = fs::create_dir_all(&self.state);
        let at = if dev.is_empty() { "default" } else { dev };
        let probe = run(
            self.ucode(dev, &self.resources.join("probe.uc")),
            Duration::from_secs(40),
        );
        let Some((0, reply, _)) = probe else {
            let why = probe.map_or("could not start ucode".into(), |p| p.2);
            self.log(&format!("{at}: check could not run: {why}"));
            return Outcome::CheckFailed;
        };
        let reply: serde_json::Value = serde_json::from_str(&reply).unwrap_or_default();
        match reply["net"].as_str() {
            Some("ok") => return Outcome::Online,
            Some("cp") => {}
            _ => {
                // say nothing about an interface that is not connected at all
                if addresses()
                    .iter()
                    .any(|a| a.starts_with(&format!("{dev} ")))
                {
                    self.log(&format!("{at}: check failed, no answer"));
                }
                return Outcome::CheckFailed;
            }
        }
        let url = reply["url"].as_str().unwrap_or_default();
        let host = reply["domain"].as_str().unwrap_or_default();
        let Some(rule) = self.rules().into_iter().find(|r| r.re.is_match(url)) else {
            self.log(&format!("{at}: no plugin for welcome page {host}"));
            *self.unhandled.lock().unwrap() = Some(host.to_string()).filter(|h| valid_host(h));
            return Outcome::NoPlugin;
        };
        let (user, pass) = rule
            .login
            .as_deref()
            .and_then(load_login)
            .unwrap_or_default();
        let mut c = self.ucode(dev, &self.plugin(&rule.plugin));
        c.args([&user, &pass]);
        let (rc, _, err) = run(c, Duration::from_secs(90)).unwrap_or((
            -1,
            String::new(),
            "could not start ucode".into(),
        ));
        if rc == 0 {
            self.log(&format!("{at}: {} logged in", rule.plugin));
            Outcome::LoggedIn
        } else {
            self.log(&format!("{at}: {} failed (rc {rc}) {err}", rule.plugin));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_paths_become_absolute_for_ucode() {
        assert_eq!(posix(r"C:\a b\*.uc"), "/proc/cygdrive/c/a b/*.uc");
        assert_eq!(posix(r"\\?\D:\x"), "/proc/cygdrive/d/x");
        assert_eq!(posix("/usr/lib"), "/usr/lib");
    }

    #[test]
    fn rules_refuse_a_plugin_path() {
        assert!(parse_rules("^x ../evil").is_empty());
    }
}
