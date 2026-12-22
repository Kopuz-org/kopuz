//! A cover blurred for use behind the sheet, keyed like `palette` so one blur serves every view.

use std::collections::VecDeque;
use std::hash::{Hash, Hasher};
use std::io::BufReader;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::{App, Asset, Global, ImageCacheError, ImageSource, ImgResourceLoader, RenderImage};
use image::AnimationDecoder as _;

/// Decoded frames of an animated GIF backdrop, with cumulative timing.
#[derive(Clone)]
struct AnimatedGifFrames {
    frames: Vec<(Arc<RenderImage>, Duration)>,
    total: Duration,
}

#[derive(Clone, Hash, PartialEq, Eq)]
struct GifKey {
    path: PathBuf,
    blur: u8,
}

enum AnimatedGifBackdrop {}

impl Asset for AnimatedGifBackdrop {
    type Source = GifKey;
    type Output = Result<Arc<AnimatedGifFrames>, ImageCacheError>;

    #[expect(clippy::manual_async_fn, reason = "the Send future must not hold App")]
    fn load(source: GifKey, _: &mut App) -> impl Future<Output = Self::Output> + Send + 'static {
        async move { decode_gif(&source.path, source.blur) }
    }
}

fn decode_gif(path: &PathBuf, blur: u8) -> Result<Arc<AnimatedGifFrames>, ImageCacheError> {
    let file = std::fs::File::open(path).map_err(|err| {
        ImageCacheError::Asset(format!("failed to read gif backdrop: {err}").into())
    })?;
    let decoder = image::codecs::gif::GifDecoder::new(BufReader::new(file))
        .map_err(|err| ImageCacheError::Asset(format!("invalid gif backdrop: {err}").into()))?;
    let sigma = f32::from(blur.min(100)) * 0.25;
    let mut frames = Vec::new();
    let mut total = Duration::ZERO;
    for raw in decoder.into_frames().take(120) {
        let raw =
            raw.map_err(|err| ImageCacheError::Asset(format!("gif decode error: {err}").into()))?;
        let (num, den) = raw.delay().numer_denom_ms();
        let delay_ms = num.checked_div(den).map_or(100, |ms| ms.max(20));
        let delay = Duration::from_millis(u64::from(delay_ms));
        let mut rgba = raw.into_buffer();
        if rgba.width() == 0 || rgba.height() == 0 {
            continue;
        }
        if sigma > 0.0 {
            rgba = image::imageops::blur(&rgba, sigma);
        }
        // GPUI expects BGRA pixel order inside RenderImage.
        for px in rgba.pixels_mut() {
            px.0.swap(0, 2);
        }
        let image = Arc::new(RenderImage::new(vec![image::Frame::new(rgba)]));
        frames.push((image, delay));
        total += delay;
    }
    if frames.is_empty() {
        return Err(ImageCacheError::Asset("empty gif backdrop".into()));
    }
    Ok(Arc::new(AnimatedGifFrames { frames, total }))
}

struct GifClock {
    started: Instant,
    elapsed_before_pause: Duration,
    paused: bool,
    scheduled: bool,
}

impl Default for GifClock {
    fn default() -> Self {
        Self {
            started: Instant::now(),
            elapsed_before_pause: Duration::ZERO,
            paused: false,
            scheduled: false,
        }
    }
}

/// Decoded GIF backdrops kept in GPU memory at once.
const KEPT_GIFS: usize = 2;

#[derive(Default)]
struct GifBackdrops(VecDeque<GifKey>);
impl Global for GifBackdrops {}

/// Whether `source` points at a local `.gif` file (played frame-by-frame without crossfade).
pub fn is_gif_source(source: &ImageSource) -> bool {
    is_gif_path(source).is_some()
}

fn is_gif_path(source: &ImageSource) -> Option<PathBuf> {
    let ImageSource::Resource(gpui_kit::Resource::Path(path)) = source else {
        return None;
    };
    let is_gif = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("gif"));
    is_gif.then(|| path.as_ref().to_path_buf())
}

/// Blurred backdrops kept at once. Small on purpose: these are decoded pixels the sweep cannot reach.
const KEPT: usize = 4;

#[derive(Clone)]
struct BlurKey {
    image: Arc<RenderImage>,
    sigma_hundredths: u32,
}

impl Hash for BlurKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.image.id.hash(state);
        self.sigma_hundredths.hash(state);
    }
}

/// One blurred cover; GPUI's asset cache keys it and dedupes it, as it does the palette.
enum BlurredBackdrop {}

impl Asset for BlurredBackdrop {
    type Source = BlurKey;
    type Output = Result<Arc<RenderImage>, ImageCacheError>;

    #[expect(clippy::manual_async_fn, reason = "the Send future must not hold App")]
    fn load(source: BlurKey, _: &mut App) -> impl Future<Output = Self::Output> + Send + 'static {
        async move { blur_image(&source.image, source.sigma_hundredths) }
    }
}

fn blur_image(
    image: &RenderImage,
    sigma_hundredths: u32,
) -> Result<Arc<RenderImage>, ImageCacheError> {
    let size = image.size(0);
    if size.width.0 <= 0 || size.height.0 <= 0 {
        return Err(ImageCacheError::Asset("empty backdrop image".into()));
    }
    let bytes = image.as_bytes(0).unwrap_or_default().to_vec();
    let pixels = image::RgbaImage::from_raw(size.width.0 as u32, size.height.0 as u32, bytes)
        .ok_or_else(|| ImageCacheError::Asset("invalid backdrop image".into()))?;
    // GPUI stores BGRA; the blur treats each channel independently and preserves that order.
    let blurred = image::imageops::blur(&pixels, sigma_hundredths as f32 / 100.);
    Ok(Arc::new(RenderImage::new(vec![image::Frame::new(blurred)])))
}

#[derive(Default)]
struct Backdrops(VecDeque<BlurKey>);
impl Global for Backdrops {}

/// Blur in displayed pixels, reusing the source decoder and keeping only a few processed backdrops.
pub fn blurred_backdrop(source: ImageSource, radius: u8) -> ImageSource {
    if radius == 0 {
        return source;
    }
    ImageSource::from(move |window: &mut gpui_kit::Window, cx: &mut App| {
        let image = match &source {
            ImageSource::Resource(resource) => window.use_asset::<ImgResourceLoader>(resource, cx),
            ImageSource::Custom(load) => load(window, cx),
            ImageSource::Render(image) => Some(Ok(image.clone())),
            ImageSource::Image(image) => image.clone().use_render_image(window, cx).map(Ok),
        }?;
        let image = match image {
            Ok(image) => image,
            Err(error) => return Some(Err(error)),
        };
        let size = image.size(0);
        let viewport = window.viewport_size();
        let scale = (f32::from(viewport.width) / size.width.0.max(1) as f32)
            .max(f32::from(viewport.height) / size.height.0.max(1) as f32)
            .max(f32::EPSILON);
        let key = BlurKey {
            image,
            sigma_hundredths: (f32::from(radius.min(100)) / scale * 100.).round() as u32,
        };
        let cached = &mut cx.default_global::<Backdrops>().0;
        if let Some(index) = cached.iter().position(|old| {
            old.image.id == key.image.id && old.sigma_hundredths == key.sigma_hundredths
        }) {
            cached.remove(index);
        }
        cached.push_back(key.clone());
        let expired = (cached.len() > KEPT).then(|| cached.pop_front()).flatten();
        if let Some(expired) = expired {
            if let Some(Ok(image)) = window.get_asset::<BlurredBackdrop>(&expired, cx) {
                cx.drop_image(image, Some(window));
            }
            cx.remove_asset::<BlurredBackdrop>(&expired);
        }
        window.use_asset::<BlurredBackdrop>(&key, cx)
    })
}

/// The blurred backdrop as it stands this frame: `None` while it is still being read or blurred, `Some(None)` if it failed.
pub fn resolve_backdrop(
    source: ImageSource,
    radius: u8,
    window: &mut gpui_kit::Window,
    cx: &mut App,
) -> Option<Option<Arc<RenderImage>>> {
    if let Some(path) = is_gif_path(&source) {
        let key = GifKey { path, blur: radius };
        let expired = {
            let cached = &mut cx.default_global::<GifBackdrops>().0;
            if let Some(index) = cached.iter().position(|old| old == &key) {
                cached.remove(index);
            }
            cached.push_back(key.clone());
            (cached.len() > KEPT_GIFS)
                .then(|| cached.pop_front())
                .flatten()
        };
        if let Some(expired) = expired {
            if let Some(Ok(old)) = window.get_asset::<AnimatedGifBackdrop>(&expired, cx) {
                for (img, _) in &old.frames {
                    cx.drop_image(img.clone(), Some(window));
                }
            }
            cx.remove_asset::<AnimatedGifBackdrop>(&expired);
        }
        let loaded = window.use_asset::<AnimatedGifBackdrop>(&key, cx)?;
        let Ok(anim) = loaded else {
            return Some(None);
        };
        if anim.frames.len() <= 1 || anim.total.is_zero() {
            return Some(anim.frames.first().map(|(img, _)| img.clone()));
        }
        let (battery_saver, frame_cap, motion_off) = {
            let layout = crate::layout(cx);
            (
                layout.interface.battery_saver,
                layout.interface.frame_cap,
                layout.motion == crate::layout::Motion::Off,
            )
        };
        let paused_for_battery = cx.reduce_motion()
            || motion_off
            || (battery_saver
                && (!window.is_window_active()
                    || !crate::PlayerModel::global(cx).read(cx).is_playing()));
        let clock = window.use_keyed_state("animated-gif-backdrop-clock", cx, |_, _| {
            GifClock::default()
        });
        let total_ms = anim.total.as_millis().max(1);
        let elapsed = {
            let mut now_elapsed = Duration::ZERO;
            clock.update(cx, |c, _| {
                if paused_for_battery {
                    if !c.paused {
                        c.elapsed_before_pause += c.started.elapsed();
                        c.paused = true;
                    }
                    now_elapsed = Duration::from_millis(
                        (c.elapsed_before_pause.as_millis() % total_ms) as u64,
                    );
                } else {
                    if c.paused {
                        c.started = Instant::now();
                        c.paused = false;
                    }
                    let total_elapsed = c.elapsed_before_pause + c.started.elapsed();
                    now_elapsed =
                        Duration::from_millis((total_elapsed.as_millis() % total_ms) as u64);
                }
            });
            now_elapsed
        };
        let mut cursor = Duration::ZERO;
        let mut chosen = &anim.frames[0];
        for frame in &anim.frames {
            cursor += frame.1;
            if elapsed < cursor {
                chosen = frame;
                break;
            }
        }
        if !paused_for_battery && !clock.read(cx).scheduled {
            let cap = frame_cap.interval().unwrap_or(Duration::ZERO);
            let wait = chosen.1.max(cap);
            let handle = clock.clone();
            clock.update(cx, |c, _| c.scheduled = true);
            window
                .spawn(cx, async move |cx| {
                    cx.background_executor().timer(wait).await;
                    let _ = cx.update(|window, cx| {
                        handle.update(cx, |c, _| c.scheduled = false);
                        window.refresh();
                    });
                })
                .detach();
        }
        return Some(Some(chosen.0.clone()));
    }
    let image = match blurred_backdrop(source, radius) {
        ImageSource::Resource(resource) => window.use_asset::<ImgResourceLoader>(&resource, cx),
        ImageSource::Custom(load) => load(window, cx),
        ImageSource::Render(image) => Some(Ok(image)),
        ImageSource::Image(image) => image.use_render_image(window, cx).map(Ok),
    }?;
    Some(image.ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blur_softens_edges_without_changing_dimensions_or_channel_order() {
        let pixels = image::RgbaImage::from_fn(21, 5, |x, _| {
            if x < 10 {
                image::Rgba([255, 0, 0, 255])
            } else {
                image::Rgba([0, 0, 0, 255])
            }
        });
        let source = RenderImage::new(vec![image::Frame::new(pixels)]);
        let blurred = blur_image(&source, 200).unwrap();
        assert_eq!(blurred.size(0), source.size(0));
        let pixel = &blurred.as_bytes(0).unwrap()[(2 * 21 + 10) * 4..][..4];
        assert!(pixel[0] > 0 && pixel[0] < 255);
        assert_eq!(&pixel[1..], &[0, 0, 255]);
        assert_eq!(source.as_bytes(0).unwrap()[(2 * 21 + 10) * 4], 0);
    }

    #[test]
    fn zero_blur_keeps_the_original_image_source() {
        let source = Arc::new(RenderImage::new(vec![image::Frame::new(
            image::RgbaImage::new(1, 1),
        )]));
        let ImageSource::Render(result) = blurred_backdrop(source.clone().into(), 0) else {
            panic!("zero blur should not process the source");
        };
        assert!(Arc::ptr_eq(&source, &result));
    }
}
