//! A Material 3 color scheme from a cover, the way Material You themes a wallpaper: the image's
//! most suitable source color, expanded into a dark and a light scheme.

use material_colors::dynamic_color::Variant;
use material_colors::image::{FilterType, ImageReader};
use material_colors::theme::ThemeBuilder;

pub fn from_image(bytes: &[u8]) -> Option<String> {
    let mut image = ImageReader::read(bytes)
        .inspect_err(|error| tracing::debug!(%error, "a cover did not decode"))
        .ok()?;
    image.resize(112, 112, FilterType::Triangle);
    let source = ImageReader::extract_color(&image);
    let theme = ThemeBuilder::with_source(source)
        .variant(Variant::TonalSpot)
        .build();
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
    Some(
        serde_json::json!({
            "source": source.to_hex_with_pound(),
            "dark": scheme(theme.schemes.dark),
            "light": scheme(theme.schemes.light),
        })
        .to_string(),
    )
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
