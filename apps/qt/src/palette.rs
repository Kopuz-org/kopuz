use std::io::{Cursor, Read as _};

use material_colors::color::Argb;
use material_colors::dynamic_color::Variant;
use material_colors::hct::Hct;
use material_colors::image::{FilterType, Image, ImageReader};
use material_colors::theme::ThemeBuilder;

const MAX_IMAGE_BYTES: usize = 24 * 1024 * 1024;
const MAX_IMAGE_DIM: u32 = 8192;
const MAX_DECODE_ALLOC: u64 = 128 * 1024 * 1024;

pub fn from_image(bytes: &[u8]) -> Option<String> {
    Some(schemes(image_seed(bytes)?, Variant::Content))
}

fn image_seed(bytes: &[u8]) -> Option<Argb> {
    if bytes.is_empty() || bytes.len() > MAX_IMAGE_BYTES {
        return None;
    }
    let mut reader = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_IMAGE_DIM);
    limits.max_image_height = Some(MAX_IMAGE_DIM);
    limits.max_alloc = Some(MAX_DECODE_ALLOC);
    reader.limits(limits);
    let decoded = reader
        .decode()
        .inspect_err(|error| tracing::debug!(%error, "a cover did not decode"))
        .ok()?;
    let mut image = Image::new(decoded.into_rgba8());
    image.resize(112, 112, FilterType::Triangle);
    Some(ImageReader::extract_color(&image))
}

pub fn file_seed(path: &str) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_IMAGE_BYTES as u64 {
        return None;
    }
    let file = std::fs::File::open(path).ok()?;
    let info = file.metadata().ok()?;
    if !info.is_file() || info.len() > MAX_IMAGE_BYTES as u64 {
        return None;
    }
    let mut bytes = Vec::with_capacity((info.len() as usize).min(1024 * 1024));
    file.take(MAX_IMAGE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() > MAX_IMAGE_BYTES {
        return None;
    }
    Some(image_seed(&bytes)?.to_hex_with_pound())
}

pub fn editor(seed: &str, dark: bool, artwork: bool) -> Option<String> {
    let hex = seed.strip_prefix('#')?;
    if hex.len() != 6 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let source = Argb::from_u32(u32::from_str_radix(hex, 16).ok()? | 0xff00_0000);
    let variant = if artwork {
        Variant::Content
    } else {
        Variant::TonalSpot
    };
    let modes = build(source, variant).schemes;
    let roles = if dark { modes.dark } else { modes.light };
    let toned = |amount: f64| {
        let mut hct = Hct::new(roles.primary);
        let delta = if dark { amount } else { -amount };
        hct.set_tone((hct.get_tone() + delta).clamp(0.0, 100.0));
        Argb::from(hct).to_hex_with_pound()
    };
    Some(
        serde_json::json!({
            "bg": roles.surface.to_hex_with_pound(),
            "raised": roles.surface_container.to_hex_with_pound(),
            "surface": roles.on_surface_variant.to_hex_with_pound(),
            "text": roles.on_surface.to_hex_with_pound(),
            "text-muted": roles.on_surface_variant.to_hex_with_pound(),
            "accent": roles.primary.to_hex_with_pound(),
            "accent-soft": toned(5.0),
            "accent-alt": toned(10.0),
            "accent-deep": roles.primary_container.to_hex_with_pound(),
            "highlight": roles.tertiary.to_hex_with_pound(),
            "highlight-dark": roles.tertiary_container.to_hex_with_pound(),
            "progress": roles.primary.to_hex_with_pound(),
            "danger": roles.error.to_hex_with_pound()
        })
        .to_string(),
    )
}

pub fn copper() -> String {
    schemes(Argb::from_u32(0xffd9842f), Variant::TonalSpot)
}

fn build(source: Argb, variant: Variant) -> material_colors::theme::Theme {
    ThemeBuilder::with_source(source)
        .variant(if Hct::new(source).get_chroma() < 15.0 {
            Variant::Monochrome
        } else {
            variant
        })
        .build()
}

fn schemes(source: Argb, variant: Variant) -> String {
    let chroma = Hct::new(source).get_chroma();
    let theme = build(source, variant);
    let scheme = |scheme: material_colors::scheme::Scheme| {
        scheme
            .into_iter()
            .map(|(name, color)| {
                (
                    camel(&name),
                    serde_json::Value::from(color.to_hex_with_pound()),
                )
            })
            .collect::<serde_json::Map<_, _>>()
    };
    serde_json::json!({
        "source": source.to_hex_with_pound(),
        "chroma": chroma,
        "dark": scheme(theme.schemes.dark),
        "light": scheme(theme.schemes.light),
    })
    .to_string()
}

fn camel(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut upper = false;
    for character in name.chars() {
        if character == '_' {
            upper = true;
        } else if upper {
            out.extend(character.to_uppercase());
            upper = false;
        } else {
            out.push(character);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editor_generates_all_roles_and_rejects_bad_input() {
        assert!(editor("#zz0000", false, false).is_none());
        assert!(editor("#ab", true, false).is_none());
        assert!(image_seed(b"no image").is_none());
        let seed = image_seed(include_bytes!("../assets/logo.png"))
            .unwrap()
            .to_hex_with_pound();
        for artwork in [false, true] {
            let mode = |dark| {
                let colors = editor(&seed, dark, artwork).unwrap();
                serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(&colors).unwrap()
            };
            let light = mode(false);
            let dark = mode(true);
            assert_eq!(light.len(), 13);
            assert_ne!(light["bg"], dark["bg"]);
            assert_ne!(dark["accent"], dark["accent-alt"]);
            assert!(light.values().all(|v| {
                v.as_str()
                    .is_some_and(|s| s.starts_with('#') && s.len() == 7)
            }));
        }
    }

    #[test]
    fn rejects_empty_and_oversized_images() {
        assert!(image_seed(&[]).is_none());
        let oversized = vec![0u8; MAX_IMAGE_BYTES + 1];
        assert!(image_seed(&oversized).is_none());
    }
}
