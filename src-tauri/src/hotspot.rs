//! Share the connection over Wi-Fi, the travel router's access point.
use crate::system::{os, run, run_tool, Os};
use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

const CONNECTION: &str = "travelmate-hotspot";

fn powershell() -> PathBuf {
    // tests put their own on TRM_PATH
    if let Some(dir) = env::var_os("TRM_PATH") {
        return Path::new(&dir).join(format!("powershell{}", env::consts::EXE_SUFFIX));
    }
    let root = env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    Path::new(&root).join("System32/WindowsPowerShell/v1.0/powershell.exe")
}

fn windows(resources: &Path, on: bool, ssid: &str, password: &str) -> Result<(), String> {
    let mut c = Command::new(powershell());
    c.args([
        "-NoProfile",
        "-NonInteractive",
        "-ExecutionPolicy",
        "Bypass",
        "-File",
    ])
    .arg(resources.join("hotspot.ps1"))
    .env("TRM_AP", if on { "on" } else { "off" })
    .env("TRM_AP_SSID", ssid)
    .env("TRM_AP_KEY", password);
    match run(c, Duration::from_secs(90)) {
        Some((0, _, _)) => Ok(()),
        Some((_, out, err)) => Err(format!("{out}{err}").trim().to_string()),
        None => Err("could not start PowerShell".into()),
    }
}

/// Start the hotspot on `radio`, which must not be the one that brings the internet.
pub fn start(resources: &Path, radio: &str, ssid: &str, password: &str) -> Result<(), String> {
    if ssid.is_empty() || ssid.len() > 32 || ssid.starts_with('-') {
        return Err("the hotspot needs a name of at most 32 characters".into());
    }
    if !(8..=63).contains(&password.len()) {
        return Err("the hotspot needs a password of 8 to 63 characters".into());
    }
    match os() {
        Os::Linux => {
            let mut args = vec!["device", "wifi", "hotspot"];
            if !radio.is_empty() {
                args.extend(["ifname", radio]);
            }
            args.extend(["con-name", CONNECTION, "ssid", ssid, "password", password]);
            match run_tool("nmcli", &args, Duration::from_secs(60)) {
                (0, _) => Ok(()),
                (_, why) => Err(why.trim().to_string()),
            }
        }
        Os::Windows => windows(resources, true, ssid, password),
        Os::Mac => Err("macOS lets no app start Internet Sharing: use System Settings".into()),
    }
}

pub fn stop(resources: &Path) -> Result<(), String> {
    match os() {
        Os::Linux => match run_tool(
            "nmcli",
            &["connection", "down", CONNECTION],
            Duration::from_secs(30),
        ) {
            (0, _) => Ok(()),
            (_, why) => Err(why.trim().to_string()),
        },
        Os::Windows => windows(resources, false, "", ""),
        Os::Mac => Err("macOS lets no app stop Internet Sharing: use System Settings".into()),
    }
}
