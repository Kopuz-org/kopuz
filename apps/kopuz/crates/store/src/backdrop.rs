//! A cover blurred for use behind the sheet, keyed like `palette` so one blur serves every view.

use std::collections::VecDeque;
use std::hash::{Hash, Hasher};
use std::io::BufReader;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, SyncSender, TryRecvError, sync_channel};
use std::time::{Duration, Instant};

use futures::StreamExt as _;
use gpui_kit::{
    App, Asset, EntityId, Global, ImageCacheError, ImageSource, ImgResourceLoader, RenderImage,
    Task,
};
use image::AnimationDecoder as _;

#[derive(Clone, PartialEq, Eq)]
struct GifKey {
    path: PathBuf,
    blur: u8,
}

/// Frames decoded ahead of the one on screen. A GIF is read as it plays, however long it is, so this is what it may hold.
const GIF_AHEAD: usize = 2;
/// How far playback may fall behind before it picks up from now instead of racing through what it missed.
const GIF_LAG: Duration = Duration::from_millis(250);

struct GifFrame {
    image: Arc<RenderImage>,
    delay: Duration,
}

/// What the decoder tells the app: another frame is waiting, or there will be no more.
enum GifNews {
    Frame,
    End(GifEnd),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum GifEnd {
    /// Some other picture, whatever its name says.
    NotGif,
    /// Not one good frame.
    Broken,
    /// Nothing left to decode: a single picture, or nobody is watching.
    Done,
}

/// Decode `key` round and round into `frames`, waiting while it is full; a damaged GIF loops over what comes before the damage.
fn decode_gif(key: &GifKey, frames: &SyncSender<GifFrame>, mut waiting: impl FnMut()) -> GifEnd {
    let mut first_round = true;
    loop {
        let decoder = std::fs::File::open(&key.path)
            .map_err(image::ImageError::IoError)
            .and_then(|file| image::codecs::gif::GifDecoder::new(BufReader::new(file)));
        let Ok(decoder) = decoder else {
            return match first_round {
                true => GifEnd::NotGif,
                false => GifEnd::Done,
            };
        };
        let mut good = 0;
        for frame in decoder.into_frames() {
            let frame = match frame {
                Ok(frame) => frame,
                Err(error) => {
                    if first_round {
                        tracing::warn!(%error, good, "the animated background is damaged");
                    }
                    break;
                }
            };
            let (num, den) = frame.delay().numer_denom_ms();
            let delay = num.checked_div(den).map_or(100, |ms| ms.max(20));
            let mut pixels = frame.into_buffer();
            if pixels.width() == 0 || pixels.height() == 0 {
                continue;
            }
            if key.blur > 0 {
                pixels = soften(&pixels, f32::from(key.blur.min(100)) * 0.25);
            }
            // GPUI expects BGRA pixel order inside RenderImage.
            for px in pixels.pixels_mut() {
                px.0.swap(0, 2);
            }
            let frame = GifFrame {
                image: Arc::new(RenderImage::new(vec![image::Frame::new(pixels)])),
                delay: Duration::from_millis(u64::from(delay)),
            };
            if frames.send(frame).is_err() {
                return GifEnd::Done;
            }
            waiting();
            good += 1;
        }
        match good {
            0 => return GifEnd::Broken,
            1 => return GifEnd::Done,
            _ => first_round = false,
        }
    }
}

/// The size a blurred frame is kept to; a sharp one keeps its own.
const SOFT_SIZE: (f32, f32) = (1280., 720.);

/// `pixels` blurred by `sigma`, on a picture as much smaller as the blur hides, so it keeps up with the frames.
fn soften(pixels: &image::RgbaImage, sigma: f32) -> image::RgbaImage {
    let (width, height) = (pixels.width() as f32, pixels.height() as f32);
    let shrink = (sigma / 2.)
        .max((width / SOFT_SIZE.0).min(height / SOFT_SIZE.1))
        .max(1.);
    if shrink <= 1. {
        return image::imageops::blur(pixels, sigma);
    }
    let side = |full: f32| ((full / shrink).round() as u32).max(1);
    let small = image::imageops::thumbnail(pixels, side(width), side(height));
    // Shrinking and stretching back blur a little by themselves, a quarter of a pixel's variance.
    let rest = (sigma / shrink).powi(2) - 0.25;
    match rest > 0.1 {
        true => image::imageops::blur(&small, rest.sqrt()),
        false => small,
    }
}

/// The animated background as it plays: the frame on screen, and a decoder kept a few frames ahead of it.
struct GifPlayer {
    key: GifKey,
    frames: Receiver<GifFrame>,
    shown: Option<Arc<RenderImage>>,
    /// The frame before, whose texture a window that has not drawn since may still show.
    left: Option<Arc<RenderImage>>,
    /// When `shown` has had its time; `None` until this GIF's own first frame is up.
    due: Option<Instant>,
    /// Playback has caught up with the decoder, so the next frame has to wake the views itself.
    starved: bool,
    /// The views that drew it since they were last woken, and those with a redraw on the way.
    viewers: Vec<EntityId>,
    scheduled: Vec<EntityId>,
    end: Option<GifEnd>,
    _news: Task<()>,
}

#[derive(Default)]
struct GifBackdrop(Option<GifPlayer>);
impl Global for GifBackdrop {}

impl GifPlayer {
    /// Starts decoding `key`, with `shown` up until its first frame is ready.
    fn start(key: GifKey, shown: Option<Arc<RenderImage>>, cx: &mut App) -> Self {
        let (send, frames) = sync_channel(GIF_AHEAD);
        let (news, mut heard) = futures::channel::mpsc::unbounded();
        // A thread of its own: it sleeps in `send` whenever playback is paused.
        let decoder = std::thread::Builder::new().name("gif-backdrop".into());
        let spawned = decoder.spawn({
            let (key, news) = (key.clone(), news.clone());
            move || {
                let end = decode_gif(&key, &send, || {
                    news.unbounded_send(GifNews::Frame).ok();
                });
                news.unbounded_send(GifNews::End(end)).ok();
            }
        });
        if let Err(error) = spawned {
            tracing::warn!(%error, "could not start decoding the animated background");
            news.unbounded_send(GifNews::End(GifEnd::Broken)).ok();
        }
        let news = cx.spawn(async move |cx| {
            while let Some(news) = heard.next().await {
                cx.update(|cx| {
                    let Some(player) = cx.global_mut::<GifBackdrop>().0.as_mut() else {
                        return;
                    };
                    let ended = match news {
                        GifNews::Frame => false,
                        GifNews::End(end) => {
                            player.end = Some(end);
                            true
                        }
                    };
                    if std::mem::take(&mut player.starved) || ended {
                        for view in std::mem::take(&mut player.viewers) {
                            cx.notify(view);
                        }
                    }
                });
            }
        });
        Self {
            key,
            frames,
            shown,
            left: None,
            due: None,
            starved: true,
            viewers: Vec::new(),
            scheduled: Vec::new(),
            end: None,
            _news: news,
        }
    }

    /// Move on to the frame due at `now`, and return the one nothing shows any more.
    fn advance(&mut self, now: Instant, paused: bool) -> Option<Arc<RenderImage>> {
        let on_screen = self.shown.clone();
        // The first frame shows even while paused, so there is a background at all.
        while self.due.is_none_or(|due| !paused && now >= due) {
            match self.frames.try_recv() {
                Ok(frame) => {
                    self.shown = Some(frame.image);
                    let next = self.due.unwrap_or(now) + frame.delay;
                    self.due = Some(match next + GIF_LAG < now {
                        true => now + frame.delay,
                        false => next,
                    });
                }
                Err(TryRecvError::Empty) => {
                    self.starved = true;
                    break;
                }
                Err(TryRecvError::Disconnected) => break,
            }
        }
        let moved = match (&on_screen, &self.shown) {
            (Some(old), Some(new)) => !Arc::ptr_eq(old, new),
            _ => false,
        };
        moved
            .then(|| std::mem::replace(&mut self.left, on_screen))
            .flatten()
    }

    fn pictures(&mut self) -> impl Iterator<Item = Arc<RenderImage>> + use<> {
        self.shown.take().into_iter().chain(self.left.take())
    }
}

/// Stop the animated background and give back what it holds; a no-op when none is playing.
pub fn stop_gif_backdrop(window: &mut gpui_kit::Window, cx: &mut App) {
    if cx
        .try_global::<GifBackdrop>()
        .is_none_or(|gif| gif.0.is_none())
    {
        return;
    }
    if let Some(mut player) = cx.global_mut::<GifBackdrop>().0.take() {
        for picture in player.pictures() {
            cx.drop_image(picture, Some(window));
        }
    }
}

/// The frame of the GIF at `key` to draw now: `None` while the first is being decoded, and the end if it has nothing to show.
fn play_gif(
    key: GifKey,
    window: &mut gpui_kit::Window,
    cx: &mut App,
) -> Option<Result<Arc<RenderImage>, GifEnd>> {
    let layout = crate::layout(cx);
    let frame_cap = layout.interface.frame_cap;
    let paused = cx.reduce_motion()
        || layout.motion == crate::layout::Motion::Off
        || crate::is_idle_throttled(window, cx);

    let mut dropped = Vec::new();
    let playing = cx.default_global::<GifBackdrop>().0.take();
    let mut player = match playing {
        Some(player) if player.key == key => player,
        other => {
            let shown = other.and_then(|mut old| {
                dropped.extend(old.left.take());
                old.shown.take()
            });
            GifPlayer::start(key, shown, cx)
        }
    };
    let now = Instant::now();
    dropped.extend(player.advance(now, paused));
    if let Some(end @ (GifEnd::NotGif | GifEnd::Broken)) = player.end {
        dropped.extend(player.pictures());
        cx.global_mut::<GifBackdrop>().0 = Some(player);
        for picture in dropped {
            cx.drop_image(picture, Some(window));
        }
        return Some(Err(end));
    }
    // Woken by itself, since a window refresh would rebuild every cached view beside it.
    let view = window.current_view();
    if !player.viewers.contains(&view) {
        player.viewers.push(view);
    }
    let still = player.end == Some(GifEnd::Done);
    if !paused && !still && !player.starved && !player.scheduled.contains(&view) {
        player.scheduled.push(view);
        let due = player.due.unwrap_or(now).saturating_duration_since(now);
        let wait = due.max(frame_cap.interval().unwrap_or_default());
        cx.spawn(async move |cx| {
            cx.background_executor().timer(wait).await;
            cx.update(|cx| {
                if let Some(player) = cx.default_global::<GifBackdrop>().0.as_mut() {
                    player.scheduled.retain(|waiting| *waiting != view);
                }
                cx.notify(view);
            });
        })
        .detach();
    }
    let shown = player.shown.clone();
    cx.global_mut::<GifBackdrop>().0 = Some(player);
    for picture in dropped {
        cx.drop_image(picture, Some(window));
    }
    shown.map(Ok)
}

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
        match play_gif(GifKey { path, blur: radius }, window, cx) {
            None => return None,
            Some(Ok(frame)) => return Some(Some(frame)),
            Some(Err(GifEnd::NotGif)) => {}
            Some(Err(_)) => return Some(None),
        }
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

    /// A GIF of `frames` solid 16x9 pictures, each a different grey, in a file of its own.
    fn gif(name: &str, frames: u8) -> PathBuf {
        let path = std::env::temp_dir().join(format!("kopuz-{}-{name}.gif", std::process::id()));
        let mut encoder =
            image::codecs::gif::GifEncoder::new(std::fs::File::create(&path).unwrap());
        for grey in 0..frames {
            let shade = image::Rgba([grey, grey, grey, 255]);
            let pixels = image::RgbaImage::from_pixel(16, 9, shade);
            let delay = image::Delay::from_numer_denom_ms(100, 1);
            encoder
                .encode_frame(image::Frame::from_parts(pixels, 0, 0, delay))
                .unwrap();
        }
        path
    }

    /// The first `count` greys decoded, and how the decoder ended once nobody listened.
    fn decoded(path: &std::path::Path, count: usize) -> (Vec<u8>, GifEnd) {
        let (send, frames) = sync_channel(GIF_AHEAD);
        let key = GifKey {
            path: path.to_path_buf(),
            blur: 0,
        };
        let decoder = std::thread::spawn(move || decode_gif(&key, &send, || {}));
        let greys = frames
            .iter()
            .take(count)
            .map(|frame| frame.image.as_bytes(0).unwrap()[0])
            .collect();
        drop(frames);
        (greys, decoder.join().unwrap())
    }

    #[test]
    fn a_long_gif_plays_every_frame_before_it_starts_over() {
        let path = gif("long", 200);
        let (greys, end) = decoded(&path, 203);
        std::fs::remove_file(&path).unwrap();
        assert_eq!(greys, (0..200).chain(0..3).collect::<Vec<u8>>());
        assert_eq!(end, GifEnd::Done);
    }

    #[test]
    fn a_cut_off_gif_loops_over_its_good_frames() {
        let path = gif("cut", 30);
        let bytes = std::fs::read(&path).unwrap();
        std::fs::write(&path, &bytes[..bytes.len() * 2 / 3]).unwrap();
        let (greys, _) = decoded(&path, 60);
        std::fs::remove_file(&path).unwrap();
        let again = greys.iter().skip(1).position(|grey| *grey == 0).unwrap() + 1;
        assert!((10..30).contains(&again), "looped after {again}");
        assert_eq!(greys[..again], greys[again..again * 2]);
    }

    #[test]
    fn what_is_not_a_gif_or_has_no_frames_says_so() {
        let path = gif("not", 1);
        assert_eq!(decoded(&path, 9), (vec![0], GifEnd::Done));
        std::fs::write(&path, b"\x89PNG\r\n\x1a\n").unwrap();
        assert_eq!(decoded(&path, 1), (vec![], GifEnd::NotGif));
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn a_frame_blurred_small_looks_like_one_blurred_whole() {
        let checks = image::RgbaImage::from_fn(270, 180, |x, y| match (x / 45 + y / 45) % 2 {
            0 => image::Rgba([255, 255, 255, 255]),
            _ => image::Rgba([0, 0, 0, 255]),
        });
        for sigma in [2.5, 5., 15.] {
            let small = soften(&checks, sigma);
            assert!(small.width() < checks.width());
            let filter = image::imageops::FilterType::Triangle;
            let back = image::imageops::resize(&small, 270, 180, filter);
            let whole = image::imageops::blur(&checks, sigma);
            let worst = back.pixels().zip(whole.pixels());
            let worst = worst.map(|(a, b)| a.0[0].abs_diff(b.0[0])).max().unwrap();
            assert!(worst < 12, "sigma {sigma}: {worst} apart");
        }
    }

    #[test]
    fn playback_follows_the_clock_and_a_pause_holds_the_frame() {
        let (send, frames) = sync_channel(8);
        let pictures: Vec<_> = (0..8)
            .map(|_| {
                let pixels = image::RgbaImage::new(1, 1);
                Arc::new(RenderImage::new(vec![image::Frame::new(pixels)]))
            })
            .collect();
        let delay = Duration::from_millis(100);
        for image in &pictures {
            let image = image.clone();
            send.send(GifFrame { image, delay }).unwrap();
        }
        let mut player = GifPlayer {
            key: GifKey {
                path: PathBuf::new(),
                blur: 0,
            },
            frames,
            shown: None,
            left: None,
            due: None,
            starved: false,
            viewers: Vec::new(),
            scheduled: Vec::new(),
            end: None,
            _news: Task::ready(()),
        };
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let shows = |player: &GifPlayer, index: usize| {
            Arc::ptr_eq(player.shown.as_ref().unwrap(), &pictures[index])
        };
        assert!(player.advance(at(0), true).is_none());
        assert!(shows(&player, 0));
        player.advance(at(150), true);
        assert!(shows(&player, 0));
        assert!(player.advance(at(150), false).is_none());
        assert!(shows(&player, 1));
        // Two frames came due: the one never drawn is skipped, and the one before last can go.
        let gone = player.advance(at(310), false).unwrap();
        assert!(shows(&player, 3) && Arc::ptr_eq(&gone, &pictures[0]));
        // A long pause does not make it race to catch up.
        player.advance(at(5000), false);
        assert!(shows(&player, 4));
        assert_eq!(player.due, Some(at(5100)));
    }
}
