//! Update check (W-43; plan D3: the destination is the GitHub release page until a
//! Windows listing exists). The check asks GitHub for the Windows fork's latest
//! release and compares its tag with this build's version; it never downloads or
//! installs anything — the person opens the release page and chooses.
use sill_proto::compat::SillVersion;

/// Where a newer build is got (D3).
pub const RELEASES_URL: &str = "https://github.com/Blackphi6/sillfromwindows/releases";
const LATEST_API: &str = "https://api.github.com/repos/Blackphi6/sillfromwindows/releases/latest";

#[derive(Debug, Clone, PartialEq)]
pub struct Release {
    pub tag: String,
    pub url: String,
}

/// The latest-release JSON as GitHub sends it: `tag_name` and `html_url`, or None
/// for anything else (a 404 body when no release exists yet, a rate limit, …).
pub fn parse_release(json: &[u8]) -> Option<Release> {
    let v: serde_json::Value = serde_json::from_slice(json).ok()?;
    let tag = v.get("tag_name")?.as_str()?.trim().to_string();
    let url = v.get("html_url")?.as_str()?.trim().to_string();
    if tag.is_empty() || !url.starts_with("https://github.com/") {
        return None;
    }
    Some(Release { tag, url })
}

#[derive(Debug, Clone, PartialEq)]
pub enum Verdict {
    /// A newer release than this build.
    Newer(Release),
    /// The latest release is this build's version or older.
    Current(Release),
    /// No release could be read (none published yet, or the check failed).
    Unknown,
}

pub fn verdict(current: &str, release: Option<Release>) -> Verdict {
    let Some(release) = release else {
        return Verdict::Unknown;
    };
    match (
        SillVersion::parse(current),
        SillVersion::parse(&release.tag),
    ) {
        (Some(cur), Some(latest)) if latest > cur => Verdict::Newer(release),
        (Some(_), Some(_)) => Verdict::Current(release),
        _ => Verdict::Unknown,
    }
}

/// The Settings line for a verdict.
pub fn words(verdict: &Verdict, current: &str) -> String {
    match verdict {
        Verdict::Newer(r) => format!(
            "Sill for Windows {} is available (this PC has {current}).",
            r.tag.trim_start_matches(['v', 'V'])
        ),
        Verdict::Current(_) => format!("Sill for Windows {current} is the latest release."),
        Verdict::Unknown => {
            "Couldn’t check for updates. The release page has the latest build.".into()
        }
    }
}

/// Ask GitHub (blocking; the controller runs it on a worker thread). Any failure —
/// offline, no release yet, a rate limit — reads as no release.
#[allow(deprecated)] // ring default_provider, as in sill-net::tls
pub fn fetch_latest() -> Option<Release> {
    // ring, the provider the rest of the client already uses (ureq's default
    // aws-lc-rs would add a second TLS stack and deprecate ring's entry point).
    let agent = ureq::Agent::config_builder()
        .tls_config(
            ureq::tls::TlsConfig::builder()
                .unversioned_rustls_crypto_provider(std::sync::Arc::new(
                    rustls::crypto::ring::default_provider(),
                ))
                .build(),
        )
        .build()
        .new_agent();
    let mut resp = agent
        .get(LATEST_API)
        .header("Accept", "application/vnd.github+json")
        .header(
            "User-Agent",
            concat!("Sill-for-Windows/", env!("CARGO_PKG_VERSION")),
        )
        .call()
        .ok()?;
    if resp.status().as_u16() != 200 {
        return None;
    }
    let body = resp.body_mut().read_to_vec().ok()?;
    parse_release(&body)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(tag: &str) -> Release {
        Release {
            tag: tag.into(),
            url: format!("{RELEASES_URL}/tag/{tag}"),
        }
    }

    #[test]
    fn parses_githubs_latest_release_and_refuses_the_rest() {
        let json = br#"{"tag_name":"v0.2.0","html_url":"https://github.com/Blackphi6/sillfromwindows/releases/tag/v0.2.0","name":"x"}"#;
        assert_eq!(parse_release(json), Some(release("v0.2.0")));
        assert_eq!(parse_release(br#"{"message":"Not Found"}"#), None);
        assert_eq!(parse_release(b"not json"), None);
        // A url that is not GitHub's is never opened.
        assert_eq!(
            parse_release(br#"{"tag_name":"v9","html_url":"https://example.com/x"}"#),
            None
        );
    }

    #[test]
    fn verdicts_compare_versions_not_strings() {
        assert!(matches!(
            verdict("0.1.0", Some(release("v0.2.0"))),
            Verdict::Newer(_)
        ));
        assert!(matches!(
            verdict("0.10.0", Some(release("v0.9.0"))),
            Verdict::Current(_)
        ));
        assert!(matches!(
            verdict("0.1.0", Some(release("0.1.0"))),
            Verdict::Current(_)
        ));
        assert_eq!(verdict("0.1.0", None), Verdict::Unknown);
        assert!(words(&verdict("0.1.0", Some(release("v0.2.0"))), "0.1.0").contains("0.2.0"));
    }
}
