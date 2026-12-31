# Contributing

Issues and pull requests are welcome. By contributing you agree that your work is licensed GPL-3.0-or-later.

## Set up
Install [mise](https://mise.jdx.dev), then:

    mise install
    just prerequisites      # Linux system packages (Debian/Ubuntu)
    just ucode              # macOS and Linux only
    just check              # what CI runs

On Windows, `cargo test` in `src-tauri/` is enough; there is no ucode step.

## Pull requests
- Branch from `main`, keep a change focused, and add a test for behavior you change.
- CI must be green on Linux, macOS and Windows.

## Portal plugins
- macOS and Linux run travelmate's `.uc` plugins. Do not hand-edit vendored files; change them upstream and
  move the pin with `scripts/sync-plugins.sh`.
- Windows runs the Rust port in `src-tauri/src/meraki.rs`. Keep it in step with `meraki.uc`.
- A plugin must send credentials only to the portal's own HTTPS host. Add a spoofed-host test.
