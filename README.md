# Travelmate Desktop

[![CI](https://github.com/MillerTom/travelmate-desktop/actions/workflows/ci.yml/badge.svg)](https://github.com/MillerTom/travelmate-desktop/actions/workflows/ci.yml)
[![License: GPL v3+](https://img.shields.io/badge/license-GPL--3.0--or--later-blue.svg)](LICENSE)

A tray app that brings OpenWrt's [travelmate](https://github.com/openwrt/packages/tree/master/net/travelmate) to
laptops: it joins your Wi-Fi networks in order of priority and gets you past welcome pages (captive portals), on
macOS, Linux and Windows. It runs travelmate's own `ucode` login plugins and selection logic.
It is an independent project, not affiliated with OpenWrt, travelmate or Cisco Meraki.

It runs when the network changes, every 2 minutes, and on **Connect now**. It leaves Wi-Fi to your system until you
switch on **Manage Wi-Fi**.

> **It accepts a venue's terms of use for you.** Make sure you, and your organization, are happy with that.

## Portals

Every system runs travelmate's own `ucode` plugins.

| Plugin | Portal | Tried on a real portal |
|---|---|---|
| `meraki` | Cisco Meraki click-through | yes, on macOS |
| `generic-click` | any page that only wants "accept"; you choose it per host in the window | no |
| `telekom`, `vodafone` | Telekom and Vodafone hotspots (saved login) | no |
| `wifibahn` | WIFIonICE / wifi.bahn.de | no |
| `generic-user-pass` | template for your own plugin | no |

Your own plugins go in the app's data folder under `plugins/`, with rules in `portals.conf` next to it.

## Router features
| travelmate feature | Linux | Windows | macOS |
|---|---|---|---|
| Saved networks in priority order, pinned access point | yes | yes (no pinning) | order only |
| Scan, minimum signal, give up weak links, switch to higher priority | yes | yes | no: macOS hides network names |
| Add open networks by itself, name filter, evil-twin skip | yes | yes | after allowing location |
| Retry limit, revival | yes | yes | yes |
| Random or set MAC address | yes | random only | no: managed by macOS |
| Login plugin and saved login per network | yes | yes | yes |
| VPN after login (`nmcli`, `rasdial`, `scutil`) | yes | yes | yes |
| Stop services for the login | yes | yes | yes |
| E-mail through `msmtp`, desktop notifications | yes | notifications | yes |
| Choose Wi-Fi adapters and their order | yes | yes | one adapter |
| Hidden networks | yes | yes | if saved by macOS |
| Run interval and delay after a network change | yes | yes | yes |
| Warning when networks overlap (subnet conflict) | yes | yes | yes |
| Clock check before e-mail (`timedatectl`, `w32tm`, `sntp`) | yes | yes | yes |
| QR code to pass a saved network to a phone | yes | yes | yes |
| Share the connection as a hotspot (needs a second adapter on Linux) | yes | yes | use System Settings |
| travelmate's ucode mail template (`mail.template`) | yes | yes | yes |
| Status, scan and connect on the command line | yes | yes | status, connect |

On macOS, scanning and everything that depends on it work after you allow the location prompt, which is how
macOS gates network names. macOS offers no supported way for an app to start Internet Sharing.

Wi-Fi control is tested against fake system tools on all three systems, **not yet on real Linux or Windows
hardware**. On Windows, parsing `netsh` output in other languages than English is untested. On macOS, save a
secured network's password in the app, the system does not hand its own to other programs.

## Install
Download from [Releases](https://github.com/MillerTom/travelmate-desktop/releases) and compare with `SHA256SUMS`.
The installers are **not code-signed**, so macOS and Windows will warn you.

- **macOS 12+** (Intel and Apple silicon): the `.pkg`. It also starts the app at login.
- **Debian/Ubuntu:** `sudo apt install ./<file>.deb`
- **AlmaLinux 10:** run `packaging/enable-epel.sh`, then `sudo dnf install ./<file>.rpm`
- **Windows 10/11:** the `-setup.exe`. It does not start the app at login.

On Linux and Windows, add `travelmate-desktop --background` to your autostart if you want that.
The Windows app checks the default route only.

## Configure
The window covers everything. Settings are `config.json` in the app's data folder, with travelmate's `trm_*` names.
Passwords are kept in the system keychain, never in that file.

`portals.conf` maps a welcome page address to a plugin. An administrator file replaces the built-in and your own:
`/etc/travelmate-desktop/portals.conf`, or `%ProgramData%\travelmate-desktop\portals.conf` on Windows.

Command line: `--check` (get online), `--connect` (one full cycle), `--scan`, `--status`, `--hotspot-on`, `--hotspot-off`.
Exit codes: 0 online or logged in, 1 no plugin, 2 plugin failed, 3 no answer, 4 broken configuration.

## Build and contribute
    scripts/build-ucode.sh                       # macOS and Linux
    scripts/build-ucode-windows.sh               # Windows, in an MSYS2 shell
    npx @tauri-apps/cli@2 build

See [CONTRIBUTING.md](CONTRIBUTING.md), [SECURITY.md](SECURITY.md) and [THIRD_PARTY.md](THIRD_PARTY.md).

## License
GPL-3.0-or-later ([LICENSE](LICENSE)).
