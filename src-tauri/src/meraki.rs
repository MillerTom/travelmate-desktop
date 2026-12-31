//! Port of travelmate's `meraki.uc` for Windows, where ucode does not build.
//! Keep the two in step when `scripts/sync-plugins.sh` moves the pinned commit.
use regex::Regex;

/// Result codes of the ucode plugin.
pub const LOGGED_IN: i32 = 0;
pub const NOT_MERAKI: i32 = 1;
pub const REFUSED: i32 = 2;
pub const FAILED: i32 = 255;

pub struct Request<'a> {
    pub url: &'a str,
    pub follow: bool,
    pub write_out: Option<&'a str>,
    pub args: Vec<String>,
}

/// `fetch` returns the reply body, or None if curl failed.
pub fn login(
    probe_url: &str,
    jar: &str,
    null: &str,
    mut fetch: impl FnMut(Request) -> Option<String>,
) -> i32 {
    let mut probe = || {
        fetch(Request {
            url: probe_url,
            follow: false,
            write_out: Some("%{response_code} %{redirect_url}"),
            args: vec!["--output".into(), null.into()],
        })
        .map(|body| {
            let body = body.trim();
            let (code, url) = body.split_once(' ').unwrap_or((body, ""));
            (code.to_string(), url.trim().to_string())
        })
    };
    let splash = probe().map(|p| p.1).unwrap_or_default();
    let base_re = r"(?i)^https://([a-z0-9-]+\.)*network-auth\.com/splash/[^/?#]+/";
    let Some(base) = Regex::new(base_re).expect("regex").find(&splash) else {
        return NOT_MERAKI;
    };
    let base = base.as_str().to_lowercase();

    let page = fetch(Request {
        url: &splash,
        follow: true,
        write_out: None,
        args: vec!["--cookie-jar".into(), jar.into()],
    });
    let grant = page.as_deref().and_then(grant_url);
    // only a grant url of the same splash page, not one of a spoofed hotspot
    let Some(grant) = grant.filter(|g| g.to_lowercase().starts_with(&format!("{base}grant?")))
    else {
        let _ = std::fs::remove_file(jar);
        return REFUSED;
    };
    let granted = fetch(Request {
        url: &grant,
        follow: true,
        write_out: None,
        args: ["--cookie", jar, "--cookie-jar", jar, "--output", null]
            .map(String::from)
            .to_vec(),
    });
    let _ = std::fs::remove_file(jar);
    if granted.is_none() {
        return FAILED;
    }
    // success only if the probe is no longer redirected
    let mut probe = |url: &str| {
        fetch(Request {
            url,
            follow: false,
            write_out: Some("%{response_code} %{redirect_url}"),
            args: vec!["--output".into(), null.into()],
        })
    };
    match probe(probe_url) {
        Some(body) => {
            let body = body.trim();
            if body.len() == 3 && body.starts_with('2') {
                LOGGED_IN
            } else {
                FAILED
            }
        }
        None => FAILED,
    }
}

/// The 'continue' link of the splash page, html decoded.
fn grant_url(page: &str) -> Option<String> {
    let link = Regex::new(r#"(?i)href="([^"]*/grant\?[^"]*)""#).expect("regex");
    let raw = link.captures(page)?.get(1)?.as_str();
    let entity = Regex::new(r"(?i)&(#x([0-9a-f]+)|#([0-9]+)|amp);").expect("regex");
    Some(
        entity
            .replace_all(raw, |c: &regex::Captures| {
                let code = match (c.get(2), c.get(3)) {
                    (Some(hex), _) => u32::from_str_radix(hex.as_str(), 16).ok(),
                    (_, Some(dec)) => dec.as_str().parse().ok(),
                    _ => Some('&' as u32),
                };
                code.and_then(char::from_u32)
                    .map(String::from)
                    .unwrap_or_default()
            })
            .into_owned(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_the_grant_link() {
        let page =
            r#"<a href="https://n1.network-auth.com/splash/a/grant?x=1&amp;y=&#x2F;&#47;">go</a>"#;
        assert_eq!(
            grant_url(page).unwrap(),
            "https://n1.network-auth.com/splash/a/grant?x=1&y=//"
        );
    }

    fn run(link: &str, after_grant: &str) -> i32 {
        let mut granted = false;
        login("http://probe", "no-such-jar", "null", |req| {
            let splash = "https://n1.network-auth.com/splash/a/";
            Some(if req.url == "http://probe" {
                if granted {
                    after_grant.to_string()
                } else {
                    format!("302 {splash}?m=1")
                }
            } else if req.url.contains("grant?") {
                granted = true;
                String::new()
            } else {
                format!(r#"<a href="{link}">Continue</a>"#)
            })
        })
    }

    const GRANT: &str = "https://n1.network-auth.com/splash/a/grant?a=1";

    #[test]
    fn logs_in() {
        assert_eq!(run(GRANT, "200 "), LOGGED_IN);
    }

    #[test]
    fn refuses_a_spoofed_grant_link() {
        assert_eq!(
            run("https://evil.example/splash/a/grant?a=1", "200 "),
            REFUSED
        );
    }

    #[test]
    fn fails_if_still_captive() {
        assert_eq!(
            run(GRANT, "302 https://n1.network-auth.com/splash/a/"),
            FAILED
        );
    }

    #[test]
    fn ignores_other_portals() {
        let code = login("http://probe", "jar", "null", |_| {
            Some("302 https://network-auth.com.evil.example/splash/a/".into())
        });
        assert_eq!(code, NOT_MERAKI);
    }
}
