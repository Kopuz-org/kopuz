//! Shared utility crate for Kopuz: color helpers, artwork URLs, the lyric data
//! model, and terminal logging.
//!
//! The frontend crates link this, so nothing here may reach a media source.

pub mod artist;
pub mod artwork_image;
pub mod build_info;
pub mod collation;
pub mod color;
#[cfg(feature = "http")]
pub mod http;
pub mod live_theme;
pub mod logs;
pub mod lyrics;
pub mod playlist;
pub mod redact;
pub mod themes;
pub mod time;
use std::path::Path;
use std::sync::Arc;

pub type CoverUrl = Arc<str>;

/// Seconds since the Unix epoch, or 0 on a clock set before it.
pub fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs() as i64)
}

pub fn format_artwork_url<P: AsRef<Path> + ?Sized>(path: Option<&P>) -> Option<CoverUrl> {
    let p = path?;
    let p = p.as_ref();
    let p_str = p.to_string_lossy();

    let abs_path = if let Some(stripped) = p_str.strip_prefix("./") {
        std::env::current_dir().unwrap_or_default().join(stripped)
    } else {
        p.to_path_buf()
    };

    let abs_str = abs_path.to_string_lossy();
    let abs_str = if abs_str == "~" || abs_str.starts_with("~/") || abs_str.starts_with("~\\") {
        if let Ok(home) = std::env::var("HOME") {
            std::borrow::Cow::Owned(abs_str.replacen('~', &home, 1))
        } else {
            abs_str
        }
    } else {
        abs_str
    };

    artwork_url_for(&abs_str)
}

/// Android WebView is unreliable with custom URL schemes (`artwork://`) and the
/// http localhost shim, so the cover is inlined as a base64 data URL instead.
#[cfg(target_os = "android")]
fn artwork_url_for(abs_str: &str) -> Option<CoverUrl> {
    use base64::{Engine as _, engine::general_purpose};
    let bytes = std::fs::read(abs_str).ok()?;
    let mime = if abs_str.ends_with(".png") {
        "image/png"
    } else if abs_str.ends_with(".gif") {
        "image/gif"
    } else if abs_str.ends_with(".webp") {
        "image/webp"
    } else {
        "image/jpeg"
    };
    let b64 = general_purpose::STANDARD.encode(&bytes);
    Some(CoverUrl::from(format!("data:{mime};base64,{b64}")))
}

#[cfg(not(target_os = "android"))]
fn artwork_url_for(abs_str: &str) -> Option<CoverUrl> {
    const QUERY_VAL: &percent_encoding::AsciiSet = &percent_encoding::CONTROLS
        .add(b' ')
        .add(b'"')
        .add(b'\'')
        .add(b'#')
        .add(b'%')
        .add(b'&')
        .add(b'+')
        .add(b'=')
        .add(b'?')
        .add(b'<')
        .add(b'>')
        .add(b'`')
        .add(b'\\')
        .add(b':');

    let url = format!(
        "artwork://local?p={}&v=thumb400-hq1920",
        percent_encoding::utf8_percent_encode(abs_str, QUERY_VAL)
    );
    Some(CoverUrl::from(url))
}

#[cfg(test)]
mod artwork_url_tests {
    #[test]
    #[cfg(not(target_os = "android"))]
    fn artwork_paths_with_apostrophes_are_percent_encoded() {
        for file in ["07 - Butcher's Hook.flac", "15 - 'til We Die.flac"] {
            let path = format!("/music/Slipknot/[2008] - All Hope Is Gone/{file}");
            let url = super::artwork_url_for(&path).unwrap();
            assert!(!url.contains('\''), "unescaped apostrophe in {url}");
            let encoded = url.split_once('=').unwrap().1.split('&').next().unwrap();
            let decoded = percent_encoding::percent_decode_str(encoded)
                .decode_utf8()
                .unwrap();
            assert_eq!(decoded, path);
        }
    }

    #[test]
    fn local_artwork_url_versions_the_cache_key() {
        let url = super::format_artwork_url(Some(std::path::Path::new("/music/cover.jpg")))
            .expect("artwork URL");
        assert!(url.starts_with("artwork://local?p="));
        assert!(url.contains("&v=thumb400-hq1920"));
    }
}
