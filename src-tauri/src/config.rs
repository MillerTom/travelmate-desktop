//! Settings and saved networks, named like travelmate's options. Stored as `config.json`.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;
use std::{fs, io};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Config {
    /// Let the app choose and join Wi-Fi networks.
    pub trm_enabled: bool,
    /// Handle welcome pages.
    pub trm_captive: bool,
    /// Count "no internet" after joining as a failed attempt.
    pub trm_netcheck: bool,
    /// Switch to a higher priority network while connected.
    pub trm_proactive: bool,
    /// Save and join open networks.
    pub trm_autoadd: bool,
    pub trm_maxautoadd: u32,
    pub trm_ssidfilter: Vec<String>,
    /// Skip access points with a locally administered address.
    pub trm_eviltwin: bool,
    /// Random MAC address for each connection (Linux only).
    pub trm_randomize: bool,
    pub trm_minquality: u32,
    /// Attempts before a network is disabled, 0 for no limit.
    pub trm_maxretry: u32,
    /// Seconds to wait for a connection.
    pub trm_maxwait: u32,
    /// Seconds between runs.
    pub trm_timeout: u32,
    /// Seconds to let a changed network settle before a run.
    pub trm_triggerdelay: u32,
    /// Wi-Fi adapters to use, in this order. Empty for all.
    pub trm_radio: Vec<String>,
    /// Use the adapters in reverse order.
    pub trm_revradio: bool,
    /// VPN given to networks added by autoadd.
    pub trm_stdvpniface: String,
    pub trm_mailsender: String,
    /// Subject, `<sta>` stands for the network.
    pub trm_mailtopic: String,
    pub trm_captiveurl: String,
    pub trm_useragent: String,
    /// Bring up a network's VPN after it is online.
    pub trm_vpn: bool,
    /// Log what the selection considers.
    pub trm_debug: bool,
    /// Send e-mail with msmtp after a successful connect.
    pub trm_mail: bool,
    pub trm_mailreceiver: String,
    pub trm_mailprofile: String,
    /// Desktop notifications.
    pub notify: bool,
    /// Name of the hotspot; its password is the saved login `wifi:<name>`.
    pub ap_ssid: String,
    /// Wi-Fi adapter for the hotspot, empty for the system's choice.
    pub ap_radio: String,
    /// Networks in order of priority.
    pub uplinks: Vec<Uplink>,
    /// Programs that get in the way of a welcome page: stopped for the login, started again after.
    pub services: BTreeMap<String, Service>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Uplink {
    pub ssid: String,
    /// Pin one access point, empty for any.
    pub bssid: String,
    pub enabled: bool,
    /// Login plugin for this network's welcome page, empty to decide by the page's address.
    pub script: String,
    /// Name of the saved login handed to the plugin.
    pub login: String,
    /// Name of a VPN connection the system knows.
    pub vpn: String,
    /// Use this MAC address on this network (Linux only).
    pub macaddr: String,
    pub services: Vec<String>,
    /// Enable again after this many cycles if the retry limit disabled it, 0 never.
    pub revive: u32,
    /// The network does not broadcast its name (Linux and Windows).
    pub hidden: bool,
    /// Added by autoadd.
    pub auto: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct Service {
    /// Program and arguments.
    pub down: Vec<String>,
    pub up: Vec<String>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            trm_enabled: false,
            trm_captive: true,
            trm_netcheck: false,
            trm_proactive: false,
            trm_autoadd: false,
            trm_maxautoadd: 5,
            trm_ssidfilter: Vec::new(),
            trm_eviltwin: false,
            trm_randomize: false,
            trm_minquality: 35,
            trm_maxretry: 3,
            trm_maxwait: 30,
            trm_timeout: 120,
            trm_triggerdelay: 0,
            trm_radio: Vec::new(),
            trm_revradio: false,
            trm_stdvpniface: String::new(),
            trm_mailsender: "no-reply@travelmate".into(),
            trm_mailtopic: "travelmate connection to '<sta>'".into(),
            trm_captiveurl: String::new(),
            trm_useragent: String::new(),
            trm_vpn: false,
            trm_debug: false,
            trm_mail: false,
            trm_mailreceiver: String::new(),
            trm_mailprofile: "trm_notify".into(),
            notify: true,
            ap_ssid: String::new(),
            ap_radio: String::new(),
            uplinks: Vec::new(),
            services: BTreeMap::new(),
        }
    }
}

impl Default for Uplink {
    fn default() -> Self {
        Uplink {
            ssid: String::new(),
            bssid: String::new(),
            enabled: true,
            script: String::new(),
            login: String::new(),
            vpn: String::new(),
            macaddr: String::new(),
            services: Vec::new(),
            revive: 0,
            hidden: false,
            auto: false,
        }
    }
}

/// A plugin name is a file name, never a path.
pub fn plugin_name(name: &str) -> bool {
    !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

impl Config {
    /// A missing file means defaults, a broken one is an error so it is never overwritten.
    pub fn load(dir: &Path) -> Result<Config, String> {
        match fs::read_to_string(dir.join("config.json")) {
            Ok(text) => serde_json::from_str::<Config>(&text)
                .map_err(|e| format!("config.json: {e}"))
                .and_then(Config::checked),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Config::default()),
            Err(e) => Err(format!("config.json: {e}")),
        }
    }

    pub fn checked(self) -> Result<Config, String> {
        for u in &self.uplinks {
            if u.ssid.is_empty() || u.ssid.len() > 32 || u.ssid.chars().any(char::is_control) {
                return Err(format!("not a network name: {:?}", u.ssid));
            }
            if !u.script.is_empty() && !plugin_name(&u.script) {
                return Err(format!("not a plugin name: {}", u.script));
            }
            let mac = |m: &str| {
                m.len() == 17
                    && m.split(':')
                        .all(|p| p.len() == 2 && u8::from_str_radix(p, 16).is_ok())
            };
            if !u.macaddr.is_empty() && !mac(&u.macaddr) {
                return Err(format!("not a MAC address: {}", u.macaddr));
            }
            // these end up as arguments of system tools
            if u.vpn.starts_with('-') || u.ssid.starts_with('-') {
                return Err("names must not start with '-'".into());
            }
        }
        if self.trm_radio.iter().any(|r| r.starts_with('-')) {
            return Err("names must not start with '-'".into());
        }
        for header in [&self.trm_mailsender, &self.trm_mailtopic] {
            if header.contains(['\r', '\n']) {
                return Err("mail settings must be one line".into());
            }
        }
        if !self.trm_captiveurl.is_empty() && !self.trm_captiveurl.starts_with("http") {
            return Err("trm_captiveurl must be an http(s) address".into());
        }
        Ok(self)
    }

    pub fn save(&self, dir: &Path) -> Result<(), String> {
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        fs::create_dir_all(dir)
            .and_then(|_| fs::write(dir.join("config.json.new"), text))
            .and_then(|_| fs::rename(dir.join("config.json.new"), dir.join("config.json")))
            .map_err(|e| e.to_string())
    }
}
