//! Cookie reader for the isolated YT Music profile: turns the cookies read by
//! [`crate::cookies`] into the `Cookie:` header YT Music expects, requiring
//! the 1P auth cookies to be present.

use std::path::Path;

use config::Browser;

use crate::cookies::Cookie;

pub(crate) const DOMAIN: &str = "youtube.com";

/// A later headless read of the profile has to repeat these to decrypt it.
fn profile_args() -> Vec<String> {
    vec!["--password-store=basic".to_string()]
}

#[tracing::instrument(name = "yt.cookies_extract", skip(profile_root), fields(browser = %browser))]
pub async fn extract_from(browser: Browser, profile_root: &Path) -> Result<String, String> {
    let cookies =
        crate::cookies::read_profile_cookies(browser, profile_root, DOMAIN, &profile_args())
            .await?;
    let header = header(&cookies);
    if !has_auth(&header) {
        return Err(format!(
            "no auth cookies found in {} profile — sign in to YouTube Music there first",
            browser.label()
        ));
    }
    Ok(header)
}

/// Other YouTube hosts' large cookies would push the header past YouTube's limit.
/// A name on both `.youtube.com` and a subdomain keeps the `.youtube.com` value.
pub(crate) fn header(cookies: &[Cookie]) -> String {
    let mut sent: Vec<&Cookie> = cookies
        .iter()
        .filter(|c| sent_to_music(&c.domain) && header_safe(&c.name) && header_safe(&c.value))
        .collect();
    sent.sort_by_key(|c| c.domain != ".youtube.com");
    let mut kept: Vec<&Cookie> = Vec::new();
    for cookie in sent {
        if !kept.iter().any(|k| k.name == cookie.name) {
            kept.push(cookie);
        }
    }
    kept.iter()
        .map(|c| format!("{}={}", c.name, c.value))
        .collect::<Vec<_>>()
        .join("; ")
}

fn sent_to_music(domain: &str) -> bool {
    let host = domain.strip_prefix('.').unwrap_or(domain);
    host == "youtube.com" || host == "music.youtube.com"
}

/// Google's short-lived session cookies. A browser with YouTube open renews
/// them through `accounts.google.com/RotateCookies`, and a copy still sending
/// the retired values is soon answered as signed out.
const ROTATING: [&str; 2] = ["__Secure-1PSIDTS", "__Secure-3PSIDTS"];

/// Whether `browser` holds the session `stored` was copied from, renewed since.
/// A session of any account but `account` is never taken for it.
pub fn renewed_since(account: &[String], stored: &str, browser: &str) -> bool {
    if !super::same_account(account, browser) {
        return false;
    }
    ROTATING.iter().any(|name| {
        let renewed = super::innertube::cookie_value(browser, name);
        renewed.is_some() && renewed != super::innertube::cookie_value(stored, name)
    })
}

fn has_auth(header: &str) -> bool {
    header.split(';').any(|p| {
        let Some((k, _)) = p.trim().split_once('=') else {
            return false;
        };
        k == "SAPISID" || k == "__Secure-3PAPISID"
    })
}

fn header_safe(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|b| (0x20..0x7f).contains(&b) && b != b';' && b != b',')
}

#[cfg(test)]
mod tests {
    use super::*;

    const STORED: &str =
        "SAPISID=a/b; SID=s; __Secure-1PSIDTS=old1; __Secure-3PSIDTS=old3; SIDCC=c1";

    fn account() -> Vec<String> {
        crate::ytmusic::account_ids(STORED)
    }

    #[test]
    fn a_browser_that_renewed_the_session_is_followed() {
        let renewed = "SAPISID=a/b; SID=s; __Secure-1PSIDTS=new1; __Secure-3PSIDTS=new3; SIDCC=c9";
        assert!(renewed_since(&account(), STORED, renewed));
    }

    #[test]
    fn only_the_rotating_cookies_count_as_a_renewal() {
        let same = "SAPISID=a/b; SID=s; __Secure-1PSIDTS=old1; __Secure-3PSIDTS=old3; SIDCC=c9";
        assert!(!renewed_since(&account(), STORED, same));
        let without = "SAPISID=a/b; SID=s; SIDCC=c9";
        assert!(
            !renewed_since(&account(), STORED, without),
            "a missing cookie is no renewal"
        );
    }

    #[test]
    fn another_account_in_the_browser_is_not_taken() {
        let other = "SAPISID=z/y; SID=t; __Secure-1PSIDTS=new1; __Secure-3PSIDTS=new3";
        assert!(!renewed_since(&account(), STORED, other));
    }

    #[test]
    fn a_session_without_an_account_is_not_taken() {
        let renewed = "SAPISID=a/b; SID=s; __Secure-1PSIDTS=new1; __Secure-3PSIDTS=new3";
        assert!(
            !renewed_since(&[], STORED, renewed),
            "no stored account to compare with"
        );
        let anonymous = "SID=s; __Secure-1PSIDTS=new1; __Secure-3PSIDTS=new3";
        assert!(!renewed_since(&account(), STORED, anonymous));
    }

    fn cookie(domain: &str, name: &str, value: &str) -> Cookie {
        Cookie {
            domain: domain.to_string(),
            name: name.to_string(),
            value: value.to_string(),
        }
    }

    #[test]
    fn the_header_leaves_out_what_cannot_be_sent() {
        let cookies = [
            cookie(".youtube.com", "SAPISID", "a/b"),
            cookie(".youtube.com", "EMPTY", ""),
            cookie(".youtube.com", "LIST", "a,b"),
            cookie(".youtube.com", "SEMI", "a;b"),
            cookie("youtube.com", "PREF", "f6=40000000&tz=Europe.Lisbon"),
        ];
        let header = header(&cookies);
        assert_eq!(header, "SAPISID=a/b; PREF=f6=40000000&tz=Europe.Lisbon");
        assert!(has_auth(&header));
        assert!(!has_auth("VISITOR_INFO1_LIVE=v; YSC=y"));
    }

    #[test]
    fn the_header_holds_only_what_music_youtube_com_receives() {
        let cookies = [
            cookie("music.youtube.com", "SID", "sub"),
            cookie(".youtube.com", "SID", "s"),
            cookie(".youtube.com", "SAPISID", "a"),
            cookie("www.youtube.com", "ST-1x", "big"),
            cookie(".studio.youtube.com", "S", "x"),
            cookie("music.youtube.com", "LAST_RESULT_ENTRY_KEY", "k"),
        ];
        assert_eq!(
            header(&cookies),
            "SID=s; SAPISID=a; LAST_RESULT_ENTRY_KEY=k"
        );
    }
}
