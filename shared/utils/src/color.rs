use color_thief::{ColorFormat, get_palette};
use image::ImageReader;
use std::io::Cursor;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Color {
    pub fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }
}

/// The dominant colours of an image, for the surfaces that tint themselves
/// with the cover. Bytes rather than a URL: the picture may only be reachable
/// through the daemon, which is what hands them over.
pub fn palette_from_bytes(bytes: &[u8]) -> Option<Vec<Color>> {
    let img = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?
        .decode()
        .ok()?;

    let img = if img.width() > 400 || img.height() > 400 {
        img.thumbnail(400, 400)
    } else {
        img
    };
    let rgb = img.to_rgb8();
    let pixels = rgb.as_raw();

    let palette = get_palette(pixels, ColorFormat::Rgb, 10, 8).ok()?;

    Some(
        palette
            .into_iter()
            .map(|p| Color::new(p.r, p.g, p.b))
            .collect(),
    )
}

pub fn luminance(c: &Color) -> f32 {
    0.2126 * c.r as f32 + 0.7152 * c.g as f32 + 0.0722 * c.b as f32
}

/// Caps a palette color's luminance so light text stays readable on the
/// gradient built from it; dark colors pass through unchanged.
fn dim_for_text_contrast(c: &Color) -> Color {
    const MAX_LUMINANCE: f32 = 90.0;
    let luminance = luminance(c);
    if luminance <= MAX_LUMINANCE {
        return c.clone();
    }
    let scale = MAX_LUMINANCE / luminance;
    Color::new(
        (c.r as f32 * scale) as u8,
        (c.g as f32 * scale) as u8,
        (c.b as f32 * scale) as u8,
    )
}

pub fn get_background_style(colors: Option<&[Color]>) -> String {
    if let Some(colors) = colors
        && !colors.is_empty()
    {
        let bg_color = dim_for_text_contrast(&colors[0]);
        let mut bg_image_parts = Vec::new();
        let positions = [
            "0% 0%",
            "100% 0%",
            "100% 100%",
            "0% 100%",
            "50% 50%",
            "25% 0%",
            "75% 100%",
        ];
        for (i, c) in colors.iter().skip(1).enumerate().take(positions.len()) {
            let pos = positions[i];
            let c = dim_for_text_contrast(c);
            bg_image_parts.push(format!(
                "radial-gradient(circle at {}, rgba({}, {}, {}, 0.8) 0%, transparent 80%)",
                pos, c.r, c.g, c.b
            ));
        }

        if bg_image_parts.is_empty() {
            return format!(
                "background-color: rgb({}, {}, {}); background-image: none;",
                bg_color.r, bg_color.g, bg_color.b
            );
        } else {
            return format!(
                "background-color: rgb({}, {}, {}); background-image: {};",
                bg_color.r,
                bg_color.g,
                bg_color.b,
                bg_image_parts.join(", ")
            );
        }
    }
    "background-color: var(--color-black); background-image: none;".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dim_for_text_contrast_dims_bright_colors() {
        let dimmed = dim_for_text_contrast(&Color::new(240, 180, 220));
        let luminance =
            0.2126 * dimmed.r as f32 + 0.7152 * dimmed.g as f32 + 0.0722 * dimmed.b as f32;
        assert!(luminance <= 90.0);
        assert!(dimmed.r > dimmed.g && dimmed.b > dimmed.g);
    }

    #[test]
    fn dim_for_text_contrast_keeps_dark_colors() {
        let dark = Color::new(40, 20, 60);
        assert_eq!(dim_for_text_contrast(&dark), dark);
    }
}
