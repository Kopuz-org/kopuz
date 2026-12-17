use super::*;

/// A real response, captured from the service.
const MANIFEST: &str = r#"<?xml version="1.0"?>
<updates>
    <addons>
        <addon id="gmp-gmpopenh264" URL="https://ciscobinary.openh264.org/openh264-macosx64-aarch64-652bdb7719f30b52b08e506645a7322ff1b2cc6f.zip" hashFunction="sha512" hashValue="d69514fa5a04483674b9d5a9c2ab0c1736db6363f1afc83bad4e54f0c155949e34cdf9746e07f9d855b3fcad16da8b9e8d79b2707fa1ae1e9aaeaaab620d1026" size="475261" version="2.6.0"/>
        <addon id="gmp-widevinecdm" URL="https://edgedl.me.gvt1.com/edgedl/release2/chrome_component/ad7g6ajom265ggbvq6rrx4nb22ra_4.10.3050.0/oimompecagnajdejgnnjijobebaeigek_4.10.3050.0_mac_arm64_ad6r3hn3iuwofjkdi4widjwuy3na.crx3" hashFunction="sha512" hashValue="5ade9a40703c835026d26dc660cf5793a03e275229438f7ff7154116a33ce595d1ee99a79f6f0579231bdc9f51e72363d35c958f02ace911a7c47fb260402560" size="20189918" version="4.10.3050.0"/>
    </addons>
</updates>"#;

#[test]
fn the_cdm_entry_is_picked_out_of_the_manifest() {
    let r = parse_manifest(MANIFEST).expect("parse");
    assert_eq!(r.version, "4.10.3050.0");
    assert_eq!(r.size, 20_189_918);
    assert!(
        r.url
            .ends_with("_mac_arm64_ad6r3hn3iuwofjkdi4widjwuy3na.crx3")
    );
    assert_eq!(r.sha512.len(), 128, "sha512 is 64 bytes of hex");
    assert!(r.sha512.starts_with("5ade9a40"));
}

/// OpenH264 is listed first and has the same attribute shape, so taking the
/// first addon would download the wrong thing entirely.
#[test]
fn the_first_addon_is_not_assumed_to_be_the_cdm() {
    let r = parse_manifest(MANIFEST).expect("parse");
    assert!(!r.url.contains("openh264"), "picked up OpenH264: {}", r.url);
}

#[test]
fn a_manifest_without_the_cdm_is_an_error() {
    let xml =
        r#"<updates><addons><addon id="gmp-gmpopenh264" version="2.6.0"/></addons></updates>"#;
    assert!(parse_manifest(xml).is_err());
}

/// The hash is the only thing standing between the manifest and `dlopen`, so
/// an entry that isn't sha512 must not be treated as verified.
#[test]
fn an_unexpected_hash_function_is_refused() {
    let xml = MANIFEST.replace("hashFunction=\"sha512\"", "hashFunction=\"md5\"");
    let err = parse_manifest(&xml).expect_err("md5 must be refused");
    assert!(err.contains("sha512"), "{err}");
}

#[test]
fn empty_input_does_not_hang_or_panic() {
    assert!(parse_manifest("").is_err());
    assert!(parse_manifest("<updates>").is_err());
}

/// Host mapping and archive layout have to agree — a platform we can resolve
/// a download for is one we can find the library inside.
#[test]
fn platform_and_archive_member_agree() {
    assert_eq!(gmp_platform().is_some(), archive_member().is_some());
    if let Some(member) = archive_member() {
        assert!(member.starts_with("_platform_specific/"));
        let expected = if cfg!(target_os = "windows") {
            "widevinecdm.dll"
        } else if cfg!(target_os = "macos") {
            "libwidevinecdm.dylib"
        } else {
            "libwidevinecdm.so"
        };
        assert!(member.ends_with(expected), "{member}");
    }
}

/// The whole flow against the real services, ending in a CDM the shim can
/// actually drive: resolve, download, checksum, strip the CRX header, unzip,
/// pick the sub-package from the manifest, then load it and sign a challenge.
///
/// Ignored by default — it downloads ~20MB and installs into the config dir.
#[tokio::test]
#[ignore = "downloads a CDM and installs it into the config dir"]
async fn fetch_and_open_a_real_cdm() {
    let path = ensure().await.expect("fetch a CDM");
    assert!(path.is_file(), "{} is not a file", path.display());

    let size = std::fs::metadata(&path).expect("stat").len();
    assert!(size > 5 * 1024 * 1024, "CDM is only {size} bytes");

    let again = ensure().await.expect("reuse the installed CDM");
    assert_eq!(path, again);

    let cdm = super::super::Cdm::open(&path)
        .await
        .expect("the fetched CDM should load");
    let session = cdm.begin_license().await;
    let (challenge, _cdm_session) = cdm
        .challenge(&session, &super::super::build_pssh(&[0x11u8; 16]))
        .expect("the fetched CDM should produce a license challenge");
    assert!(
        challenge.windows(9).any(|w| w == b"ChromeCDM"),
        "expected a ChromeCDM SignedMessage, got {} bytes",
        challenge.len()
    );
}

/// Two things at once, because both depend on process-global state and so
/// have to be asserted in a known order: prefetch outside a runtime must not
/// panic (source construction isn't guaranteed to be inside one, and
/// `tokio::spawn` panics there), and it must arm only once so a failed
/// download isn't retried on every source rebuild.
#[test]
fn prefetch_is_safe_without_a_runtime_and_arms_once() {
    prefetch();
    assert!(
        !should_prefetch(),
        "prefetch re-armed; a failing download would retry on every rebuild"
    );
}

/// Hits Mozilla's service. Ignored by default — it's a network test, and its
/// job is to catch the endpoint or manifest shape changing under us.
#[tokio::test]
#[ignore = "requires network access to aus5.mozilla.org"]
async fn resolve_against_the_live_service() {
    let release = resolve().await.expect("resolve a CDM for this platform");
    assert!(
        release.version.starts_with("4."),
        "unexpected version {}",
        release.version
    );
    assert!(release.url.ends_with(".crx3"), "{}", release.url);
    assert_eq!(release.sha512.len(), 128);
    assert!(
        release.size > 5 * 1024 * 1024,
        "a CDM is tens of MB, got {}",
        release.size
    );

    tracing::info!("am.widevine.fetch: resolved {}", release.url);
}

/// Real component manifest from 4.10.3050.0 — note it declares an arm64
/// sub-package the package doesn't actually ship.
const COMPONENT_MANIFEST: &str = r#"{
      "name": "WidevineCdm",
      "version": "4.10.3050.0",
      "platforms": [
        {"os": "linux", "arch": "x64", "sub_package_path": "_platform_specific/linux_x64/"},
        {"os": "linux", "arch": "arm64", "sub_package_path": "_platform_specific/linux_arm64/"}
      ]
    }"#;

#[test]
fn the_zip_starts_after_the_crx_header() {
    let mut crx = b"Cr24".to_vec();
    crx.extend_from_slice(&3u32.to_le_bytes());
    crx.extend_from_slice(&5u32.to_le_bytes());
    crx.extend_from_slice(&[0xAA; 5]);
    crx.extend_from_slice(b"PK\x03\x04rest");
    assert_eq!(crx3_zip_offset(&crx).expect("offset"), 17);
}

#[test]
fn a_non_crx_is_refused() {
    let mut zip = b"PK\x03\x04".to_vec();
    zip.extend_from_slice(&[0u8; 20]);
    assert!(crx3_zip_offset(&zip).is_err(), "a bare zip is not a CRX");
    assert!(crx3_zip_offset(b"Cr24").is_err(), "truncated");
    assert!(crx3_zip_offset(&[]).is_err(), "empty");
}

/// A header length past the end of the file would slice out of bounds.
#[test]
fn a_lying_header_length_is_refused() {
    let mut crx = b"Cr24".to_vec();
    crx.extend_from_slice(&3u32.to_le_bytes());
    crx.extend_from_slice(&u32::MAX.to_le_bytes());
    crx.extend_from_slice(&[0u8; 8]);
    assert!(crx3_zip_offset(&crx).is_err());
}

#[test]
fn an_unsupported_crx_version_is_refused() {
    let mut crx = b"Cr24".to_vec();
    crx.extend_from_slice(&2u32.to_le_bytes());
    crx.extend_from_slice(&0u32.to_le_bytes());
    crx.extend_from_slice(&[0u8; 8]);
    let err = crx3_zip_offset(&crx).expect_err("CRX2 is a different format");
    assert!(err.contains("version 2"), "{err}");
}

/// The manifest is what says where the library is — the Linux package holds
/// every arch, so the path can't be inferred from the download.
#[test]
fn the_sub_package_comes_from_the_manifest() {
    let picked = sub_package_path(COMPONENT_MANIFEST);
    if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        assert_eq!(picked.as_deref(), Some("_platform_specific/linux_x64/"));
    } else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
        assert_eq!(picked.as_deref(), Some("_platform_specific/linux_arm64/"));
    } else {
        assert_eq!(picked, None, "matched a foreign platform: {picked:?}");
    }
}

#[test]
fn a_manifest_without_our_platform_yields_nothing() {
    let other = r#"{"platforms":[{"os":"beos","arch":"ppc","sub_package_path":"x/"}]}"#;
    assert_eq!(sub_package_path(other), None);
    assert_eq!(sub_package_path("not json"), None);
    assert_eq!(sub_package_path("{}"), None);
}

#[test]
fn the_checksum_gate_rejects_the_wrong_bytes() {
    let good = {
        use sha2::{Digest, Sha512};
        hex_lower(&Sha512::digest(b"kopuz"))
    };
    assert_eq!(good.len(), 128);
    assert!(verify_sha512(b"kopuz", &good).is_ok());
    assert!(
        verify_sha512(b"kopuZ", &good).is_err(),
        "one flipped bit must fail"
    );
    assert!(verify_sha512(b"kopuz", "deadbeef").is_err());
}

/// Uppercase hex from the manifest would never match a lowercase digest, so
/// the parser normalises it.
#[test]
fn manifest_hashes_are_normalised_to_lowercase() {
    let xml = MANIFEST.replace(
            "5ade9a40703c835026d26dc660cf5793a03e275229438f7ff7154116a33ce595d1ee99a79f6f0579231bdc9f51e72363d35c958f02ace911a7c47fb260402560",
            "5ADE9A40703C835026D26DC660CF5793A03E275229438F7FF7154116A33CE595D1EE99A79F6F0579231BDC9F51E72363D35C958F02ACE911A7C47FB260402560",
        );
    let r = parse_manifest(&xml).expect("parse");
    assert!(r.sha512.starts_with("5ade9a40"), "{}", r.sha512);
}

#[test]
fn the_install_root_sits_under_a_kopuz_directory() {
    let root = install_root().expect("a config dir");
    assert!(root.ends_with("widevine"), "{}", root.display());
    assert!(
        root.to_string_lossy().to_lowercase().contains("kopuz"),
        "{}",
        root.display()
    );
}

#[test]
fn the_manifest_url_carries_the_platform() {
    let url = manifest_url("Darwin_aarch64-gcc3");
    assert!(url.starts_with("https://aus5.mozilla.org/update/3/GMP/"));
    assert!(url.contains("/Darwin_aarch64-gcc3/"));
    assert!(url.ends_with("update.xml"));
}
