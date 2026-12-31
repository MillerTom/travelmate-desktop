# Travelmate Desktop

[![CI](https://github.com/MillerTom/travelmate-desktop/actions/workflows/ci.yml/badge.svg)](https://github.com/MillerTom/travelmate-desktop/actions/workflows/ci.yml)
[![License: GPL v3+](https://img.shields.io/badge/license-GPL--3.0--or--later-blue.svg)](LICENSE)

A tray app that gets you past Wi-Fi welcome pages (captive portals) on macOS, Linux and Windows. It brings the
login plugins of OpenWrt's [travelmate](https://github.com/openwrt/packages/tree/master/net/travelmate) to the desktop.
It is an independent project, not affiliated with OpenWrt, travelmate or Cisco Meraki.

It checks when the network changes, every 2 minutes, and on **Connect now**. It does not manage Wi-Fi: your system still joins networks.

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
`portals.conf` maps a welcome page address to a plugin. An administrator file replaces the built-in one:
`/etc/travelmate-desktop/portals.conf`, or `%ProgramData%\travelmate-desktop\portals.conf` on Windows.

`travelmate-desktop --check` runs one check: exit 0 online or logged in, 1 no plugin, 2 plugin failed, 3 no answer.

## Build and contribute
    scripts/build-ucode.sh                       # macOS and Linux
    scripts/build-ucode-windows.sh               # Windows, in an MSYS2 shell
    npx @tauri-apps/cli@2 build

See [CONTRIBUTING.md](CONTRIBUTING.md), [SECURITY.md](SECURITY.md) and [THIRD_PARTY.md](THIRD_PARTY.md).

## License
GPL-3.0-or-later ([LICENSE](LICENSE)).
