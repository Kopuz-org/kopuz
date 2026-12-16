use material_colors::color::Argb;
use material_colors::dynamic_color::Variant;
use material_colors::hct::Hct;
use material_colors::image::{FilterType, ImageReader};
use material_colors::theme::ThemeBuilder;

pub fn from_image(bytes: &[u8]) -> Option<String> {
    let mut image = ImageReader::read(bytes)
        .inspect_err(|error| tracing::debug!(%error, "a cover did not decode"))
        .ok()?;
    image.resize(112, 112, FilterType::Triangle);
    Some(schemes(
        ImageReader::extract_color(&image),
        Variant::Content,
    ))
}

pub fn copper() -> String {
    schemes(Argb::from_u32(0xffd9842f), Variant::TonalSpot)
}

fn schemes(source: Argb, variant: Variant) -> String {
    let chroma = Hct::new(source).get_chroma();
    let theme = ThemeBuilder::with_source(source)
        .variant(if chroma < 15.0 {
            Variant::Monochrome
        } else {
            variant
        })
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
