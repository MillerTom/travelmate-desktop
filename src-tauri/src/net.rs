//! Address conflicts and clock checks, travelmate's router housekeeping as it applies to a laptop.
use crate::system::{os, run_tool, Os};
use std::net::Ipv4Addr;
use std::time::Duration;

/// An interface's IPv4 network.
#[derive(Clone, Debug, PartialEq)]
pub struct Subnet {
    pub name: String,
    pub addr: Ipv4Addr,
    pub mask: Ipv4Addr,
}

pub fn subnets() -> Vec<Subnet> {
    if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|i| match i.addr {
            if_addrs::IfAddr::V4(a) if !a.ip.is_loopback() && !a.ip.is_link_local() => {
                Some(Subnet {
                    name: i.name,
                    addr: a.ip,
                    mask: a.netmask,
                })
            }
            _ => None,
        })
        .collect()
}

/// Pairs of different interfaces whose networks overlap, also with different prefix lengths.
pub fn conflicts(list: &[Subnet]) -> Vec<String> {
    let mut found = Vec::new();
    for (i, a) in list.iter().enumerate() {
        for b in &list[i + 1..] {
            let mask = u32::from(a.mask) & u32::from(b.mask);
            if a.name != b.name && mask != 0 && u32::from(a.addr) & mask == u32::from(b.addr) & mask
            {
                found.push(format!(
                    "subnet conflict: {} ({}) and {} ({}) overlap",
                    a.name, a.addr, b.name, b.addr
                ));
            }
        }
    }
    found
}

/// Make sure the clock is right, as travelmate does before it sends mail. A hotel network often
/// blocks time servers until the welcome page is passed.
pub fn time_synced() -> bool {
    let limit = Duration::from_secs(15);
    match os() {
        Os::Linux => {
            let (code, out) = run_tool(
                "timedatectl",
                &["show", "-p", "NTPSynchronized", "--value"],
                limit,
            );
            code == 0 && out.trim() == "yes"
        }
        Os::Mac => run_tool("sntp", &["-t", "5", "time.apple.com"], limit).0 == 0,
        Os::Windows => run_tool("w32tm", &["/query", "/status"], limit).0 == 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn net(name: &str, addr: [u8; 4], bits: u32) -> Subnet {
        Subnet {
            name: name.into(),
            addr: addr.into(),
            mask: (u32::MAX << (32 - bits)).into(),
        }
    }

    #[test]
    fn finds_overlaps_of_any_prefix_length() {
        let list = [
            net("wlan0", [192, 168, 1, 20], 24),
            net("eth0", [192, 168, 7, 1], 16),
            net("vm", [10, 0, 0, 1], 24),
        ];
        assert_eq!(conflicts(&list).len(), 1);
        assert!(conflicts(&list[1..]).is_empty());
        // two addresses on one interface are no conflict
        let same = [net("a", [10, 0, 0, 1], 24), net("a", [10, 0, 0, 2], 24)];
        assert!(conflicts(&same).is_empty());
    }
}
