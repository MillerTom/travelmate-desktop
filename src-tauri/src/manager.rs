//! One cycle of travelmate: keep or join a network in order of priority, then get online.
use crate::config::{Config, Uplink};
use crate::engine::{load_login, Engine, Outcome};
use crate::net;
use crate::system::{os, run_tool, system_path, Os};
use crate::wifi::{self, Current, Network};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::process::Command;
use std::time::{Duration, Instant};
use std::{env, fs, thread};

/// Kept between cycles in `runtime.json`.
#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Runtime {
    /// Failed attempts per network.
    failures: BTreeMap<String, u32>,
    /// Cycles a disabled network has waited for its revival.
    waiting: BTreeMap<String, u32>,
    /// The network we joined last: macOS will not tell its name.
    pub joined: String,
    vpn: String,
}

impl Runtime {
    pub fn load(engine: &Engine) -> Runtime {
        fs::read_to_string(engine.state.join("runtime.json"))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    fn save(&self, engine: &Engine) {
        let _ = fs::create_dir_all(&engine.state);
        if let Ok(text) = serde_json::to_string(self) {
            let _ = fs::write(engine.state.join("runtime.json"), text);
        }
    }

    pub fn forget(engine: &Engine, ssid: &str) {
        let mut rt = Runtime::load(engine);
        rt.failures.remove(ssid);
        rt.waiting.remove(ssid);
        rt.save(engine);
    }
}

#[derive(Deserialize)]
struct Step {
    op: String,
    #[serde(default)]
    section: String,
    #[serde(default)]
    essid: String,
    #[serde(default)]
    msg: String,
    #[serde(default)]
    class: String,
}

/// Ask travelmate's `select.uc` what to do with this scan.
fn plan(
    engine: &Engine,
    cfg: &Config,
    results: &[Network],
    current: Option<&Current>,
) -> Vec<Step> {
    let input = serde_json::json!({
        "radio": "wifi",
        "current": current.map(|c| serde_json::json!({
            "radio": "wifi", "essid": c.ssid,
            "bssid": cfg.uplinks.iter().find(|u| u.ssid == c.ssid).map_or("", |u| if u.bssid.is_empty() { "" } else { c.bssid.as_str() }),
        })),
        "cfg": {
            "minquality": cfg.trm_minquality, "eviltwin": cfg.trm_eviltwin, "autoadd": cfg.trm_autoadd,
            "maxautoadd": cfg.trm_maxautoadd, "ssidfilter": cfg.trm_ssidfilter,
            "autoaddcnt": cfg.uplinks.iter().filter(|u| u.auto).count(),
        },
        "uplinks": cfg.uplinks,
        "results": results.iter().map(|n| serde_json::json!({
            "ssid": n.ssid, "bssid": n.bssid, "quality": n.quality, "open": n.open,
        })).collect::<Vec<_>>(),
    });
    engine
        .script("plan.uc", &[("TRM_PLAN", input.to_string())])
        .and_then(|out| serde_json::from_str(&out).ok())
        .unwrap_or_default()
}

/// Join an uplink and get online through it.
fn attempt(
    engine: &Engine,
    cfg: &Config,
    rt: &mut Runtime,
    up: &Uplink,
    radio: &str,
) -> Option<Outcome> {
    engine.log(&format!("joining '{}'", up.ssid));
    let password = load_login(&format!("wifi:{}", up.ssid))
        .map(|l| l.1)
        .unwrap_or_default();
    let request = wifi::Join {
        ssid: &up.ssid,
        bssid: &up.bssid,
        password: &password,
        random_mac: cfg.trm_randomize,
        macaddr: &up.macaddr,
        radio,
        hidden: up.hidden,
    };
    if let Err(why) = wifi::join(&request, &engine.state) {
        engine.log(&format!("could not join '{}': {why}", up.ssid));
        return None;
    }
    let start = Instant::now();
    while !wifi::connected(radio) {
        if start.elapsed() > Duration::from_secs(cfg.trm_maxwait.into()) {
            engine.log(&format!("no connection to '{}'", up.ssid));
            return None;
        }
        thread::sleep(Duration::from_secs(1));
    }
    rt.joined = up.ssid.clone();
    rt.vpn.clear();
    let outcome = engine.check(cfg, Some(up));
    let failed =
        outcome == Outcome::Failed || (cfg.trm_netcheck && outcome == Outcome::CheckFailed);
    (!failed).then_some(outcome)
}

fn count_failure(engine: &Engine, cfg: &mut Config, rt: &mut Runtime, ssid: &str) {
    let n = rt.failures.entry(ssid.to_string()).or_default();
    *n += 1;
    if cfg.trm_maxretry > 0 && *n >= cfg.trm_maxretry {
        if let Some(u) = cfg.uplinks.iter_mut().find(|u| u.ssid == ssid) {
            u.enabled = false;
            engine.log(&format!("'{ssid}' has been disabled after {n} attempts"));
        }
        rt.failures.remove(ssid);
    }
}

fn revive(engine: &Engine, cfg: &mut Config, rt: &mut Runtime) {
    for u in cfg
        .uplinks
        .iter_mut()
        .filter(|u| !u.enabled && u.revive > 0)
    {
        // as on the router, at least 10 cycles
        let waited = rt.waiting.entry(u.ssid.clone()).or_default();
        *waited += 1;
        if *waited >= u.revive.max(10) {
            u.enabled = true;
            rt.waiting.remove(&u.ssid);
            engine.log(&format!("'{}' enabled again", u.ssid));
        }
    }
}

/// Without a scan (macOS) try the enabled networks in order, each fails fast if out of range.
fn without_scan(cfg: &Config) -> Vec<Step> {
    cfg.uplinks
        .iter()
        .filter(|u| u.enabled)
        .flat_map(|u| {
            ["sta", "try"].map(|op| Step {
                op: op.into(),
                section: String::new(),
                essid: u.ssid.clone(),
                msg: String::new(),
                class: String::new(),
            })
        })
        .collect()
}

/// Bring up the VPN of the current network once it is online.
fn vpn(engine: &Engine, cfg: &Config, rt: &mut Runtime, up: &Uplink) {
    // started again every run, so a dropped tunnel comes back; only a change is logged
    if !cfg.trm_vpn || up.vpn.is_empty() {
        return;
    }
    let limit = Duration::from_secs(60);
    let (code, text) = match os() {
        Os::Linux => run_tool("nmcli", &["connection", "up", "id", &up.vpn], limit),
        Os::Mac => run_tool("scutil", &["--nc", "start", &up.vpn], limit),
        Os::Windows => run_tool("rasdial", &[&up.vpn], limit),
    };
    if code != 0 {
        engine.log(&format!("vpn '{}' failed: {}", up.vpn, text.trim()));
        rt.vpn.clear();
    } else if rt.vpn != up.vpn {
        engine.log(&format!("vpn '{}' started", up.vpn));
        rt.vpn = up.vpn.clone();
    }
}

fn mail(engine: &Engine, cfg: &Config, ssid: &str) {
    let to = &cfg.trm_mailreceiver;
    if !cfg.trm_mail || to.is_empty() || to.starts_with('-') || to.contains(['\r', '\n']) {
        return;
    }
    if !net::time_synced() {
        engine.log("the clock is not synchronised, the e-mail may carry a wrong time");
    }
    let body = engine.state.join("mail.txt");
    let ssid = ssid.replace(['\r', '\n'], " ");
    let log = engine.tail(10).join("\n");
    // travelmate's mail template, if there is one, with the variables the router gives it
    let rendered = engine.template("mail.template").and_then(|template| {
        let vars = serde_json::json!({
            "banner": concat!("Travelmate Desktop ", env!("CARGO_PKG_VERSION")),
            "board": { "system": env::consts::OS, "model": env::consts::ARCH },
            "status": log,
            "station_id": ssid,
        });
        engine.script(
            "mail.uc",
            &[("TRM_TEMPLATE", template), ("TRM_MAIL", vars.to_string())],
        )
    });
    let content = rendered.unwrap_or(log);
    let kind = if content.trim_start().starts_with('<') {
        "text/html"
    } else {
        "text/plain"
    };
    let text = format!(
        "From: {}\r\nTo: {to}\r\nSubject: {}\r\nContent-Type: {kind}; charset=utf-8\r\n\r\n{}\r\n",
        cfg.trm_mailsender,
        cfg.trm_mailtopic.replace("<sta>", &ssid),
        content.replace('\n', "\r\n")
    );
    if fs::write(&body, text).is_err() {
        return;
    }
    let Ok(input) = fs::File::open(&body) else {
        return;
    };
    let msmtp = env::split_paths(&system_path())
        .map(|d| d.join(format!("msmtp{}", env::consts::EXE_SUFFIX)))
        .find(|p| p.is_file());
    let sent = msmtp.is_some_and(|m| {
        Command::new(m)
            .args(["-a", &cfg.trm_mailprofile, to])
            .stdin(input)
            .status()
            .is_ok_and(|s| s.success())
    });
    if !sent {
        engine.log("could not send e-mail, is msmtp set up?");
    }
    let _ = fs::remove_file(&body);
}

/// Keep or join a network with one adapter. Returns the check's result and the network if it
/// joined one or decided to keep what it has.
fn run_radio(
    engine: &Engine,
    cfg: &mut Config,
    rt: &mut Runtime,
    radio: &str,
) -> Option<(Option<Outcome>, String)> {
    let (results, current) = wifi::scan(radio);
    let associated = if wifi::can_scan() {
        current
    } else {
        wifi::connected(radio).then(|| Current {
            ssid: rt.joined.clone(),
            bssid: String::new(),
            quality: 100,
        })
    };
    // as on the router, a connection that got too weak is given up for a better one
    let associated = associated.filter(|c| {
        let weak = c.quality < cfg.trm_minquality;
        if weak {
            engine.log(&format!(
                "signal of '{}' is too weak ({}%)",
                c.ssid, c.quality
            ));
        }
        !weak
    });
    let keep = associated.as_ref().map(|c| (None, c.ssid.clone()));
    // keep a working connection unless a higher priority network should replace it
    if associated.is_some() && !(cfg.trm_proactive && wifi::can_scan()) {
        return keep;
    }
    let steps = if wifi::can_scan() {
        plan(engine, cfg, &results, associated.as_ref())
    } else {
        without_scan(cfg)
    };
    let mut ssid = String::new();
    for step in steps {
        match step.op.as_str() {
            "log" if step.class == "info" || cfg.trm_debug => engine.log(&step.msg),
            "sta" => {
                ssid = if step.essid.is_empty() {
                    step.section
                } else {
                    step.essid
                }
            }
            "add" => {
                ssid = step.essid.clone();
                engine.log(&format!("added open network '{ssid}'"));
                cfg.uplinks.push(Uplink {
                    ssid: step.essid,
                    vpn: cfg.trm_stdvpniface.clone(),
                    auto: true,
                    ..Uplink::default()
                });
            }
            "keep" => return keep,
            "try" => {
                let Some(up) = cfg.uplinks.iter().find(|u| u.ssid == ssid).cloned() else {
                    continue;
                };
                match attempt(engine, cfg, rt, &up, radio) {
                    Some(outcome) => {
                        rt.failures.remove(&up.ssid);
                        return Some((Some(outcome), up.ssid));
                    }
                    None => count_failure(engine, cfg, rt, &up.ssid),
                }
            }
            _ => {}
        }
    }
    keep
}

/// One run. Returns the result of the online check.
pub fn cycle(engine: &Engine) -> Outcome {
    let mut cfg = match Config::load(&engine.state) {
        Ok(c) => c,
        Err(why) => {
            engine.log(&why);
            Config::default()
        }
    };
    let before = cfg.clone();
    let mut rt = Runtime::load(engine);
    let mut result = None;
    let mut used = String::new();
    let mut joined_now = false;

    let radios = wifi::chosen(wifi::radios(), &cfg.trm_radio, cfg.trm_revradio);
    if cfg.trm_enabled {
        revive(engine, &mut cfg, &mut rt);
        // travelmate walks the radios in order and stops at the first uplink that works
        for radio in &radios {
            if let Some((outcome, ssid)) = run_radio(engine, &mut cfg, &mut rt, radio) {
                joined_now = outcome.is_some();
                (result, used) = (outcome, ssid);
                break;
            }
        }
    }

    // which network are we on, as far as the system tells
    let on = if used.is_empty() {
        match radios.iter().find_map(|r| wifi::scan(r).1) {
            Some(c) => c.ssid,
            // only while we manage Wi-Fi is the remembered name likely to be right
            None if cfg.trm_enabled
                && !wifi::can_scan()
                && radios.iter().any(|r| wifi::connected(r)) =>
            {
                rt.joined.clone()
            }
            None => String::new(),
        }
    } else {
        used.clone()
    };
    for warning in net::conflicts(&net::subnets()) {
        // say it once, not every run
        if !engine.tail(50).iter().any(|l| l.ends_with(&warning)) {
            engine.log(&warning);
        }
    }
    let up = cfg.uplinks.iter().find(|u| u.ssid == on).cloned();
    let outcome = result.unwrap_or_else(|| engine.check(&cfg, up.as_ref()));
    if let Some(up) = &up {
        if matches!(outcome, Outcome::Online | Outcome::LoggedIn) {
            vpn(engine, &cfg, &mut rt, up);
        }
    }
    // mail only after a new connection, not for one that was kept
    if joined_now {
        mail(engine, &cfg, &used);
    }
    // only what this run changed: never overwrite edits made meanwhile with a stale copy
    if cfg != before {
        let added: Vec<Uplink> = cfg.uplinks[before.uplinks.len()..].to_vec();
        let mut latest = Config::load(&engine.state).unwrap_or_else(|_| before.clone());
        for new in &cfg.uplinks {
            let was = before.uplinks.iter().find(|u| u.ssid == new.ssid);
            if was.is_some_and(|w| w.enabled != new.enabled) {
                if let Some(u) = latest.uplinks.iter_mut().find(|u| u.ssid == new.ssid) {
                    u.enabled = new.enabled;
                }
            }
        }
        latest.uplinks.extend(added);
        if let Err(why) = latest.save(&engine.state) {
            engine.log(&why);
        }
    }
    rt.save(engine);
    outcome
}
