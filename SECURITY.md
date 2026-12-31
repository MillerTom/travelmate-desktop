# Security

Report vulnerabilities privately with
[GitHub's private reporting](https://github.com/MillerTom/travelmate-desktop/security/advisories/new).
Do not open a public issue.

This app accepts captive-portal terms for its user and can send saved hotspot logins. Plugins must only send
credentials to the hotspot's own HTTPS host, and `src-tauri/tests/e2e.rs` has a spoofed-host case for this.
Never commit credentials, signing keys or certificates. gitleaks runs before each commit and in CI.
