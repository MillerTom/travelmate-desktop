//! Check the connection with travelmate's own logic and run the plugin that matches the welcome page.
use regex::Regex;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use std::{env, fs, io::Write};

use crate::config::{plugin_name, Config, Uplink};
use crate::system::{os, run, run_tool, system_path, Os};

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

/// Output of a system tool.
fn out(name: &str, args: &[&str]) -> String {
    run_tool(name, args, Duration::from_secs(10)).1
}

/// Interfaces to check: Wi-Fi, plus the default route if it is a different, physical one.
fn interfaces() -> Vec<String> {
    // Windows curl cannot bind to an interface by name: check the default route only
    if os() == Os::Windows {
        return vec![String::new()];
    }
    let mut devs: Vec<String> = Vec::new();
    let after = |text: &str, key: &str| -> Option<String> {
        let mut w = text.split_whitespace();
        w.find(|x| *x == key)?;
        w.next().map(str::to_string)
    };
    let default = if os() == Os::Mac {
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

    /// Stop the network's services for a login, and start them again after it.
    fn services(&self, cfg: &Config, up: Option<&Uplink>, start: bool) {
        let mut names: Vec<&String> = up.map(|u| u.services.iter().collect()).unwrap_or_default();
        if !start {
            names.reverse();
        }
        for name in names {
            let Some(service) = cfg.services.get(name) else {
                continue;
            };
            let argv = if start { &service.up } else { &service.down };
            if let Some((program, args)) = argv.split_first() {
                let mut c = Command::new(program);
                c.args(args);
                if run(c, Duration::from_secs(30)).is_none_or(|r| r.0 != 0) {
                    self.log(&format!("service '{name}' failed"));
                }
            }
        }
    }

    /// Names of all plugins that can be chosen.
    pub fn plugins(&self) -> Vec<String> {
        let mut names: Vec<String> = [admin_dir(), self.state.clone(), self.resources.clone()]
            .iter()
            .filter_map(|d| fs::read_dir(d.join("plugins")).ok())
            .flatten()
            .filter_map(|e| {
                let name = e.ok()?.file_name().into_string().ok()?;
                name.strip_suffix(".uc").map(str::to_string)
            })
            .filter(|n| plugin_name(n))
            .collect();
        names.sort();
        names.dedup();
        names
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
            .arg(slashed(uc.join("*.so")))
            .arg("-L")
            .arg(slashed(self.resources.join("lib").join("*.uc")))
            .arg(slashed(script.to_path_buf()))
            .env("PATH", path)
            .env("TRM_DEVICE", dev)
            .env("TRM_STATE", slashed(self.state.clone()));
        c
    }

    /// The administrator's or the user's template of this name, as a path ucode reads.
    pub fn template(&self, name: &str) -> Option<String> {
        [admin_dir(), self.state.clone()]
            .iter()
            .map(|d| d.join(name))
            .find(|p| p.is_file())
            .map(|p| posix(&p.to_string_lossy()))
    }

    /// Run one of our ucode entry points, returns what it printed.
    pub fn script(&self, name: &str, vars: &[(&str, String)]) -> Option<String> {
        let mut c = self.ucode("", &self.resources.join(name));
        c.envs(vars.iter().map(|(k, v)| (k, v)));
        match run(c, Duration::from_secs(40))? {
            (0, out, _) => Some(out),
            (_, _, why) => {
                self.log(&format!("{name}: {why}"));
                None
            }
        }
    }

    /// Check every interface and log in where a welcome page is in the way.
    pub fn check(&self, cfg: &Config, up: Option<&Uplink>) -> Outcome {
        // "no answer" is reported only if no interface answered
        let mut worst = Outcome::CheckFailed;
        *self.unhandled.lock().unwrap() = None;
        for dev in interfaces() {
            let o = self.check_dev(&dev, cfg, up);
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

    fn check_dev(&self, dev: &str, cfg: &Config, up: Option<&Uplink>) -> Outcome {
        let _ = fs::create_dir_all(&self.state);
        let at = if dev.is_empty() { "default" } else { dev };
        // travelmate's own names for these two options
        let options = serde_json::json!({
            "trm_captiveurl": cfg.trm_captiveurl, "trm_useragent": cfg.trm_useragent,
        });
        let options: serde_json::Map<_, _> = options
            .as_object()
            .into_iter()
            .flatten()
            .filter(|(_, v)| v.as_str() != Some(""))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        let options = serde_json::Value::from(options).to_string();
        let mut c = self.ucode(dev, &self.resources.join("probe.uc"));
        c.env("TRM_CFG", &options);
        let probe = run(c, Duration::from_secs(40));
        let Some((0, reply, _)) = probe else {
            let why = probe.map_or("could not start ucode".into(), |p| p.2);
            self.log(&format!("{at}: check could not run: {why}"));
            return Outcome::CheckFailed;
        };
        let reply: serde_json::Value = serde_json::from_str(&reply).unwrap_or_default();
        match reply["net"].as_str() {
            Some("ok") => return Outcome::Online,
            Some("cp") if cfg.trm_captive => {}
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
        // the network's own plugin wins over the rules by address
        let chosen = up.filter(|u| !u.script.is_empty()).map(|u| Rule {
            re: Regex::new("").expect("regex"),
            plugin: u.script.clone(),
            login: Some(u.login.clone()).filter(|l| !l.is_empty()),
        });
        let Some(rule) = chosen.or_else(|| self.rules().into_iter().find(|r| r.re.is_match(url)))
        else {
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
        c.args([&user, &pass]).env("TRM_CFG", &options);
        self.services(cfg, up, false);
        let (rc, _, err) = run(c, Duration::from_secs(90)).unwrap_or((
            -1,
            String::new(),
            "could not start ucode".into(),
        ));
        self.services(cfg, up, true);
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

pub fn load_login(name: &str) -> Option<(String, String)> {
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
