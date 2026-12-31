//! Scanning on macOS with CoreWLAN. Network names are only given to an app the user has allowed
//! to use the location, without that everything falls back to trying saved networks in order.
use crate::wifi::{Current, Network};
use objc2_core_location::{CLAuthorizationStatus, CLLocationManager};
use objc2_core_wlan::{CWSecurity, CWWiFiClient};

/// True once the user has allowed location access.
pub fn allowed() -> bool {
    let manager = unsafe { CLLocationManager::new() };
    let status = unsafe { manager.authorizationStatus() };
    status == CLAuthorizationStatus::AuthorizedAlways
        || status == CLAuthorizationStatus::AuthorizedWhenInUse
}

/// Show the system's question, once. Must run on the main thread.
pub fn ask() {
    let manager = unsafe { CLLocationManager::new() };
    if unsafe { manager.authorizationStatus() } == CLAuthorizationStatus::NotDetermined {
        unsafe { manager.requestWhenInUseAuthorization() };
        // the question disappears if the manager is dropped
        std::mem::forget(manager);
    }
}

/// Percent from dBm, as travelmate's scan does.
pub fn percent(rssi: isize) -> u32 {
    (2 * (rssi + 100)).clamp(0, 100) as u32
}

pub fn scan() -> (Vec<Network>, Option<Current>) {
    let client = unsafe { CWWiFiClient::sharedWiFiClient() };
    let Some(interface) = (unsafe { client.interface() }) else {
        return (Vec::new(), None);
    };
    let current = unsafe { interface.ssid() }.map(|ssid| Current {
        ssid: ssid.to_string(),
        bssid: unsafe { interface.bssid() }
            .map(|b| b.to_string().to_uppercase())
            .unwrap_or_default(),
        quality: percent(unsafe { interface.rssiValue() }),
    });
    let found = unsafe { interface.scanForNetworksWithName_error(None) };
    let list = found
        .map(|set| {
            set.iter()
                .filter_map(|n| {
                    Some(Network {
                        ssid: unsafe { n.ssid() }?.to_string(),
                        bssid: unsafe { n.bssid() }
                            .map(|b| b.to_string().to_uppercase())
                            .unwrap_or_default(),
                        quality: percent(unsafe { n.rssiValue() }),
                        open: unsafe { n.supportsSecurity(CWSecurity::None) },
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    (list, current)
}
