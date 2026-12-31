//! Scan and join Wi-Fi with each system's own tool.
use crate::system::{os, run_tool, Os};
use serde::Serialize;
use std::path::Path;
use std::time::Duration;

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Network {
    pub ssid: String,
    pub bssid: String,
    /// Signal strength in percent.
    pub quality: u32,
    pub open: bool,
}

/// What the Wi-Fi adapter is connected to.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Current {
    pub ssid: String,
    pub bssid: String,
    /// Signal in percent, 100 where the system does not say.
    pub quality: u32,
}

/// macOS hides network names from apps the user has not allowed to use the location.
pub fn can_scan() -> bool {
    #[cfg(target_os = "macos")]
    if native_mac() {
        return crate::macwifi::allowed();
    }
    os() != Os::Mac
}

/// The real system, not a test posing as one.
#[cfg(target_os = "macos")]
fn native_mac() -> bool {
    os() == Os::Mac && std::env::var_os("TRM_PATH").is_none()
}

fn tool(name: &str, args: &[&str]) -> (i32, String) {
    run_tool(name, args, Duration::from_secs(45))
}

/// Fields of `nmcli -t`, where ':' and '\' in values are escaped with '\'.
fn fields(line: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => out.last_mut().unwrap().extend(chars.next()),
            ':' => out.push(String::new()),
            c => out.last_mut().unwrap().push(c),
        }
    }
    out
}

/// `nmcli -t -f IN-USE,BSSID,SIGNAL,SECURITY,SSID device wifi list`
pub fn parse_nmcli(text: &str) -> (Vec<Network>, Option<Current>) {
    let mut list = Vec::new();
    let mut current = None;
    for f in text.lines().map(fields).filter(|f| f.len() == 5) {
        if f[0] == "*" {
            current = Some(Current {
                ssid: f[4].clone(),
                bssid: f[1].to_uppercase(),
                quality: f[2].parse().unwrap_or(100),
            });
        }
        list.push(Network {
            bssid: f[1].to_uppercase(),
            quality: f[2].parse().unwrap_or(0),
            open: f[3].is_empty() || f[3] == "--",
            ssid: f[4].clone(),
        });
    }
    (list, current)
}

fn value(line: &str) -> Option<(&str, &str)> {
    let (key, value) = line.split_once(" : ").or_else(|| line.split_once(": "))?;
    Some((key.trim(), value.trim()))
}

/// `netsh wlan show networks mode=bssid`. The keys SSID and BSSID are not translated, percent
/// values are recognised by their sign, an open network by an authentication of `Open`.
pub fn parse_netsh_networks(text: &str) -> Vec<Network> {
    let mut list: Vec<Network> = Vec::new();
    let (mut ssid, mut open) = (String::new(), false);
    for line in text.lines() {
        let line = line.trim();
        let (key, val) = value(line).unwrap_or((line.trim_end_matches(':').trim(), ""));
        if key.starts_with("SSID ") {
            ssid = val.to_string();
            open = false;
        } else if key.starts_with("BSSID ") {
            list.push(Network {
                ssid: ssid.clone(),
                bssid: val.to_uppercase(),
                quality: 0,
                open,
            });
        } else if val.eq_ignore_ascii_case("open") {
            open = true;
        } else if let Some(q) = val.strip_suffix('%').and_then(|v| v.parse().ok()) {
            if let Some(n) = list.last_mut() {
                n.quality = q;
            }
        }
    }
    list
}

/// `netsh wlan show interfaces`
pub fn parse_netsh_current(text: &str) -> Option<Current> {
    let find = |name: &str| {
        text.lines()
            .filter_map(value)
            .find(|(k, _)| *k == name || (name == "BSSID" && *k == "AP BSSID"))
            .map(|(_, v)| v.to_string())
    };
    let ssid = find("SSID").filter(|s| !s.is_empty())?;
    Some(Current {
        ssid,
        bssid: find("BSSID").unwrap_or_default().to_uppercase(),
        quality: text
            .lines()
            .filter_map(value)
            .find_map(|(_, v)| v.strip_suffix('%')?.parse().ok())
            .unwrap_or(100),
    })
}

/// The Wi-Fi device of `networksetup -listallhardwareports`.
pub fn mac_device(ports: &str) -> Option<String> {
    let (_, rest) = ports.split_once("Hardware Port: Wi-Fi")?;
    let (_, rest) = rest.split_once("Device:")?;
    rest.split_whitespace().next().map(str::to_string)
}

/// The Wi-Fi adapters of this system.
pub fn radios() -> Vec<String> {
    match os() {
        Os::Mac => mac_device(&tool("networksetup", &["-listallhardwareports"]).1)
            .into_iter()
            .collect(),
        Os::Linux => tool("nmcli", &["-t", "-f", "DEVICE,TYPE", "device"])
            .1
            .lines()
            .filter_map(|l| l.strip_suffix(":wifi").map(str::to_string))
            .collect(),
        Os::Windows => parse_netsh_radios(&tool("netsh", &["wlan", "show", "interfaces"]).1),
    }
}

/// The adapter names of `netsh wlan show interfaces`.
pub fn parse_netsh_radios(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(value)
        .filter(|(k, _)| *k == "Name")
        .map(|(_, v)| v.to_string())
        .collect()
}

/// travelmate's `trm_radio` and `trm_revradio`: which adapters, in which order. A radio of ""
/// means "whatever the system picks".
pub fn chosen(available: Vec<String>, wanted: &[String], reverse: bool) -> Vec<String> {
    let mut list: Vec<String> = if wanted.is_empty() {
        available
    } else {
        wanted
            .iter()
            .filter(|w| available.contains(w))
            .cloned()
            .collect()
    };
    if reverse {
        list.reverse();
    }
    // never fall back to an adapter the user did not choose
    if list.is_empty() && wanted.is_empty() {
        list.push(String::new());
    }
    list
}

/// The block of `netsh wlan show interfaces` that describes one adapter.
fn netsh_block(text: &str, radio: &str) -> String {
    if radio.is_empty() {
        return text.to_string();
    }
    let mut inside = false;
    text.lines()
        .filter(|l| {
            if let Some(("Name", v)) = value(l) {
                inside = v == radio;
            }
            inside
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Networks in range of an adapter and what it is connected to.
pub fn scan(radio: &str) -> (Vec<Network>, Option<Current>) {
    #[cfg(target_os = "macos")]
    if native_mac() && can_scan() {
        return crate::macwifi::scan();
    }
    match os() {
        Os::Linux => {
            let mut args = vec![
                "-t",
                "-f",
                "IN-USE,BSSID,SIGNAL,SECURITY,SSID",
                "device",
                "wifi",
                "list",
            ];
            if !radio.is_empty() {
                args.extend(["ifname", radio]);
            }
            parse_nmcli(&tool("nmcli", &args).1)
        }
        Os::Windows => {
            let interface = format!("interface={radio}");
            let mut args = vec!["wlan", "show", "networks", "mode=bssid"];
            if !radio.is_empty() {
                args.push(&interface);
            }
            let state = tool("netsh", &["wlan", "show", "interfaces"]).1;
            (
                parse_netsh_networks(&tool("netsh", &args).1),
                parse_netsh_current(&netsh_block(&state, radio)),
            )
        }
        Os::Mac => (Vec::new(), None),
    }
}

/// True if the adapter is connected.
pub fn connected(radio: &str) -> bool {
    match os() {
        Os::Mac => tool("ipconfig", &["getifaddr", radio]).0 == 0,
        _ => scan(radio).1.is_some(),
    }
}

fn xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// The text phones understand in a Wi-Fi QR code.
pub fn qr_text(ssid: &str, password: &str) -> String {
    let escape = |s: &str| {
        s.chars()
            .flat_map(|c| {
                let special = matches!(c, '\\' | ';' | ',' | ':' | '"');
                special.then_some('\\').into_iter().chain([c])
            })
            .collect::<String>()
    };
    let kind = if password.is_empty() { "nopass" } else { "WPA" };
    format!("WIFI:T:{kind};S:{};P:{};;", escape(ssid), escape(password))
}

/// A Windows profile for an open or WPA2 network.
pub fn windows_profile(ssid: &str, password: &str, random_mac: bool, hidden: bool) -> String {
    let name = xml(ssid);
    let security = if password.is_empty() {
        "<authEncryption><authentication>open</authentication><encryption>none</encryption><useOneX>false</useOneX></authEncryption>".to_string()
    } else {
        format!(
            "<authEncryption><authentication>WPA2PSK</authentication><encryption>AES</encryption><useOneX>false</useOneX></authEncryption><sharedKey><keyType>passPhrase</keyType><protected>false</protected><keyMaterial>{}</keyMaterial></sharedKey>",
            xml(password)
        )
    };
    format!(
        "<?xml version=\"1.0\"?><WLANProfile xmlns=\"http://www.microsoft.com/networking/WLAN/profile/v1\"><name>{name}</name><SSIDConfig><SSID><name>{name}</name></SSID><nonBroadcast>{hidden}</nonBroadcast></SSIDConfig><connectionType>ESS</connectionType><connectionMode>manual</connectionMode><MSM><security>{security}</security></MSM><MacRandomization xmlns=\"http://www.microsoft.com/networking/WLAN/profile/v3\"><enableRandomization>{random_mac}</enableRandomization></MacRandomization></WLANProfile>"
    )
}

/// What to join and how.
pub struct Join<'a> {
    pub ssid: &'a str,
    /// One access point, empty for any.
    pub bssid: &'a str,
    /// Empty uses what the system has saved (Linux, Windows) or means an open network.
    pub password: &'a str,
    pub random_mac: bool,
    pub macaddr: &'a str,
    /// The adapter, empty for the system's choice.
    pub radio: &'a str,
    pub hidden: bool,
}

pub fn join(to: &Join, scratch: &Path) -> Result<(), String> {
    let Join {
        ssid,
        bssid,
        password,
        random_mac,
        macaddr,
        radio,
        hidden,
    } = *to;
    let (code, text) = match os() {
        Os::Mac => {
            let mut args = vec!["-setairportnetwork", radio, ssid];
            if !password.is_empty() {
                args.push(password);
            }
            let (code, text) = tool("networksetup", &args);
            // networksetup exits 0 even when it fails, but then it says why
            (if text.trim().is_empty() { code } else { 1 }, text)
        }
        Os::Linux => {
            let saved =
                password.is_empty() && tool("nmcli", &["connection", "show", "id", ssid]).0 == 0;
            let mac = if !macaddr.is_empty() {
                macaddr
            } else if random_mac {
                "random"
            } else {
                ""
            };
            if !mac.is_empty() && saved {
                tool(
                    "nmcli",
                    &[
                        "connection",
                        "modify",
                        "id",
                        ssid,
                        "802-11-wireless.cloned-mac-address",
                        mac,
                    ],
                );
            }
            if saved {
                let mut args = vec!["connection", "up", "id", ssid];
                if !radio.is_empty() {
                    args.extend(["ifname", radio]);
                }
                tool("nmcli", &args)
            } else {
                let mut args = vec!["device", "wifi", "connect", ssid];
                if !password.is_empty() {
                    args.extend(["password", password]);
                }
                if !bssid.is_empty() {
                    args.extend(["bssid", bssid]);
                }
                if !radio.is_empty() {
                    args.extend(["ifname", radio]);
                }
                if hidden {
                    args.extend(["hidden", "yes"]);
                }
                tool("nmcli", &args)
            }
        }
        Os::Windows => {
            let name = format!("name={ssid}");
            let known = tool("netsh", &["wlan", "show", "profile", &name]).0 == 0;
            if !known || !password.is_empty() {
                let file = scratch.join("wlan-profile.xml");
                std::fs::write(&file, windows_profile(ssid, password, random_mac, hidden))
                    .map_err(|e| e.to_string())?;
                let added = tool(
                    "netsh",
                    &[
                        "wlan",
                        "add",
                        "profile",
                        &format!("filename={}", file.display()),
                        "user=current",
                    ],
                );
                let _ = std::fs::remove_file(&file);
                if added.0 != 0 {
                    return Err(added.1.trim().to_string());
                }
            }
            let interface = format!("interface={radio}");
            let mut args = vec!["wlan", "connect", name.as_str()];
            if !radio.is_empty() {
                args.push(&interface);
            }
            tool("netsh", &args)
        }
    };
    if code == 0 {
        Ok(())
    } else {
        Err(text.trim().to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_nmcli() {
        let (list, cur) = parse_nmcli(
            "*:aa\\:bb\\:cc\\:00\\:11\\:22:81::Hotel\\: Lobby\n :aa\\:bb\\:cc\\:00\\:11\\:23:40:WPA2:Home\n",
        );
        assert_eq!(list.len(), 2);
        assert!(list[0].open && !list[1].open);
        assert_eq!(cur.unwrap().ssid, "Hotel: Lobby");
        assert_eq!(list[0].bssid, "AA:BB:CC:00:11:22");
    }

    #[test]
    fn reads_netsh() {
        let text = "SSID 1 : Hotel\n    Network type : Infrastructure\n    Authentication : Open\n    BSSID 1 : aa:bb:cc:00:11:22\n         Signal : 77%\nSSID 2 : Home\n    Authentication : WPA2-Personal\n    BSSID 1 : aa:bb:cc:00:11:23\n         Signal : 30%\n";
        let list = parse_netsh_networks(text);
        assert_eq!((list[0].quality, list[0].open), (77, true));
        assert_eq!((list[1].quality, list[1].open), (30, false));
        let cur = parse_netsh_current("    SSID : Hotel\n    AP BSSID : aa:bb:cc:00:11:22\n");
        assert_eq!(cur.unwrap().bssid, "AA:BB:CC:00:11:22");
    }

    #[test]
    fn qr_text_escapes() {
        assert_eq!(qr_text("a;b", "p:w"), r"WIFI:T:WPA;S:a\;b;P:p\:w;;");
        assert_eq!(qr_text("open", ""), "WIFI:T:nopass;S:open;P:;;");
    }

    #[test]
    fn chooses_radios() {
        let have = || vec!["wlan0".to_string(), "wlan1".to_string()];
        assert_eq!(chosen(have(), &[], true), ["wlan1", "wlan0"]);
        assert_eq!(chosen(have(), &["wlan1".into()], false), ["wlan1"]);
        assert!(chosen(have(), &["gone".into()], false).is_empty());
        assert_eq!(chosen(Vec::new(), &[], false), [""]);
    }

    #[test]
    fn a_profile_cannot_be_broken_out_of() {
        let p = windows_profile("<a&b>", "\"pw\"", true, false);
        assert!(p.contains("&lt;a&amp;b&gt;") && p.contains("&quot;pw&quot;"));
    }
}
