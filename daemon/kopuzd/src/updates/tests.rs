use super::*;
use sha2::{Digest, Sha256};

fn asset(name: &str) -> GithubAsset {
    GithubAsset {
        name: name.to_string(),
        browser_download_url: format!("https://example.invalid/{name}"),
    }
}

fn release_assets() -> Vec<GithubAsset> {
    [
        "kopuz_1.0.0-1_amd64.deb",
        "kopuz_1.0.0-1_amd64.deb.sha256",
        "Kopuz_1.0.0_aarch64.dmg",
        "Kopuz_1.0.0_aarch64.dmg.sha256",
        "Kopuz_1.0.0_x64-setup.exe",
        "Kopuz_1.0.0_x64-setup.exe.sha256",
        "Kopuz_1.0.0_x64.msi",
        "Kopuz_1.0.0_x64.msi.sha256",
        "Kopuz_1.0.0_x86_64.AppImage",
        "Kopuz_1.0.0_x86_64.AppImage.sha256",
        "Kopuz-Legacy-1.0.0-aarch64.dmg",
        "Kopuz-Legacy-1.0.0-aarch64.dmg.sha256",
        "Kopuz-Legacy-1.0.0-x64-setup.exe",
        "Kopuz-Legacy-1.0.0-x64-setup.exe.sha256",
        "Kopuz-Legacy-1.0.0-x64.msi",
        "Kopuz-Legacy-1.0.0-x64.msi.sha256",
        "Kopuz-Legacy-1.0.0-x86_64.AppImage",
        "Kopuz-Legacy-1.0.0-x86_64.AppImage.sha256",
    ]
    .into_iter()
    .map(asset)
    .collect()
}

fn nsis() -> InstallKind {
    InstallKind::Nsis {
        dir: PathBuf::from(r"C:\Users\kyan\AppData\Local\Kopuz"),
    }
}

fn msi() -> InstallKind {
    InstallKind::Msi {
        dir: PathBuf::from(r"C:\Program Files\Kopuz"),
    }
}

#[test]
fn newer_versions_are_detected() {
    assert!(is_newer_version("0.67.0", "v1.0.0"));
    assert!(is_newer_version("1.0.0", "1.0.1"));
    assert!(!is_newer_version("1.0.0", "v1.0.0"));
    assert!(!is_newer_version("1.0.1", "1.0.0"));
    assert!(!is_newer_version("1.0.0", "nightly"));
}

#[test]
fn nightlies_order_by_date_and_fall_behind_their_release() {
    assert!(is_newer_version("0.67.0", "0.68.0-nightly.20261028"));
    assert!(is_newer_version(
        "0.68.0-nightly.20261028",
        "v0.68.0-nightly.20261029"
    ));
    assert!(is_newer_version(
        "0.68.0-nightly.20261028",
        "0.68.0-nightly.20261028.2"
    ));
    assert!(is_newer_version("0.68.0-nightly.20261028", "0.68.0"));
    assert!(!is_newer_version("0.68.0", "0.68.0-nightly.20261030"));
}

fn release(tag: &str, prerelease: bool) -> GithubRelease {
    GithubRelease {
        tag_name: tag.to_string(),
        html_url: String::new(),
        prerelease,
        assets: Vec::new(),
    }
}

#[test]
fn the_newest_nightly_is_picked_whatever_order_github_lists_them_in() {
    let newest = newest_nightly(vec![
        release("v0.68.0-nightly.20261028", true),
        release("v0.68.0-nightly.20261030", true),
        release("v0.68.0-nightly.20261029.2", true),
        release("v0.67.0", false),
        release("v0.69.0-nightly.20261031", false),
    ]);
    assert_eq!(
        newest.map(|release| release.tag_name).as_deref(),
        Some("v0.68.0-nightly.20261030")
    );
    assert!(newest_nightly(vec![release("v0.67.0", false)]).is_none());
}

#[test]
fn picks_the_gpui_asset_for_each_install_type_and_never_the_legacy_one() {
    let assets = release_assets();
    let pick =
        |kind, arch| select_asset(Flavor::Stable, kind, arch, &assets).map(|plan| plan.asset_name);
    assert_eq!(
        pick(nsis(), "x86_64").as_deref(),
        Some("Kopuz_1.0.0_x64-setup.exe")
    );
    assert_eq!(
        pick(msi(), "x86_64").as_deref(),
        Some("Kopuz_1.0.0_x64.msi")
    );
    let appimage = InstallKind::AppImage {
        path: PathBuf::from("/home/k/Kopuz.AppImage"),
    };
    assert_eq!(
        pick(appimage, "x86_64").as_deref(),
        Some("Kopuz_1.0.0_x86_64.AppImage")
    );
    let mac = InstallKind::MacApp {
        bundle: PathBuf::from("/Applications/Kopuz.app"),
    };
    assert_eq!(
        pick(mac.clone(), "aarch64").as_deref(),
        Some("Kopuz_1.0.0_aarch64.dmg")
    );
    assert_eq!(pick(mac, "x86_64"), None);
    assert_eq!(pick(nsis(), "aarch64"), None);
}

#[test]
fn an_asset_without_a_checksum_is_not_installed() {
    let assets: Vec<_> = release_assets()
        .into_iter()
        .filter(|asset| asset.name != "Kopuz_1.0.0_x64-setup.exe.sha256")
        .collect();
    assert_eq!(
        select_asset(Flavor::Stable, nsis(), "x86_64", &assets),
        None
    );
    let plan = select_asset(Flavor::Stable, msi(), "x86_64", &assets).expect("msi plan");
    assert_eq!(
        plan.checksum_url,
        "https://example.invalid/Kopuz_1.0.0_x64.msi.sha256"
    );
}

#[test]
fn each_flavour_installs_only_its_own_app() {
    let assets: Vec<_> = [
        "Kopuz_0.68.0_x86_64.AppImage",
        "Kopuz_0.68.0_x86_64.AppImage.sha256",
        "Kopuz-Nightly_0.68.0-nightly.20261028_x86_64.AppImage",
        "Kopuz-Nightly_0.68.0-nightly.20261028_x86_64.AppImage.sha256",
    ]
    .into_iter()
    .map(asset)
    .collect();
    let appimage = || InstallKind::AppImage {
        path: PathBuf::from("/home/k/Kopuz.AppImage"),
    };
    let pick =
        |flavor| select_asset(flavor, appimage(), "x86_64", &assets).map(|plan| plan.asset_name);
    assert_eq!(
        pick(Flavor::Stable).as_deref(),
        Some("Kopuz_0.68.0_x86_64.AppImage")
    );
    assert_eq!(
        pick(Flavor::Nightly).as_deref(),
        Some("Kopuz-Nightly_0.68.0-nightly.20261028_x86_64.AppImage")
    );
}

#[test]
fn checksum_accepts_only_the_published_digest() {
    let digest = Sha256::digest(b"kopuz installer");
    let published = format!("{}  Kopuz_1.0.0_x64.msi\r\n", hex::encode(digest));
    assert!(checksum_matches(&digest, &published));
    assert!(checksum_matches(
        &digest,
        &format!("\u{feff}{}", hex::encode(digest).to_uppercase())
    ));
    assert!(!checksum_matches(
        &Sha256::digest(b"tampered installer"),
        &published
    ));
    assert!(!checksum_matches(&digest, ""));
    assert!(!checksum_matches(&digest, "not-hex  file"));
    assert!(!checksum_matches(&digest, &hex::encode(&digest[..16])));
}

#[test]
fn windows_install_type_follows_the_install_layout() {
    let program_files = [
        PathBuf::from(r"C:\Program Files"),
        PathBuf::from(r"C:\Program Files (x86)"),
    ];
    let user = Path::new(r"C:\Users\kyan\AppData\Local\Kopuz");
    let machine = Path::new(r"C:\PROGRAM FILES\Kopuz");
    let lookalike = Path::new(r"C:\Program Files Extra\Kopuz");
    let portable = Path::new(r"D:\Apps\Kopuz");
    let classify =
        |dir: &Path, uninstaller| classify_windows_install(dir, uninstaller, &program_files);

    assert!(matches!(
        classify(user, true),
        Some(InstallKind::Nsis { .. })
    ));
    assert!(matches!(
        classify(machine, false),
        Some(InstallKind::Msi { .. })
    ));
    assert_eq!(classify(machine, true), None);
    assert_eq!(classify(lookalike, false), None);
    assert_eq!(classify(portable, false), None);
    assert_eq!(classify(user, false), None);
}

#[test]
fn mac_bundle_is_found_only_inside_an_app() {
    assert_eq!(
        mac_bundle_of(Path::new("/Applications/Kopuz.app/Contents/MacOS/kopuzd")),
        Some(PathBuf::from("/Applications/Kopuz.app"))
    );
    assert_eq!(
        mac_bundle_of(Path::new(
            "/Applications/Kopuz.app/Contents/Helpers/Kopuz.app/Contents/MacOS/kopuzd"
        )),
        Some(PathBuf::from("/Applications/Kopuz.app"))
    );
    assert_eq!(mac_bundle_of(Path::new("/usr/local/bin/kopuzd")), None);
}

#[test]
fn windows_script_waits_for_both_and_starts_the_app() {
    let installer = Path::new(r"C:\Temp\kopuz-update\Kopuz_1.0.0_x64-setup.exe");
    let nsis_script =
        windows_apply_script(Flavor::Stable, &nsis(), installer, &[42, 7]).expect("nsis script");
    assert!(nsis_script.contains("Wait-Process -Id 42,7"));
    assert!(nsis_script.contains(r"'/S /D=C:\Users\kyan\AppData\Local\Kopuz'"));
    // The host's separator joins `kopuz.exe` on, so only Windows itself writes a backslash there.
    let relaunch = nsis_script.lines().last().expect("a relaunch line");
    assert!(relaunch.starts_with(r"Start-Process -FilePath 'C:\Users\kyan\AppData\Local\Kopuz"));
    assert!(relaunch.ends_with("kopuz.exe'"));

    let msi_script =
        windows_apply_script(Flavor::Stable, &msi(), Path::new(r"C:\Temp\it's.msi"), &[1])
            .expect("msi script");
    assert!(msi_script.contains(
        r#"'/i "C:\Temp\it''s.msi" /passive /norestart INSTALLDIR="C:\Program Files\Kopuz"'"#
    ));
    let appimage = InstallKind::AppImage {
        path: PathBuf::from("/tmp/Kopuz.AppImage"),
    };
    assert_eq!(
        windows_apply_script(Flavor::Stable, &appimage, installer, &[1]),
        None
    );
}

#[test]
fn windows_script_starts_nightly_by_its_own_binary() {
    let installer = Path::new(r"C:\Temp\kopuz-update\Kopuz-Nightly_1.0.0_x64-setup.exe");
    let script =
        windows_apply_script(Flavor::Nightly, &nsis(), installer, &[1]).expect("nsis script");
    let relaunch = script.lines().last().expect("a relaunch line");
    assert!(relaunch.ends_with("kopuz-nightly.exe'"), "{relaunch}");
}
