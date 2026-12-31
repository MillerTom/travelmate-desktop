# Contributing

Issues and pull requests are welcome. By contributing you agree that your work is licensed GPL-3.0-or-later.

## Set up
Install [mise](https://mise.jdx.dev), then:

    mise install
    just prerequisites      # Linux system packages (Debian/Ubuntu)
    just ucode              # macOS and Linux
    just check              # what CI runs
    npm ci && npm test      # the window

On Windows, run `scripts/build-ucode-windows.sh` in an MSYS2 shell, then `cargo test` in `src-tauri/`.

## Pull requests
- Branch from `main`, keep a change focused, and add a test for behavior you change.
- CI must be green on Linux, macOS and Windows.

## Portal plugins
- All systems run travelmate's `.uc` plugins. Do not hand-edit vendored files; change them upstream and
  move the pin with `scripts/sync-plugins.sh`.
- `src-tauri/tests/e2e.rs` runs the real plugins against a fake network. Add your portal there.
- A plugin must send credentials only to the portal's own HTTPS host. Add a spoofed-host test.
