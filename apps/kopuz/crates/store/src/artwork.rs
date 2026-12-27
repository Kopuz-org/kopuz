use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::io::Cursor;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

struct LoadedArtwork {
    key: ArtworkKey,
    image: Arc<Image>,
    encoded: usize,
    decoded: u64,
}

static LOADED_ARTWORK: Mutex<Vec<LoadedArtwork>> = Mutex::new(Vec::new());

use api::{ArtworkRef, ArtworkRequest, ArtworkTarget};
use gpui_kit::{
    App, Asset, Image, ImageCacheError, ImageFormat, ImageSource, Pixels, RenderImage, Window,
};
use image::{DynamicImage, ImageDecoder as _, imageops::FilterType};
use link::Link;

/// One cover at one size; `version` changes exactly when the picture would, so a hit caches forever.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ArtworkKey {
    pub target: ArtworkTarget,
    pub version: u64,
    pub hq: bool,
}

impl ArtworkKey {
    pub fn new(artwork: &ArtworkRef, hq: bool) -> Self {
        Self {
            target: artwork.target.clone(),
            version: artwork.version,
            hq,
        }
    }
}

/// Fetches cover bytes through the daemon; GPUI's asset cache keys, dedupes and decodes them.
pub enum ArtworkBytes {}

impl Asset for ArtworkBytes {
    type Source = ArtworkKey;
    type Output = Result<Arc<Image>, api::ApiError>;

    fn load(
        source: Self::Source,
        cx: &mut App,
    ) -> impl Future<Output = Self::Output> + Send + 'static {
        let hq = source.hq;
        let target = source.target.clone();
        let call = Link::global(cx)
            .call(move |api| async move { api.artwork(ArtworkRequest { target, hq }).await });
        async move {
            let span = tracing::debug_span!("artwork.load", hq);
            let _entered = span.enter();
            let data = call.await?;
            let encoded = data.bytes.len();
            let (width, height) = probe_size(&data.bytes).unwrap_or((0, 0));
            let decoded = u64::from(width) * u64::from(height) * 4;
            profile::artwork::loaded(encoded, width, height);
            let image = Arc::new(Image::from_bytes(
                image_format(&data.content_type),
                data.bytes,
            ));
            if let Ok(mut pending) = LOADED_ARTWORK.lock() {
                pending.push(LoadedArtwork {
                    key: source,
                    image: image.clone(),
                    encoded,
                    decoded,
                });
            }
            Ok(image)
        }
    }
}

/// A cover's encoded thumbnail: the copy a view already holds if there is one, else a fetch of it.
pub(crate) fn thumbnail_bytes(
    key: &ArtworkKey,
    cx: &mut App,
) -> impl Future<Output = Option<Vec<u8>>> + Send + 'static + use<> {
    let resident = cx
        .fetch_asset::<ArtworkBytes>(key)
        .and_then(Result::ok)
        .map(|image| image.bytes.clone());
    let call = resident.is_none().then(|| {
        let target = key.target.clone();
        Link::global(cx)
            .call(move |api| async move { api.artwork(ArtworkRequest { target, hq: false }).await })
    });
    async move {
        match resident {
            Some(bytes) => Some(bytes),
            None => call?.await.ok().map(|data| data.bytes),
        }
    }
}

/// The decoded dimensions, read from the header rather than by decoding the whole picture.
fn probe_size(bytes: &[u8]) -> Option<(u32, u32)> {
    image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?
        .into_dimensions()
        .ok()
}

/// Device-pixel edges a small cover is decoded at, so it uploads a fraction of the thumbnail.
const EDGES: [u32; 4] = [64, 128, 192, 256];

/// The edge to decode a cover drawn `size` wide at, or `None` past [`EDGES`] to keep it whole.
pub fn decode_edge(size: Pixels, window: &Window) -> Option<u32> {
    let device = size.as_f32() * window.scale_factor();
    EDGES.into_iter().find(|edge| *edge as f32 >= device)
}

/// A fetched cover at one decode edge; keyed by the image's id, never by its bytes.
#[derive(Clone)]
pub struct Shrink {
    image: Arc<Image>,
    edge: u32,
}

impl Hash for Shrink {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.image.id.hash(state);
        self.edge.hash(state);
    }
}

impl PartialEq for Shrink {
    fn eq(&self, other: &Self) -> bool {
        self.image.id == other.image.id && self.edge == other.edge
    }
}

impl Eq for Shrink {}

/// Decodes a cover off the UI thread with its short side cut to the edge.
pub enum ShrunkCover {}

impl Asset for ShrunkCover {
    type Source = Shrink;
    type Output = Result<Arc<RenderImage>, ImageCacheError>;

    fn load(
        source: Self::Source,
        cx: &mut App,
    ) -> impl Future<Output = Self::Output> + Send + 'static {
        let renderer = cx.svg_renderer();
        async move {
            match shrink(&source.image, source.edge) {
                Some(rendered) => Ok(Arc::new(rendered)),
                None => source.image.to_image_data(renderer).map_err(Into::into),
            }
        }
    }
}

/// `None` for a format only GPUI's own decoder reads, such as an animated GIF or an SVG.
fn shrink(image: &Image, edge: u32) -> Option<RenderImage> {
    let format = match image.format {
        ImageFormat::Jpeg => image::ImageFormat::Jpeg,
        ImageFormat::Png => image::ImageFormat::Png,
        ImageFormat::Webp => image::ImageFormat::WebP,
        _ => return None,
    };
    let mut decoder = image::ImageReader::with_format(Cursor::new(&image.bytes), format)
        .into_decoder()
        .ok()?;
    let orientation = decoder.orientation().ok()?;
    let mut picture = DynamicImage::from_decoder(decoder).ok()?;
    picture.apply_orientation(orientation);
    let (width, height) = (picture.width(), picture.height());
    let short = width.min(height);
    if short > edge {
        let scale = edge as f32 / short as f32;
        let fit = |side: u32| ((side as f32 * scale).round() as u32).max(1);
        picture = picture.resize_exact(fit(width), fit(height), FilterType::Triangle);
    }
    Some(crate::ambient::frame(picture.into_rgba8()))
}

/// The cover's drawable texture at `edge`, falling back to a whole decode if the shrink failed.
fn rendered(
    key: &ArtworkKey,
    image: &Arc<Image>,
    edge: Option<u32>,
    window: &mut Window,
    cx: &mut App,
) -> Option<Arc<RenderImage>> {
    let Some(edge) = edge else {
        return image.clone().use_render_image(window, cx);
    };
    Residents::record_edge(key, edge, cx);
    let source = Shrink {
        image: image.clone(),
        edge,
    };
    match window.use_asset::<ShrunkCover>(&source, cx)? {
        Ok(rendered) => Some(rendered),
        Err(_) => image.clone().use_render_image(window, cx),
    }
}

/// An `img()` source for a row's artwork; `hq` asks for the full-size picture rather than a thumbnail.
pub fn artwork_source(artwork: &ArtworkRef, hq: bool) -> ImageSource {
    artwork_source_at(artwork, hq, None)
}

/// [`artwork_source`] decoded at `edge` (see [`decode_edge`]) for a cover drawn small.
pub fn artwork_source_at(artwork: &ArtworkRef, hq: bool, edge: Option<u32>) -> ImageSource {
    let key = ArtworkKey::new(artwork, hq);
    ImageSource::Custom(Arc::new(move |window: &mut Window, cx: &mut App| {
        let result = match window.use_asset::<ArtworkBytes>(&key, cx) {
            Some(Ok(image)) => {
                cx.default_global::<Residents>().failed.remove(&key);
                if let Some(rendered) = rendered(&key, &image, edge, window, cx) {
                    if Residents::touch(&key, &image, edge, cx) {
                        // The cover fading this in learns it was drawn on the next frame, so ask for one.
                        window.request_animation_frame();
                    }
                    return Some(Ok(rendered));
                }
                None
            }
            Some(Err(error)) => {
                if cx
                    .default_global::<Residents>()
                    .fail(&key, error.code, Instant::now())
                {
                    // The cover's fallback shows once its frame learns the picture failed.
                    window.request_animation_frame();
                }
                Some(Err(ImageCacheError::Asset(error.to_string().into())))
            }
            None => None,
        };
        // Keep the last decoded cover until its replacement has both fetched and decoded.
        if let Some((previous, image)) = cx.default_global::<Residents>().previous(&key) {
            Residents::touch(&previous, &image, edge, cx);
            if let Some(rendered) = rendered(&previous, &image, edge, window, cx) {
                return Some(Ok(rendered));
            }
        }
        result
    }))
}

/// Warms the existing byte and decoded-image caches before a row enters the viewport.
pub fn prefetch_artwork(
    artwork: &ArtworkRef,
    edge: Option<u32>,
    window: &mut Window,
    cx: &mut App,
) {
    let key = ArtworkKey::new(artwork, false);
    if let Some(Ok(image)) = window.use_asset::<ArtworkBytes>(&key, cx)
        && rendered(&key, &image, edge, window, cx).is_some()
    {
        Residents::touch(&key, &image, edge, cx);
    }
}

/// Long past any cover's fade-in, after which its arrival is forgotten and it counts as settled.
const ARRIVAL_KEPT: Duration = Duration::from_secs(2);

/// Where a cover stands in its first appearance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arrival {
    /// Nothing drawable yet.
    Waiting,
    /// First drawn at this instant.
    Since(Instant),
    /// Drawn long enough ago, failed, or standing in for an older version: nothing to fade.
    Settled,
}

/// How many decoded covers to keep. A screenful is a few dozen; this is several screens of scrollback.
const BUDGET: usize = 256;

/// `KOPUZ_ARTWORK_BUDGET` overrides it, which is how the sweep gets tested without scrolling a library.
fn budget() -> usize {
    std::env::var("KOPUZ_ARTWORK_BUDGET")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(BUDGET)
}

/// The covers currently decoded, so the oldest can be released once the budget is passed.
///
/// GPUI caches an image in three places at once and frees none of them on its own: the fetched
/// bytes in the asset cache, the decoded RGBA in the image cache, and the texture in the window's
/// sprite atlas. Dropping the element does not drop any of them.
#[derive(Default)]
pub struct Residents {
    live: HashMap<ArtworkKey, Resident>,
    // Per target and size, the version drawn last: what stands in while a newer one loads.
    latest: HashMap<(ArtworkTarget, bool), ArtworkKey>,
    failed: HashMap<ArtworkKey, Failure>,
    // When each cover was first drawn, while that is recent enough to still be fading in.
    arrived: HashMap<ArtworkKey, Instant>,
    clock: u64,
    // A sweep is waiting for its redraw, so the next heartbeat does not start another.
    sweeping: bool,
}

#[derive(Default)]
struct Failure {
    retry_at: Option<Instant>,
    attempts: u32,
}

struct Resident {
    image: Arc<Image>,
    used: u64,
    /// Each decode edge it was drawn at, whose textures go with it.
    edges: Vec<u32>,
    encoded: usize,
    decoded: u64,
    drawn: bool,
}

impl gpui_kit::Global for Residents {}

impl Residents {
    fn drain_loaded(&mut self) {
        let pending = match LOADED_ARTWORK.lock() {
            Ok(mut pending) if !pending.is_empty() => std::mem::take(&mut *pending),
            _ => return,
        };
        let clock = self.clock;
        for entry in pending {
            self.live
                .entry(entry.key)
                .and_modify(|resident| {
                    resident.image = entry.image.clone();
                    resident.encoded = entry.encoded;
                    resident.decoded = entry.decoded;
                })
                .or_insert_with(|| Resident {
                    image: entry.image,
                    used: clock,
                    edges: Vec::new(),
                    encoded: entry.encoded,
                    decoded: entry.decoded,
                    drawn: false,
                });
        }
    }

    fn previous(&self, key: &ArtworkKey) -> Option<(ArtworkKey, Arc<Image>)> {
        let old = self
            .latest
            .get(&(key.target.clone(), key.hq))
            .filter(|old| *old != key)?;
        let resident = self.live.get(old)?;
        Some((old.clone(), resident.image.clone()))
    }

    /// Whether `key` is drawn for the first time, which is when it starts fading in.
    fn record(
        &mut self,
        key: &ArtworkKey,
        image: &Arc<Image>,
        edge: Option<u32>,
        now: Instant,
    ) -> bool {
        self.clock += 1;
        let clock = self.clock;
        let first = !self.live.get(key).is_some_and(|resident| resident.drawn);
        let replaces = self.previous(key).is_some();
        if first && !replaces {
            self.arrived
                .retain(|_, at| now.saturating_duration_since(*at) < ARRIVAL_KEPT);
            self.arrived.insert(key.clone(), now);
        }
        let resident = self.live.entry(key.clone()).or_insert_with(|| Resident {
            image: image.clone(),
            used: clock,
            edges: Vec::new(),
            encoded: image.bytes.len(),
            decoded: 0,
            drawn: true,
        });
        resident.used = clock;
        resident.drawn = true;
        if let Some(edge) = edge
            && !resident.edges.contains(&edge)
        {
            resident.edges.push(edge);
        }
        self.latest
            .insert((key.target.clone(), key.hq), key.clone());
        first
    }

    fn forget(&mut self, key: &ArtworkKey) -> Option<Resident> {
        let slot = (key.target.clone(), key.hq);
        if self.latest.get(&slot) == Some(key) {
            self.latest.remove(&slot);
        }
        self.arrived.remove(key);
        self.live.remove(key)
    }

    fn arrival_of(&self, key: &ArtworkKey) -> Arrival {
        if let Some(at) = self.arrived.get(key) {
            return Arrival::Since(*at);
        }
        if self.live.get(key).is_some_and(|resident| resident.drawn)
            || self.failed.contains_key(key)
            || self.previous(key).is_some()
        {
            return Arrival::Settled;
        }
        Arrival::Waiting
    }

    /// How far into its first appearance `artwork` is, for a cover that fades in rather than pops.
    pub fn arrival(artwork: &ArtworkRef, hq: bool, cx: &App) -> Arrival {
        cx.try_global::<Self>()
            .map_or(Arrival::Waiting, |residents| {
                residents.arrival_of(&ArtworkKey::new(artwork, hq))
            })
    }

    fn fail(&mut self, key: &ArtworkKey, code: api::ErrorCode, now: Instant) -> bool {
        use api::ErrorCode::{DaemonGone, SourceUnreachable};

        let failure = self.failed.entry(key.clone()).or_default();
        if failure.retry_at.is_some() {
            return false;
        }
        let first = failure.attempts == 0;
        if matches!(code, DaemonGone | SourceUnreachable) {
            let delay = match failure.attempts {
                0 => 5,
                1 => 15,
                _ => 60,
            };
            failure.retry_at = Some(now + Duration::from_secs(delay));
        }
        failure.attempts = failure.attempts.saturating_add(1);
        first
    }

    fn due(&mut self, now: Instant) -> Vec<ArtworkKey> {
        self.failed
            .iter_mut()
            .filter_map(|(key, failure)| {
                failure
                    .retry_at
                    .take_if(|at| *at <= now)
                    .map(|_| key.clone())
            })
            .collect()
    }

    fn retry(keys: Vec<ArtworkKey>, cx: &mut App) {
        for key in &keys {
            cx.remove_asset::<ArtworkBytes>(key);
            if !key.hq {
                cx.remove_asset::<crate::palette::CoverPalette>(key);
                crate::ambient::retry_failed(key, cx);
            }
        }
        if !keys.is_empty() {
            cx.refresh_windows();
        }
    }

    pub(crate) fn retry_failed(cx: &mut App) {
        let failed = std::mem::take(&mut cx.default_global::<Self>().failed);
        Self::retry(failed.into_keys().collect(), cx);
    }

    /// Records a requested decode edge before rendering finishes so eviction also drops pending shrunk covers.
    fn record_edge(key: &ArtworkKey, edge: u32, cx: &mut App) {
        let residents = cx.default_global::<Self>();
        residents.drain_loaded();
        if let Some(resident) = residents.live.get_mut(key)
            && !resident.edges.contains(&edge)
        {
            resident.edges.push(edge);
        }
    }

    /// Records that `key` was drawn this frame, and says whether it was the first.
    fn touch(key: &ArtworkKey, image: &Arc<Image>, edge: Option<u32>, cx: &mut App) -> bool {
        let residents = cx.default_global::<Self>();
        residents.drain_loaded();
        residents.record(key, image, edge, Instant::now())
    }

    /// Redraws every view, cached ones too, then releases the oldest covers that frame did not draw.
    pub fn sweep(window: &mut Window, cx: &mut App) {
        let residents = cx.default_global::<Self>();
        // Eviction alone makes the next draw retry, without fetching covers scrolled off screen.
        let due = residents.due(Instant::now());
        Self::retry(due, cx);
        let residents = cx.default_global::<Self>();
        residents.drain_loaded();
        let held = residents.live.len();
        profile::artwork::tracked(held);
        if held <= budget() || std::mem::replace(&mut residents.sweeping, true) {
            return;
        }
        window.refresh();
        window.on_next_frame(|window, cx| {
            let mark = cx.default_global::<Self>().clock;
            window.on_next_frame(move |window, cx| Self::release(mark, window, cx));
        });
    }

    fn release(mark: u64, window: &mut Window, cx: &mut App) {
        let residents = cx.default_global::<Self>();
        residents.drain_loaded();
        residents.sweeping = false;
        let doomed = residents.doomed(mark, budget());
        if doomed.is_empty() {
            return;
        }
        for key in doomed {
            let Some(resident) = cx.default_global::<Self>().forget(&key) else {
                continue;
            };
            if let Some(rendered) = resident.image.clone().get_render_image(window, cx) {
                cx.drop_image(rendered, Some(window));
            }
            for edge in resident.edges {
                let shrunk = Shrink {
                    image: resident.image.clone(),
                    edge,
                };
                if let Some(Ok(rendered)) = window.get_asset::<ShrunkCover>(&shrunk, cx) {
                    cx.drop_image(rendered, Some(window));
                }
                cx.remove_asset::<ShrunkCover>(&shrunk);
            }
            resident.image.remove_asset(cx);
            cx.remove_asset::<ArtworkBytes>(&key);
            profile::artwork::released(resident.encoded, resident.decoded);
        }
        profile::artwork::tracked(cx.default_global::<Self>().live.len());
        window.refresh();
    }

    /// The oldest covers past `budget`, never one drawn after `mark`.
    fn doomed(&self, mark: u64, budget: usize) -> Vec<ArtworkKey> {
        let over = self.live.len().saturating_sub(budget);
        let mut ages: Vec<(u64, ArtworkKey)> = self
            .live
            .iter()
            .filter(|(_, resident)| resident.used <= mark)
            .map(|(key, resident)| (resident.used, key.clone()))
            .collect();
        ages.sort_unstable_by_key(|(used, _)| *used);
        ages.into_iter().take(over).map(|(_, key)| key).collect()
    }
}

fn image_format(content_type: &str) -> ImageFormat {
    match content_type {
        "image/png" => ImageFormat::Png,
        "image/webp" => ImageFormat::Webp,
        "image/gif" => ImageFormat::Gif,
        "image/bmp" => ImageFormat::Bmp,
        "image/svg+xml" => ImageFormat::Svg,
        _ => ImageFormat::Jpeg,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(id: &str, version: u64, hq: bool) -> ArtworkKey {
        ArtworkKey::new(
            &ArtworkRef::new(ArtworkTarget::Album(id.into()), version),
            hq,
        )
    }

    fn image(byte: u8) -> Arc<Image> {
        Arc::new(Image::from_bytes(ImageFormat::Png, vec![byte]))
    }

    #[test]
    fn a_sweep_never_releases_a_cover_drawn_after_its_mark() {
        let mut residents = Residents::default();
        let now = Instant::now();
        for id in ["a", "b", "c"] {
            residents.record(&key(id, 1, false), &image(1), None, now);
        }
        let mark = residents.clock;
        // A cached view's cover, old by its clock, drawn again by the sweep's redraw.
        residents.record(&key("a", 1, false), &image(1), None, now);
        residents.record(&key("d", 1, false), &image(1), None, now);
        assert_eq!(
            residents.doomed(mark, 2),
            vec![key("b", 1, false), key("c", 1, false)]
        );
        assert_eq!(residents.doomed(mark, 4), Vec::<ArtworkKey>::new());
    }

    #[test]
    fn a_new_version_can_keep_the_previous_cover_while_loading() {
        let old = key("album", 1, false);
        let image = image(1);
        let mut residents = Residents::default();
        residents.record(&old, &image, None, Instant::now());
        let (previous, fallback) = residents.previous(&key("album", 2, false)).unwrap();
        assert_eq!(previous, old);
        assert!(Arc::ptr_eq(&fallback, &image));
        assert!(residents.previous(&old).is_none());
        assert!(
            residents
                .previous(&key("another-album", 2, false))
                .is_none()
        );
        assert!(residents.previous(&key("album", 2, true)).is_none());
    }

    #[test]
    fn replacement_uses_the_most_recently_displayed_cover() {
        let mut residents = Residents::default();
        for version in [1, 3, 2] {
            residents.record(
                &key("album", version, false),
                &image(version as u8),
                None,
                Instant::now(),
            );
        }
        assert_eq!(
            residents.previous(&key("album", 4, false)).unwrap().0,
            key("album", 2, false),
            "the last one drawn, not the highest version"
        );
    }

    #[test]
    fn a_released_cover_is_no_stand_in() {
        let mut residents = Residents::default();
        let old = key("album", 1, false);
        residents.record(&old, &image(1), None, Instant::now());
        assert!(residents.forget(&old).is_some());
        assert!(residents.previous(&key("album", 2, false)).is_none());
    }

    #[test]
    fn a_cover_drawn_for_the_first_time_arrives_then() {
        let mut residents = Residents::default();
        let cover = key("album", 1, false);
        assert_eq!(residents.arrival_of(&cover), Arrival::Waiting);
        let now = Instant::now();
        assert!(residents.record(&cover, &image(1), None, now));
        assert_eq!(residents.arrival_of(&cover), Arrival::Since(now));
        assert!(
            !residents.record(&cover, &image(1), None, now),
            "drawn again is no arrival"
        );
        assert_eq!(residents.arrival_of(&cover), Arrival::Since(now));
    }

    #[test]
    fn a_new_version_takes_over_without_fading() {
        let mut residents = Residents::default();
        residents.record(&key("album", 1, false), &image(1), None, Instant::now());
        let newer = key("album", 2, false);
        assert_eq!(
            residents.arrival_of(&newer),
            Arrival::Settled,
            "the old one stands in"
        );
        residents.record(&newer, &image(2), None, Instant::now());
        assert_eq!(residents.arrival_of(&newer), Arrival::Settled);
    }

    #[test]
    fn old_arrivals_are_forgotten_and_settle() {
        let mut residents = Residents::default();
        let start = Instant::now();
        let first = key("first", 1, false);
        residents.record(&first, &image(1), None, start);
        residents.record(
            &key("second", 1, false),
            &image(2),
            None,
            start + ARRIVAL_KEPT,
        );
        assert_eq!(residents.arrival_of(&first), Arrival::Settled);
    }

    fn png(width: u32, height: u32) -> Image {
        let mut bytes = Vec::new();
        image::RgbaImage::new(width, height)
            .write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)
            .unwrap();
        Image::from_bytes(ImageFormat::Png, bytes)
    }

    #[test]
    fn a_cover_is_cut_to_its_edge_on_the_short_side() {
        let shrunk = shrink(&png(400, 300), 128).unwrap();
        assert_eq!(shrunk.size(0).width.0, 171);
        assert_eq!(shrunk.size(0).height.0, 128);
    }

    #[test]
    fn a_cover_smaller_than_its_edge_keeps_its_size() {
        let kept = shrink(&png(60, 60), 128).unwrap();
        assert_eq!(kept.size(0).width.0, 60);
    }

    #[test]
    fn each_edge_a_cover_is_drawn_at_is_remembered_once() {
        let mut residents = Residents::default();
        let cover = key("album", 1, false);
        let picture = image(1);
        for edge in [Some(128), None, Some(128), Some(64)] {
            residents.record(&cover, &picture, edge, Instant::now());
        }
        assert_eq!(residents.live[&cover].edges, vec![128, 64]);
    }

    #[test]
    fn a_frame_rounds_up_to_the_next_edge() {
        let pick = |device: f32| EDGES.into_iter().find(|edge| *edge as f32 >= device);
        assert_eq!(pick(126.), Some(128));
        assert_eq!(pick(129.), Some(192));
        assert_eq!(pick(300.), None);
    }

    #[test]
    fn temporary_failures_retry_with_backoff_but_missing_covers_wait_for_refresh() {
        let mut residents = Residents::default();
        let now = Instant::now();
        let temporary = key("slow", 1, false);
        residents.fail(&key("missing", 1, false), api::ErrorCode::NotFound, now);
        assert!(residents.fail(&temporary, api::ErrorCode::DaemonGone, now));
        let later = |seconds| now + Duration::from_secs(seconds);
        assert!(!residents.fail(&temporary, api::ErrorCode::DaemonGone, later(4)));
        assert!(residents.due(later(4)).is_empty());
        assert_eq!(residents.due(later(5)), std::slice::from_ref(&temporary));
        assert!(residents.due(later(6)).is_empty());
        residents.fail(&temporary, api::ErrorCode::SourceUnreachable, later(6));
        assert!(residents.due(later(20)).is_empty());
        assert_eq!(residents.due(later(21)), [temporary]);
    }

    #[test]
    fn a_failed_or_released_cover_has_nothing_to_fade() {
        let mut residents = Residents::default();
        let broken = key("broken", 1, false);
        residents.fail(&broken, api::ErrorCode::NotFound, Instant::now());
        assert_eq!(residents.arrival_of(&broken), Arrival::Settled);
        let gone = key("gone", 1, false);
        residents.record(&gone, &image(1), None, Instant::now());
        residents.forget(&gone);
        assert_eq!(residents.arrival_of(&gone), Arrival::Waiting);
    }
}
