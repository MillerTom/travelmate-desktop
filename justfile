set dotenv-load := false

# Debian/Ubuntu packages the Linux build and tests need (the CI runners). AlmaLinux: see README.
linux_packages := "build-essential pkg-config cmake git curl patchelf libgtk-3-dev libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev libdbus-1-dev libssl-dev"

default:
    @just --list

# Check, and on CI install, the system packages
prerequisites:
    #!/usr/bin/env bash
    set -euo pipefail
    [[ "$(uname -s)" == "Linux" ]] && command -v dpkg-query >/dev/null || exit 0
    read -ra wanted <<<"{{ linux_packages }}"
    missing=()
    for package in "${wanted[@]}"; do
      dpkg-query -W -f '${Status}' "$package" 2>/dev/null | grep -q 'install ok installed' || missing+=("$package")
    done
    [ "${#missing[@]}" -gt 0 ] || exit 0
    if [[ -n "${CI:-}" ]] && sudo -n true 2>/dev/null; then
      sudo apt-get -o DPkg::Lock::Timeout=900 update -qq
      sudo DEBIAN_FRONTEND=noninteractive apt-get -o DPkg::Lock::Timeout=900 install -y -qq --no-install-recommends "${missing[@]}" >/dev/null
    else
      echo "install with: sudo apt-get install ${missing[*]}"; exit 1
    fi

# Build the bundled interpreter (needed before any cargo command)
ucode:
    scripts/build-ucode.sh

# Scan the whole history for secrets
secrets:
    gitleaks git --redact --no-banner .

lint: lint-scripts lint-rust

lint-scripts:
    shellcheck scripts/*.sh tests/e2e.sh packaging/enable-epel.sh packaging/macos/scripts/postinstall
    actionlint

lint-rust:
    cd src-tauri && cargo fmt --check && cargo clippy --locked --all-targets -- -D warnings

test:
    cd src-tauri && cargo build --locked
    tests/e2e.sh "{{ justfile_directory() }}/src-tauri/target/debug/travelmate-desktop"

audit:
    cd src-tauri && cargo audit

# Everything CI runs
check: secrets ucode lint test audit
