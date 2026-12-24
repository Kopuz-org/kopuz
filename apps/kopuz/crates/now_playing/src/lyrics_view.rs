//! The lyrics tab: plain words, or the synced view that follows the playhead line by line.

use std::cell::Cell;
use std::collections::HashMap;
use std::ops::{Range, RangeInclusive};
use std::rc::Rc;
use std::time::{Duration, Instant};

use api::{LyricLineView, LyricsView as LyricsSource, Table};
use components::format::t;
use components::lyric_line::{BLURRED_INK, sung_ink};
use components::motion::MotionExt as _;
use components::{EmptyState, LyricLine, icons, motion, style};
use gpui_kit::base::StyledExt as _;
use gpui_kit::component::scroll::ScrollbarHandle;
use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Animation, App, AppContext as _, Bounds, Context, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, Pixels, Point, Render, ScrollHandle, SharedString, Size,
    StatefulInteractiveElement as _, Styled, Subscription, Task, Window, div, ease_out_quint,
    point, px, relative, rems,
};
use store::{ConfigModel, Invalidation, PlayerModel, Playhead, TablesChanged};

// Where the active line parks in the panel, as a fraction of its height.
const COMFORT_OFFSET: f32 = 0.42;
// A line without an end time keeps the light until the next one, if it follows this soon.
const SEAMLESS_GAP: f64 = 3.0;
const CHUNK_FALLBACK: f64 = 0.35;
// A silence shorter than this is a breath between lines, not an interlude.
const INTERLUDE_MIN: f64 = 5.0;
// Only some providers timestamp a line's end; a sung line rarely runs longer than this.
const LINE_ASSUMED_MAX: f64 = 7.0;
// A chunk runs until the next one starts, which over a pause is far longer than the syllable.
const MAX_WIPE: f64 = 1.2;
const BACKGROUND_ALPHA: f32 = 0.7;
const SLIDE: Duration = Duration::from_millis(720);
// Past this the list has moved under us (a remount or a resize), so re-park rather than wait.
const REPARK_DRIFT: Pixels = px(24.);
// Depth of field per line of distance and its clamp, in px, scaled to each layout's type.
const SHEET_DEPTH: (f32, f32) = (1.5, 8.0);
const PANEL_DEPTH: (f32, f32) = (1.1, 6.0);
// Radii this close draw alike, so a line is not re-blurred for nothing.
const DEPTH_QUANTUM: f32 = 0.5;
// Each blurred line is several text copies, so only lines in view, and this many past it, blur.
const VIEW_MARGIN: usize = 2;
// The fade per line of distance, and the most it takes away at full strength: the blur carries the depth, so the words stay readable.
const FADE_STEP: f32 = 0.06;
const FADE_MAX: f32 = 0.35;
// `leading-relaxed` on unsynced words.
const RELAXED: f32 = 1.625;
// `leading-snug` on a reading, set a step smaller than its line.
const SNUG: f32 = 1.375;
const READING_SIZE: f32 = 0.8;
// Unsynced words are all there is to read, so they sit brighter than the Dioxus `text-white/70`.
const PLAIN_ALPHA: f32 = 0.85;
// A romanized reading under an unsynced line, quieter than the words it reads.
const READING_ALPHA: f32 = 0.55;
// The sheet's unsynced words keep to `max-w-2xl`.
const PLAIN_WIDTH: f32 = 42.;

/// A word or syllable of a line, with the byte range it occupies in the line's text.
#[derive(Clone, Debug, PartialEq)]
struct Chunk {
    start: f64,
    end: f64,
    range: Range<usize>,
}

#[derive(Clone, Debug, PartialEq)]
struct Line {
    start: f64,
    end: Option<f64>,
    text: SharedString,
    reading: Option<SharedString>,
    chunks: Vec<Chunk>,
    background: bool,
    opposite: bool,
    interlude: bool,
}

impl Line {
    /// An instrumental stretch, synthesized for a gap the provider left empty.
    fn interlude(start: f64, end: f64) -> Self {
        Self {
            start,
            end: Some(end),
            text: SharedString::default(),
            reading: None,
            chunks: Vec::new(),
            background: false,
            opposite: false,
            interlude: true,
        }
    }

    /// Providers only timestamp a line's start, so the tail has to be guessed.
    fn end_estimate(&self) -> f64 {
        self.end
            .or_else(|| self.chunks.last().map(|chunk| chunk.end))
            .unwrap_or(self.start + LINE_ASSUMED_MAX)
    }
}

fn seconds(ms: u64) -> f64 {
    ms as f64 / 1000.0
}

/// A chunk runs until the next one starts, the last one until the line ends; the wipe needs a span.
fn chunk_end(chunks: &[api::LyricChunkView], index: usize, line_end: Option<u64>) -> f64 {
    let start = seconds(chunks[index].start_ms);
    chunks
        .get(index + 1)
        .map(|next| seconds(next.start_ms))
        .or(line_end.map(seconds))
        .filter(|&end| end > start)
        .unwrap_or(start + CHUNK_FALLBACK)
}

fn convert(view: LyricLineView) -> Line {
    let mut text = String::new();
    let mut chunks = Vec::with_capacity(view.chunks.len());
    for index in 0..view.chunks.len() {
        let start = text.len();
        text.push_str(&view.chunks[index].text);
        chunks.push(Chunk {
            start: seconds(view.chunks[index].start_ms),
            end: chunk_end(&view.chunks, index, view.end_ms),
            range: start..text.len(),
        });
    }
    if chunks.is_empty() {
        text = view.text;
    }
    Line {
        start: seconds(view.start_ms),
        end: view.end_ms.map(seconds),
        text: text.into(),
        reading: view.romanized.map(SharedString::from),
        chunks,
        background: view.background,
        opposite: view.opposite_turn,
        interlude: false,
    }
}

/// A blank timed line marks where the voice stops: it ends the line before it instead of taking a row.
fn fold_blanks(lines: Vec<Line>) -> Vec<Line> {
    let mut kept: Vec<Line> = Vec::with_capacity(lines.len());
    for line in lines {
        if !line.text.trim().is_empty() {
            kept.push(line);
            continue;
        }
        if let Some(previous) = kept.iter_mut().rev().find(|kept| !kept.background)
            && previous.start <= line.start
            && previous.end.is_none_or(|end| end > line.start)
        {
            previous.end = Some(line.start);
        }
    }
    kept
}

/// Foreground lines carry the song; a file of nothing but background lines falls back to all of them.
fn main_indices(lines: &[Line]) -> Vec<usize> {
    let foreground = lines
        .iter()
        .enumerate()
        .filter_map(|(index, line)| (!line.background).then_some(index))
        .collect::<Vec<_>>();
    if foreground.is_empty() {
        (0..lines.len()).collect()
    } else {
        foreground
    }
}

/// Providers emit nothing for an instrumental stretch, so synthesize a line for every long gap.
fn with_interludes(lines: Vec<Line>) -> Vec<Line> {
    let main = main_indices(&lines);
    let mut gaps: Vec<(usize, f64, f64)> = Vec::new();

    if let Some(&first) = main.first()
        && lines[first].start >= INTERLUDE_MIN
    {
        gaps.push((first, 0.0, lines[first].start));
    }
    for pair in main.windows(2) {
        let (current, next) = (pair[0], pair[1]);
        let next_start = lines[next].start;
        // A background line sits after its parent and can outlast it, so the gap starts after the run.
        let gap_start = lines[current..next]
            .iter()
            .map(Line::end_estimate)
            .fold(f64::NEG_INFINITY, f64::max)
            // Not `clamp`: a provider can send lines out of order, and a reversed range panics.
            .max(lines[current].start)
            .min(next_start);
        if next_start - gap_start >= INTERLUDE_MIN {
            gaps.push((next, gap_start, next_start));
        }
    }
    if gaps.is_empty() {
        return lines;
    }

    let mut display = Vec::with_capacity(lines.len() + gaps.len());
    let mut gaps = gaps.into_iter().peekable();
    for (index, line) in lines.into_iter().enumerate() {
        while let Some(&(at, start, end)) = gaps.peek() {
            if at != index {
                break;
            }
            gaps.next();
            display.push(Line::interlude(start, end));
        }
        display.push(line);
    }
    display
}

fn next_main_start(lines: &[Line], main: &[usize], index: usize) -> Option<f64> {
    main.iter()
        .position(|&candidate| candidate == index)
        .and_then(|position| main.get(position + 1))
        .map(|&next| lines[next].start)
}

fn line_active_at(line: &Line, time: f64, next_start: Option<f64>) -> bool {
    if time < line.start {
        return false;
    }
    let Some(end) = line.end else {
        return next_start.is_none_or(|next| time < next);
    };
    if time <= end {
        return true;
    }
    next_start
        .filter(|&next| next > end && next - end <= SEAMLESS_GAP)
        .is_some_and(|next| time < next)
}

fn active_main_index(lines: &[Line], main: &[usize], time: f64) -> Option<usize> {
    main.iter()
        .copied()
        .take_while(|&index| lines[index].start <= time)
        .filter(|&index| line_active_at(&lines[index], time, next_main_start(lines, main, index)))
        .last()
}

/// The line the depth of field centres on: the one sung, else the last one started, else the first.
fn depth_anchor(lines: &[Line], main: &[usize], time: f64, lit: &[usize]) -> Option<usize> {
    active_main_index(lines, main, time)
        .or_else(|| lit.iter().copied().max())
        .or_else(|| {
            main.iter()
                .copied()
                .take_while(|&index| lines[index].start <= time)
                .last()
        })
        .or_else(|| main.first().copied())
}

/// A background line carries its own timing; without an end it runs until the next main line.
fn background_bound(lines: &[Line], main: &[usize], line: &Line) -> Option<f64> {
    if line.end.is_some() {
        return None;
    }
    main.iter()
        .map(|&index| lines[index].start)
        .find(|&start| start > line.start)
}

/// Lines lit alongside the active one: backing vocals and anything still overlapping it.
fn active_secondary(
    lines: &[Line],
    main: &[usize],
    time: f64,
    active: Option<usize>,
) -> Vec<usize> {
    lines
        .iter()
        .enumerate()
        .filter(|(index, line)| {
            let next = if line.background {
                background_bound(lines, main, line)
            } else {
                next_main_start(lines, main, *index)
            };
            Some(*index) != active
                && line_active_at(line, time, next)
                // A foreground line only stays lit alongside another one, never on its own.
                && (line.background || active.is_some())
        })
        .map(|(index, _)| index)
        .collect()
}

/// How far through its chunk the voice is, capped so a long tail does not creep through the silence.
fn chunk_fill(chunk: &Chunk, time: f64) -> f32 {
    let span = (chunk.end - chunk.start).min(MAX_WIPE);
    let fill = if span > 0.0 {
        (time - chunk.start) / span
    } else if time >= chunk.start {
        1.0
    } else {
        0.0
    };
    fill.clamp(0.0, 1.0) as f32
}

/// Per-syllable fills for a line, kept monotonic left-to-right so an earlier chunk
/// never stays dimmed after a later chunk has already begun to light.
fn line_syllables(chunks: &[Chunk], time: f64) -> Vec<components::Syllable> {
    let mut fills: Vec<components::Syllable> = chunks
        .iter()
        .map(|chunk| components::Syllable {
            range: chunk.range.clone(),
            fill: chunk_fill(chunk, time),
        })
        .collect();
    let mut later_started = false;
    for syllable in fills.iter_mut().rev() {
        if later_started {
            syllable.fill = 1.0;
        } else if syllable.fill > 0.0 {
            later_started = true;
        }
    }
    fills
}

#[derive(PartialEq)]
enum Lyrics {
    /// A station, or nothing to ask about yet.
    Idle,
    Loading,
    /// A read that failed for a reason other than there being no lyrics.
    Failed(SharedString),
    Plain(SharedString),
    /// Unsynced words with a reading under some of their lines.
    Read(Vec<(SharedString, Option<SharedString>)>),
    Synced {
        lines: Vec<Line>,
        main: Vec<usize>,
    },
}

/// The settings the daemon answers a lookup under, so changing one asks for the words again.
#[derive(Clone, PartialEq)]
struct Ask {
    romanize: bool,
    romanize_scripts: config::RomanizeScripts,
    prefer_local: bool,
    word_sync: bool,
    providers: Vec<String>,
}

impl Ask {
    fn of(config: &ConfigModel) -> Self {
        let lyrics = &config.config().lyrics;
        Self {
            romanize: lyrics.romanize_lyrics,
            romanize_scripts: lyrics.romanize_scripts,
            prefer_local: lyrics.prefer_local_lyrics,
            word_sync: lyrics.prefer_word_synced_lyrics,
            providers: lyrics.lyrics_providers.clone(),
        }
    }
}

/// An eased glide of the scroll offset, so the active line slides into place instead of jumping.
struct Slide {
    from: Pixels,
    to: Pixels,
    started: Instant,
    duration: Duration,
}

/// The scroll offset as the scrollbar moves it, remembering that the reader took hold of it.
#[derive(Clone, Default)]
struct BarHandle {
    scroll: ScrollHandle,
    grabbed: Rc<Cell<bool>>,
}

impl ScrollbarHandle for BarHandle {
    fn viewport_bounds(&self) -> Bounds<Pixels> {
        self.scroll.viewport_bounds()
    }

    fn offset(&self) -> Point<Pixels> {
        self.scroll.offset()
    }

    fn set_offset(&self, offset: Point<Pixels>) {
        self.grabbed.set(true);
        self.scroll.set_offset(offset);
    }

    fn content_size(&self) -> Size<Pixels> {
        self.scroll.content_size()
    }

    fn start_drag(&self) {
        self.grabbed.set(true);
    }
}

/// The lyrics tab: the words for what is playing, and the sync that follows them.
pub struct LyricsView {
    lyrics: Lyrics,
    key: Option<String>,
    generation: u64,
    /// Bumped when higher-fidelity lyrics replace an existing view on the same track, driving a fade-in.
    upgrade_gen: u64,
    /// The settings the words on show were asked for under.
    ask: Ask,
    /// The last lookup failed because the daemon was gone, so a reconnect asks again.
    stranded: bool,
    scroll: ScrollHandle,
    bar: BarHandle,
    auto_sync: bool,
    active: Option<usize>,
    /// The lines lit alongside the active one, as last drawn.
    lit: Vec<usize>,
    /// The lit lines that move with the playhead, each redrawing itself on a tick or a frame.
    clocks: HashMap<usize, Entity<LineClock>>,
    slide: Option<Slide>,
    /// Drawn at the sheet's size rather than the docked panel's.
    large: bool,
    /// The step and clamp of the depth blur, which the sheet's larger type takes further.
    depth: (f32, f32),
    /// The lines the depth blur covered, as last drawn.
    shown: Option<RangeInclusive<usize>>,
    _fetch: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl LyricsView {
    /// The lyrics tab, for the sheet when `sheet`, else for the docked panel.
    pub fn new(sheet: bool, _: &mut Window, cx: &mut Context<Self>) -> Self {
        let player = PlayerModel::global(cx);
        let playhead = Playhead::global(cx);
        let config = ConfigModel::global(cx);
        let layout = store::LayoutModel::global(cx);
        let subscriptions = vec![
            cx.subscribe(
                &Invalidation::global(cx),
                |this, _, event: &TablesChanged, cx| {
                    if event.touches(&[Table::Lyrics]) {
                        this.retry(cx);
                    }
                },
            ),
            cx.observe(&player, |this, player, cx| this.track_changed(&player, cx)),
            cx.observe(&playhead, |this, _, cx| this.on_playhead(cx)),
            cx.observe(&config, |this, config, cx| {
                this.config_changed(&config, cx);
                cx.notify();
            }),
            cx.observe(&layout, |this, _, cx| {
                for clock in this.clocks.values() {
                    clock.update(cx, |_, cx| cx.notify());
                }
                cx.notify();
            }),
            cx.observe(&link::Link::connection(cx), |this, connection, cx| {
                if this.stranded && connection.read(cx).is_connected() {
                    this.retry(cx);
                }
            }),
        ];
        let ask = Ask::of(config.read(cx));
        let bar = BarHandle::default();
        let mut view = Self {
            lyrics: Lyrics::Idle,
            key: None,
            generation: 0,
            upgrade_gen: 0,
            ask,
            stranded: false,
            scroll: bar.scroll.clone(),
            bar,
            auto_sync: true,
            active: None,
            lit: Vec::new(),
            clocks: HashMap::new(),
            slide: None,
            large: sheet,
            depth: if sheet { SHEET_DEPTH } else { PANEL_DEPTH },
            shown: None,
            _fetch: None,
            _subscriptions: subscriptions,
        };
        // A view built while a track already plays would otherwise wait for the next player change.
        view.track_changed(&player, cx);
        view
    }

    /// A tick only matters here once the sung line changes, or the list has drifted off its parking spot.
    fn on_playhead(&mut self, cx: &mut Context<Self>) {
        match &self.lyrics {
            Lyrics::Synced { lines, main } => {
                let time = lyric_time(cx);
                let active = active_main_index(lines, main, time);
                let lit = active_secondary(lines, main, time, active);
                let drifted = self.auto_sync
                    && self.slide.is_none()
                    && active
                        .and_then(|index| self.comfort_offset(index))
                        .is_some_and(|target| {
                            (target - self.scroll.offset().y).abs() > REPARK_DRIFT
                        });
                if active != self.active || lit != self.lit || drifted {
                    cx.notify();
                }
            }
            Lyrics::Plain(_) | Lyrics::Read(_) if self.auto_sync => {
                if let Some(target) = self.plain_scroll_target(cx)
                    && (target - self.scroll.offset().y).abs() > px(4.)
                {
                    cx.notify();
                }
            }
            _ => {}
        }
    }

    /// Scroll offset for unsynced plain lyrics, mapped smoothly across the track's duration.
    fn plain_scroll_target(&self, cx: &App) -> Option<Pixels> {
        let player = PlayerModel::global(cx).read(cx);
        let duration_ms = player
            .track()
            .and_then(|t| t.duration_ms)
            .filter(|&d| d > 0)?;
        let max_y = self.scroll.max_offset().y;
        if max_y <= px(0.) {
            return None;
        }
        let ratio = player.position_ms() as f32 / duration_ms as f32;
        let fraction = ((ratio - 0.05) / 0.90).clamp(0.0, 1.0);
        Some(-max_y * fraction)
    }

    fn track_changed(&mut self, player: &Entity<PlayerModel>, cx: &mut Context<Self>) {
        let player = player.read(cx);
        let radio = player.is_radio();
        let key = player.track().map(|track| track.key.clone());
        // The playhead observer reads the same change, so a track that is still the same needs nothing here.
        if key == self.key {
            return;
        }
        self.key = key.clone();
        self.stranded = false;
        self.auto_sync = true;
        self.upgrade_gen = 0;
        self.active = None;
        self.lit.clear();
        self.clocks.clear();
        self.slide = None;
        self.scroll.set_offset(point(px(0.), px(0.)));
        self.generation += 1;

        // A station's name only ever matches junk, so it is never asked about.
        match key.filter(|key| !key.is_empty() && !radio) {
            Some(key) => self.fetch(key, cx),
            None => {
                self.lyrics = Lyrics::Idle;
                self._fetch = None;
            }
        }
        cx.notify();
    }

    /// Romanization and the provider chain are the daemon's, so changing either asks for the words again.
    fn config_changed(&mut self, config: &Entity<ConfigModel>, cx: &mut Context<Self>) {
        let config = config.read(cx);
        let ask = Ask::of(config);
        // Until the edit is saved the daemon would answer under the old setting.
        if ask == self.ask || config.is_saving() {
            return;
        }
        self.ask = ask;
        self.retry(cx);
    }

    /// Ask for the playing track's words again, keeping what is on show until they come.
    fn retry(&mut self, cx: &mut Context<Self>) {
        self.stranded = false;
        if matches!(self.lyrics, Lyrics::Idle) {
            return;
        }
        if let Some(key) = self.key.clone() {
            self.generation += 1;
            self.request(key, cx);
        }
    }

    fn fetch(&mut self, key: String, cx: &mut Context<Self>) {
        self.lyrics = Lyrics::Loading;
        self.request(key, cx);
    }

    /// Ask for the words, keeping what is on show until they come.
    fn request(&mut self, key: String, cx: &mut Context<Self>) {
        let generation = self.generation;
        // The checklist's bug: the words are looked up by the library key, never by the track uid.
        let call = link::Link::global(cx).call(move |api| async move { api.lyrics(key).await });
        self._fetch = Some(cx.spawn(async move |this, cx| {
            let answer = call.await;
            this.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                this.clocks.clear();
                let quality_of = |l: &Lyrics| -> u8 {
                    match l {
                        Lyrics::Synced { lines, .. } => {
                            if lines.iter().any(|line| line.chunks.len() > 1) {
                                3
                            } else {
                                2
                            }
                        }
                        Lyrics::Read(_) => 1,
                        Lyrics::Plain(text) if text != &t("lyrics_not_found") => 1,
                        _ => 0,
                    }
                };
                let prev_quality = quality_of(&this.lyrics);
                let next = match answer {
                    Ok(view) => adopt(view),
                    Err(error) => {
                        this.stranded = error.code == api::ErrorCode::DaemonGone;
                        match error.code {
                            api::ErrorCode::NotFound => Lyrics::Plain(t("lyrics_not_found")),
                            _ => {
                                tracing::warn!(%error, "lyrics could not be read");
                                Lyrics::Failed(store::human(&error))
                            }
                        }
                    }
                };
                if prev_quality > 0 && quality_of(&next) > prev_quality {
                    this.upgrade_gen += 1;
                }
                this.lyrics = next;
                cx.notify();
            })
            .ok();
        }));
    }

    /// A click on a line seeks there and hands the scroll back to the sync, which follows the seek.
    fn seeker(cx: &Context<Self>) -> impl Fn(u64, &mut Window, &mut App) + Clone + 'static {
        let view = cx.entity().downgrade();
        move |ms, _, cx| {
            let player = PlayerModel::global(cx);
            if player.read(cx).track().is_some_and(|track| !track.seekable) {
                return;
            }
            player.update(cx, |player, cx| player.seek(ms, cx));
            view.update(cx, |this, cx| {
                if !this.auto_sync {
                    this.auto_sync = true;
                    cx.notify();
                }
            })
            .ok();
        }
    }

    fn rearm(&mut self, cx: &mut Context<Self>) {
        self.auto_sync = true;
        match &self.lyrics {
            Lyrics::Synced { .. } => self.start_slide(cx),
            Lyrics::Plain(_) | Lyrics::Read(_) => {
                if let Some(target) = self.plain_scroll_target(cx) {
                    self.slide_to(target, cx);
                }
            }
            _ => {}
        }
        cx.notify();
    }

    /// Where the scroll offset has to sit for line `index` to park at the comfort offset.
    fn comfort_offset(&self, index: usize) -> Option<Pixels> {
        let bounds = self.scroll.bounds();
        if bounds.size.height <= px(0.) {
            return None;
        }
        // Children are the leading spacer, then one element per line.
        let line = self.scroll.bounds_for_item(index + 1)?;
        let target = bounds.size.height * COMFORT_OFFSET + bounds.origin.y - line.origin.y;
        let furthest = self.scroll.max_offset().y;
        Some(target.clamp(-furthest, px(0.)))
    }

    /// Glide to `target`, or jump there when reduced motion has no time to give it.
    fn slide_to(&mut self, target: Pixels, cx: &App) {
        match motion::live(SLIDE, cx) {
            Some(duration) => {
                self.slide = Some(Slide {
                    from: self.scroll.offset().y,
                    to: target,
                    started: Instant::now(),
                    duration,
                });
            }
            None => {
                self.scroll
                    .set_offset(point(self.scroll.offset().x, target));
                self.slide = None;
            }
        }
    }

    fn start_slide(&mut self, cx: &App) {
        let Some(target) = self.active.and_then(|index| self.comfort_offset(index)) else {
            return;
        };
        self.slide_to(target, cx);
    }

    /// Advance the glide, answering whether another frame is owed.
    fn follow(&mut self, active: Option<usize>, cx: &App) -> bool {
        let moved = active != self.active;
        self.active = active;
        if !self.auto_sync {
            self.slide = None;
            return false;
        }
        if moved {
            self.start_slide(cx);
        } else if self.slide.is_none()
            && let Some(target) = self.active.and_then(|index| self.comfort_offset(index))
            && (target - self.scroll.offset().y).abs() > REPARK_DRIFT
        {
            self.slide_to(target, cx);
        }

        let Some(slide) = &self.slide else {
            // Before the first paint there are no bounds to park against, so ask for one more frame.
            return self
                .active
                .is_some_and(|index| self.comfort_offset(index).is_none());
        };
        let progress =
            (slide.started.elapsed().as_secs_f64() / slide.duration.as_secs_f64()).min(1.0);
        let eased = 1.0 - (1.0 - progress).powi(3);
        let y = slide.from + (slide.to - slide.from) * eased as f32;
        self.scroll.set_offset(point(self.scroll.offset().x, y));
        if progress >= 1.0 {
            self.slide = None;
        }
        true
    }

    fn scroller(&self, cx: &mut Context<Self>) -> gpui_kit::Stateful<gpui_kit::Div> {
        let view = cx.entity().downgrade();
        div()
            // The range drawn came from the last layout, so a resize can uncover lines it left sharp.
            .on_children_prepainted(move |_, window, cx| {
                let Some(view) = view.upgrade() else { return };
                if view.update(cx, |this, _| this.reconcile_shown()) {
                    // A notify while prepainting is dropped, so the redraw waits for the next frame.
                    window.on_next_frame(move |_, cx| cx.notify(view.entity_id()));
                }
            })
            .id("lyrics-scroll")
            .flex_1()
            .min_h_0()
            .w_full()
            .when(self.large, |el| el.px_8())
            .when(!self.large, |el| el.px_4())
            .py_2()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .on_scroll_wheel(cx.listener(|this, _, _, cx| {
                if this.auto_sync && this.scroll.max_offset().y > px(0.) {
                    this.auto_sync = false;
                    this.slide = None;
                    cx.notify();
                }
            }))
    }

    /// The lines in view and a margin past them, once the list has been laid out.
    fn shown_lines(&self) -> Option<RangeInclusive<usize>> {
        lines_in_view(
            self.scroll.children_count(),
            self.scroll.top_item(),
            self.scroll.bottom_item(),
        )
    }

    /// Takes the laid-out lines in view, saying whether they differ from the ones the blur covered.
    fn reconcile_shown(&mut self) -> bool {
        let shown = self.shown_lines();
        let moved = shown != self.shown;
        self.shown = shown;
        moved
    }
}

fn adopt(view: LyricsSource) -> Lyrics {
    if let Some(plain) = view.plain.filter(|plain| !plain.trim().is_empty()) {
        if view.plain_romanized.iter().all(Option::is_none) {
            return Lyrics::Plain(plain.into());
        }
        let mut readings = view.plain_romanized.into_iter();
        return Lyrics::Read(
            plain
                .lines()
                .map(|line| {
                    let reading = readings.next().flatten().map(SharedString::from);
                    (SharedString::from(line.to_owned()), reading)
                })
                .collect(),
        );
    }
    if view.synced.is_empty() {
        return Lyrics::Plain(t("lyrics_not_found"));
    }
    let lines = fold_blanks(view.synced.into_iter().map(convert).collect());
    if lines.is_empty() {
        return Lyrics::Plain(t("lyrics_not_found"));
    }
    let lines = with_interludes(lines);
    let main = main_indices(&lines);
    Lyrics::Synced { lines, main }
}

/// The time into the lyrics: the clock runs ahead of the speakers, so hold it back by what the output costs.
fn lyric_time(cx: &App) -> f64 {
    let player = PlayerModel::global(cx).read(cx);
    let config = ConfigModel::global(cx).read(cx);
    let config = config.config();
    let offset = if config.lyrics.lyrics_offset_auto {
        seconds(player.output_latency_ms().unwrap_or_default())
    } else {
        f64::from(config.lyrics.lyrics_offset_ms) / 1000.0
    };
    player.position_ms() as f64 / 1000.0 - offset
}

fn start_ms(line: &Line) -> u64 {
    (line.start.max(0.0) * 1000.0) as u64
}

type Seek = std::rc::Rc<dyn Fn(u64, &mut Window, &mut App)>;

/// How a lit line sits among the others, which only the list can know.
#[derive(Clone, Copy, PartialEq)]
struct Look {
    paired: bool,
    large: bool,
}

/// A lit line that moves with the playhead: it alone redraws on a tick or an animation frame.
struct LineClock {
    index: usize,
    line: Line,
    look: Look,
    seek: Seek,
    _playhead: Subscription,
}

impl LineClock {
    fn new(index: usize, line: Line, look: Look, seek: Seek, cx: &mut Context<Self>) -> Self {
        Self {
            index,
            line,
            look,
            seek,
            _playhead: cx.observe(&Playhead::global(cx), |_, _, cx| cx.notify()),
        }
    }

    fn set_look(&mut self, look: Look, cx: &mut Context<Self>) {
        if self.look != look {
            self.look = look;
            cx.notify();
        }
    }
}

impl Render for LineClock {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let time = lyric_time(cx);
        let line = &self.line;
        let seek = self.seek.clone();
        let scale = if self.look.large {
            store::layout(cx).sheet.lyrics.scale()
        } else {
            store::layout(cx).sheet.panel_lyrics.scale()
        };
        let mut row = LyricLine::new(self.index, start_ms(line), line.text.clone())
            .scale(scale)
            .reading(line.reading.clone())
            .ink(sung_ink(window, cx))
            .lit(true)
            .background(line.background)
            .opposite(line.opposite)
            .paired(self.look.paired)
            .large(self.look.large)
            .on_seek(move |ms, window, cx| seek(ms, window, cx));
        if line.interlude {
            let span = line.end.unwrap_or(line.start) - line.start;
            let progress = if span > 0.0 {
                ((time - line.start) / span).clamp(0.0, 1.0) as f32
            } else {
                0.0
            };
            row = row.interlude(progress);
            if PlayerModel::global(cx).read(cx).is_playing() {
                motion::next_frame(window, cx);
            }
        } else {
            let fills = line_syllables(&line.chunks, time);
            row = row.karaoke(fills);
            // A frame request re-renders only this line, and only while a syllable is filling.
            if line.chunks.len() > 1 && PlayerModel::global(cx).read(cx).is_playing() {
                motion::next_frame(window, cx);
            }
        }
        row
    }
}

/// The lines between the scroller's top and bottom items, and a margin past them; item 0 is the spacer above the first line.
fn lines_in_view(items: usize, top: usize, bottom: usize) -> Option<RangeInclusive<usize>> {
    (items > 0)
        .then(|| top.saturating_sub(1 + VIEW_MARGIN)..=bottom.saturating_sub(1) + VIEW_MARGIN)
}

/// The lowest opacity the fade reaches at `strength`.
fn fade_floor(strength: f32) -> f32 {
    1.0 - FADE_MAX * strength.clamp(0.0, 1.0)
}

/// Every line but the lit ones fades with distance from the anchor, down to the floor.
fn depth_opacity(index: usize, anchor: Option<usize>, lit: bool, strength: f32) -> f32 {
    let Some(anchor) = anchor.filter(|_| !lit && strength > 0.0) else {
        return 1.0;
    };
    let fade = index.abs_diff(anchor) as f32 * FADE_STEP * strength;
    (1.0 - fade).max(fade_floor(strength))
}

/// Every line but the lit ones also blurs with distance from the anchor, up to the ramp's clamp.
fn depth_blur(
    index: usize,
    anchor: Option<usize>,
    lit: bool,
    strength: f32,
    (step, max): (f32, f32),
) -> Pixels {
    let Some(anchor) = anchor.filter(|_| !lit && strength > 0.0) else {
        return px(0.);
    };
    let radius = (index.abs_diff(anchor) as f32 * step * strength).min(max * strength);
    px((radius / DEPTH_QUANTUM).round() * DEPTH_QUANTUM)
}

/// A line's opacity and blur; out of view it skips the blur's copies and only dims as far as the most blurred line reads.
fn depth(
    index: usize,
    anchor: Option<usize>,
    lit: bool,
    strength: f32,
    ramp: (f32, f32),
    shown: Option<&RangeInclusive<usize>>,
) -> (f32, Pixels) {
    if lit
        || anchor.is_none()
        || strength <= 0.0
        || shown.is_none_or(|shown| shown.contains(&index))
    {
        return (
            depth_opacity(index, anchor, lit, strength),
            depth_blur(index, anchor, lit, strength, ramp),
        );
    }
    (fade_floor(strength) * BLURRED_INK, px(0.))
}

impl Render for LyricsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let config = ConfigModel::global(cx).read(cx);
        let config = config.config();
        let strength = if config.lyrics.lyrics_depth_blur {
            f32::from(config.lyrics.lyrics_depth_blur_strength) / 100.0
        } else {
            0.0
        };
        let time = lyric_time(cx);
        // Following would write over the drag in this very draw.
        if self.bar.grabbed.take() {
            self.auto_sync = false;
            self.slide = None;
        }

        let (mut active, mut lit, mut anchor) = (None, Vec::new(), None);
        if let Lyrics::Synced { lines, main } = &self.lyrics {
            active = active_main_index(lines, main, time);
            lit = active_secondary(lines, main, time, active);
            // A pause between lines keeps the focus where it was rather than snapping every line sharp.
            anchor = depth_anchor(lines, main, time, &lit);
        }
        let settling = match &self.lyrics {
            Lyrics::Synced { .. } => self.follow(active, cx),
            Lyrics::Plain(_) | Lyrics::Read(_) if self.auto_sync => {
                if let Some(target) = self.plain_scroll_target(cx) {
                    if let Some(slide) = &self.slide {
                        let progress = (slide.started.elapsed().as_secs_f64()
                            / slide.duration.as_secs_f64())
                        .min(1.0);
                        let eased = 1.0 - (1.0 - progress).powi(3);
                        let y = slide.from + (slide.to - slide.from) * eased as f32;
                        self.scroll.set_offset(point(self.scroll.offset().x, y));
                        if progress >= 1.0 {
                            self.slide = None;
                        }
                        true
                    } else {
                        self.scroll
                            .set_offset(point(self.scroll.offset().x, target));
                        false
                    }
                } else {
                    false
                }
            }
            _ => false,
        };
        // The sung words wear the cover's colour, clamped until it is legible on the background.
        let sung = sung_ink(window, cx);
        let large = self.large && (!theme::mobile::is_compact(cx) || theme::mobile::is_tablet(cx));
        let scale = if large {
            store::layout(cx).sheet.lyrics.scale()
        } else {
            store::layout(cx).sheet.panel_lyrics.scale()
        };
        // `text-lg` on the sheet, `text-sm` in the panel, times the reader's size.
        let words_size = if large { 1.125 } else { 0.875 } * scale;
        let ramp = match large {
            true => self.depth,
            false => PANEL_DEPTH,
        };
        let (plain_ink, reading_ink) = (
            style::white(PLAIN_ALPHA, cx),
            style::white(READING_ALPHA, cx),
        );
        let words = |el: gpui_kit::Div| {
            el.w_full()
                .max_w(rems(PLAIN_WIDTH))
                .mx_auto()
                .text_size(rems(words_size))
                .text_center()
                .font_medium()
                .line_height(relative(RELAXED))
                .text_color(plain_ink)
        };

        let body = match &self.lyrics {
            Lyrics::Idle => EmptyState::new(t("lyrics_idle"))
                .icon(icons::LYRICS)
                .compact()
                .into_any_element(),
            Lyrics::Failed(message) => EmptyState::failed(
                t("lyrics_load_failed"),
                cx.listener(|this, _, _, cx| {
                    this.lyrics = Lyrics::Loading;
                    this.retry(cx);
                    cx.notify();
                }),
            )
            .detail(message.clone())
            .compact()
            .into_any_element(),
            Lyrics::Loading => div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .when(large, |el| el.text_base())
                .when(!large, |el| el.text_sm())
                .text_color(style::white(BACKGROUND_ALPHA, cx))
                .child(t("loading_lyrics"))
                .into_any_element(),
            Lyrics::Plain(text) => self
                .scroller(cx)
                .py_4()
                .px_4()
                .child(words(div()).child(text.clone()))
                .into_any_element(),
            Lyrics::Read(lines) => self
                .scroller(cx)
                .py_4()
                .px_4()
                .child(words(div()).children(lines.iter().map(|(line, reading)| {
                    // A blank line still holds its height, so stanzas stay apart.
                    if line.trim().is_empty() {
                        return div().child("\u{a0}");
                    }
                    div()
                        .child(line.clone())
                        .children(reading.clone().map(|reading| {
                            div()
                                .text_size(rems(words_size * READING_SIZE))
                                .line_height(relative(SNUG))
                                .text_color(reading_ink)
                                .child(reading)
                        }))
                })))
                .into_any_element(),
            Lyrics::Synced { lines, .. } => {
                let paired = lines.iter().any(|line| line.opposite);
                let height = self.scroll.bounds().size.height;
                let shown = self.shown_lines();
                self.shown = shown.clone();
                let seek = Self::seeker(cx);
                let mut children = Vec::with_capacity(lines.len());
                for (index, line) in lines.iter().enumerate() {
                    let is_lit = Some(index) == active || lit.contains(&index);
                    if is_lit && (line.interlude || !line.chunks.is_empty()) {
                        let look = Look { paired, large };
                        let clock = self.clocks.entry(index).or_insert_with(|| {
                            let seek: Seek = std::rc::Rc::new(seek.clone());
                            cx.new(|cx| LineClock::new(index, line.clone(), look, seek, cx))
                        });
                        clock.update(cx, |clock, cx| clock.set_look(look, cx));
                        children.push(clock.clone().into_any_element());
                        continue;
                    }
                    let (opacity, blur) =
                        depth(index, anchor, is_lit, strength, ramp, shown.as_ref());
                    let row = LyricLine::new(index, start_ms(line), line.text.clone())
                        .scale(scale)
                        .reading(line.reading.clone())
                        .ink(sung)
                        .lit(is_lit)
                        .background(line.background)
                        .opposite(line.opposite)
                        .paired(paired)
                        .large(large)
                        .opacity(opacity)
                        .blur(blur)
                        .on_seek(seek.clone());
                    // An interlude not being played still shows its note, empty, the way Dioxus keeps it at 40%.
                    let row = if line.interlude {
                        row.interlude(0.)
                    } else {
                        row
                    };
                    children.push(row.into_any_element());
                }
                self.clocks
                    .retain(|index, _| Some(*index) == active || lit.contains(index));
                self.scroller(cx)
                    .child(div().h(height * COMFORT_OFFSET))
                    .children(children)
                    .child(div().h(height * (1.0 - COMFORT_OFFSET)))
                    .into_any_element()
            }
        };
        self.lit = lit;

        // The glide is the only thing here that moves between lines; a fill redraws its own line.
        if settling {
            motion::next_frame(window, cx);
        }

        let is_not_found =
            matches!(&self.lyrics, Lyrics::Plain(text) if text == &t("lyrics_not_found"));
        let scrollable = !is_not_found
            && matches!(
                self.lyrics,
                Lyrics::Plain(_) | Lyrics::Read(_) | Lyrics::Synced { .. }
            );
        let has_overflow = self.scroll.max_offset().y > px(0.);
        let body =
            match motion::span(Duration::from_millis(240), cx).filter(|_| self.upgrade_gen > 0) {
                Some(duration) => div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex()
                    .flex_col()
                    .child(body)
                    .with_motion(
                        ("lyrics-upgrade", self.upgrade_gen as usize),
                        Animation::new(duration).with_easing(ease_out_quint()),
                        |el, delta| el.opacity(0.35 + 0.65 * delta),
                    )
                    .into_any_element(),
                None => body,
            };
        v_flex()
            .relative()
            .size_full()
            .child(body)
            .when(scrollable, |panel| {
                panel.child(components::scroll::bar("lyrics-scrollbar", &self.bar))
            })
            .when(scrollable && has_overflow && !self.auto_sync, |panel| {
                panel.child(
                    components::FollowButton::new("lyrics-sync")
                        .on_click(cx.listener(|this, _, _, cx| this.rearm(cx))),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(start: f64, end: Option<f64>) -> Line {
        Line {
            start,
            end,
            text: "la".into(),
            reading: None,
            chunks: Vec::new(),
            background: false,
            opposite: false,
            interlude: false,
        }
    }

    fn background(start: f64, end: Option<f64>) -> Line {
        Line {
            background: true,
            ..line(start, end)
        }
    }

    #[test]
    fn marks_the_intro_and_the_instrumental_gaps() {
        let lines = with_interludes(vec![
            line(12.0, Some(15.0)),
            line(40.0, Some(43.0)),
            line(45.0, Some(48.0)),
        ]);

        let marks: Vec<bool> = lines.iter().map(|line| line.interlude).collect();
        assert_eq!(marks, vec![true, false, true, false, false]);
        assert_eq!(lines[0].start, 0.0);
        assert_eq!(lines[0].end, Some(12.0));
        assert_eq!(lines[2].start, 15.0);
        assert_eq!(lines[2].end, Some(40.0));
    }

    #[test]
    fn lines_out_of_order_draw_without_an_interlude_between_them() {
        let lines = with_interludes(vec![line(30.0, Some(33.0)), line(20.0, Some(23.0))]);
        assert!(lines[1..].iter().all(|line| !line.interlude));
    }

    #[test]
    fn the_gap_starts_after_a_background_line_outlasts_its_parent() {
        let lines = with_interludes(vec![
            line(1.0, Some(4.0)),
            background(3.0, Some(9.0)),
            line(30.0, Some(33.0)),
        ]);

        let marks: Vec<bool> = lines.iter().map(|line| line.interlude).collect();
        assert_eq!(marks, vec![false, false, true, false]);
        assert_eq!(lines[2].start, 9.0);
    }

    #[test]
    fn a_background_line_stays_lit_when_the_next_main_line_starts() {
        let lines = vec![
            line(63.167, Some(67.299)),
            background(65.48, Some(67.299)),
            line(66.236, Some(70.567)),
        ];
        let main = main_indices(&lines);

        assert_eq!(active_main_index(&lines, &main, 66.5), Some(2));
        assert_eq!(active_secondary(&lines, &main, 66.5, Some(2)), vec![0, 1]);
        assert!(active_secondary(&lines, &main, 67.5, Some(2)).is_empty());
    }

    #[test]
    fn an_untimed_background_line_runs_until_the_next_main_line() {
        let lines = vec![
            line(1.0, Some(2.0)),
            background(1.5, None),
            line(4.0, Some(6.0)),
        ];
        let main = main_indices(&lines);

        assert_eq!(active_secondary(&lines, &main, 3.0, None), vec![1]);
        assert!(active_secondary(&lines, &main, 4.5, Some(2)).is_empty());
    }

    #[test]
    fn plain_words_carry_their_readings_line_by_line() {
        let view = LyricsSource {
            plain: Some("안녕\n\nhello".into()),
            plain_romanized: vec![Some("annyeong".into()), None, None],
            synced: Vec::new(),
        };
        let Lyrics::Read(rows) = adopt(view) else {
            panic!("readings should split the words into lines");
        };
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].1.as_deref(), Some("annyeong"));
        assert_eq!(rows[2].1, None);
    }

    #[test]
    fn plain_words_without_readings_stay_one_block() {
        let view = LyricsSource {
            plain: Some("hello".into()),
            ..LyricsSource::default()
        };
        assert!(matches!(adopt(view), Lyrics::Plain(_)));
    }

    fn titled(start: f64, end: Option<f64>, text: &str) -> Line {
        Line {
            text: text.into(),
            ..line(start, end)
        }
    }

    #[test]
    fn a_blank_line_ends_the_one_before_it_and_takes_no_row() {
        let lines = fold_blanks(vec![
            titled(10.0, None, "la"),
            titled(14.0, None, "  "),
            titled(30.0, None, "da"),
        ]);

        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].end, Some(14.0));
        let lines = with_interludes(lines);
        let marks: Vec<bool> = lines.iter().map(|line| line.interlude).collect();
        assert_eq!(marks, vec![true, false, true, false]);
        assert_eq!(lines[2].start, 14.0);
    }

    #[test]
    fn a_blank_line_never_stretches_a_line_that_already_ends_sooner() {
        let lines = fold_blanks(vec![titled(10.0, Some(12.0), "la"), titled(14.0, None, "")]);
        assert_eq!(lines[0].end, Some(12.0));
    }

    #[test]
    fn synced_lyrics_of_nothing_but_blanks_are_not_found() {
        let blank = LyricLineView {
            start_ms: 1000,
            end_ms: None,
            text: " ".into(),
            chunks: Vec::new(),
            parent_line_index: None,
            background: false,
            opposite_turn: false,
            romanized: None,
        };
        let view = LyricsSource {
            synced: vec![blank],
            ..LyricsSource::default()
        };
        assert!(matches!(adopt(view), Lyrics::Plain(_)));
    }

    #[test]
    fn a_pause_between_lines_keeps_the_depth_on_the_line_just_sung() {
        let lines = vec![line(1.0, Some(2.0)), line(6.0, Some(7.0)), line(9.0, None)];
        let main = main_indices(&lines);

        assert_eq!(active_main_index(&lines, &main, 4.0), None);
        assert_eq!(depth_anchor(&lines, &main, 4.0, &[]), Some(0));
        assert_eq!(depth_anchor(&lines, &main, 0.5, &[]), Some(0));
        assert_eq!(depth_anchor(&lines, &main, 6.5, &[]), Some(1));
    }

    #[test]
    fn the_depth_fade_leaves_a_neighbour_most_of_its_ink() {
        assert!(depth_opacity(5, Some(4), false, 1.0) >= 0.9);
        assert!(fade_floor(1.0) >= 0.6);
    }

    #[test]
    fn lyrics_without_a_long_gap_are_left_alone() {
        let lines = vec![line(1.0, Some(4.0)), line(5.0, Some(8.0))];

        assert_eq!(with_interludes(lines.clone()), lines);
    }

    #[test]
    fn a_chunk_lights_over_its_own_span_and_then_holds() {
        let chunk = Chunk {
            start: 1.0,
            end: 1.5,
            range: 0..2,
        };

        assert_eq!(chunk_fill(&chunk, 0.5), 0.0);
        assert_eq!(chunk_fill(&chunk, 1.25), 0.5);
        assert_eq!(chunk_fill(&chunk, 9.0), 1.0);
    }

    #[test]
    fn earlier_chunks_finish_once_a_later_chunk_starts() {
        let chunks = [
            Chunk {
                start: 1.0,
                end: 1.3,
                range: 0..5,
            },
            // Overlapping fallback span that outlasts the next chunk.
            Chunk {
                start: 1.3,
                end: 1.65,
                range: 5..7,
            },
            Chunk {
                start: 1.35,
                end: 1.45,
                range: 7..13,
            },
        ];
        let fills = line_syllables(&chunks, 1.4);
        assert_eq!(fills[0].fill, 1.0);
        assert_eq!(fills[1].fill, 1.0);
        assert!(fills[2].fill > 0.0 && fills[2].fill < 1.0);
    }

    #[test]
    fn depth_leaves_the_lit_lines_alone_and_clamps_the_far_ones() {
        assert_eq!(depth_blur(4, Some(4), true, 1.0, SHEET_DEPTH), px(0.));
        assert_eq!(depth_blur(9, Some(4), false, 0.0, SHEET_DEPTH), px(0.));
        assert!(
            depth_blur(5, Some(4), false, 1.0, SHEET_DEPTH)
                < depth_blur(8, Some(4), false, 1.0, SHEET_DEPTH)
        );
        assert_eq!(depth_blur(8, Some(4), false, 1.0, SHEET_DEPTH), px(6.));
        assert_eq!(depth_blur(8, Some(4), false, 0.5, PANEL_DEPTH), px(2.));
        assert_eq!(depth_blur(5, Some(4), false, 1.0, PANEL_DEPTH), px(1.));
    }

    const STRENGTHS: [f32; 3] = [0.5, 1.0, 2.0];

    /// What a line reads as: its opacity, times the share of ink its blur leaves.
    fn brightness((opacity, blur): (f32, Pixels)) -> f32 {
        opacity * if blur > px(0.) { BLURRED_INK } else { 1.0 }
    }

    #[test]
    fn brightness_falls_with_distance_at_every_strength() {
        let shown = 0..=30;
        for strength in STRENGTHS {
            for ramp in [SHEET_DEPTH, PANEL_DEPTH] {
                let read =
                    |index| brightness(depth(index, Some(15), false, strength, ramp, Some(&shown)));
                for index in 15..80 {
                    assert!(read(index + 1) <= read(index), "{strength} {index}");
                }
                assert!(read(79) < read(16));
            }
        }
    }

    #[test]
    fn opacity_stays_between_the_floor_and_one() {
        for strength in [0.0, 0.5, 1.0, 2.0] {
            let floor = fade_floor(strength);
            assert!((0.0..=1.0).contains(&floor));
            for index in 0..100 {
                let opacity = depth_opacity(index, Some(4), false, strength);
                assert!((floor..=1.0).contains(&opacity), "{strength} {index}");
            }
        }
    }

    #[test]
    fn blur_grows_with_distance() {
        for strength in STRENGTHS {
            let blur = |index| depth_blur(index, Some(4), false, strength, SHEET_DEPTH);
            for index in 4..40 {
                assert!(blur(index + 1) >= blur(index));
            }
            assert!(blur(30) > blur(5));
        }
    }

    #[test]
    fn the_lines_in_view_skip_the_spacer_and_keep_a_margin() {
        assert_eq!(lines_in_view(0, 0, 0), None);
        assert_eq!(lines_in_view(42, 0, 12), Some(0..=11 + VIEW_MARGIN));
        assert_eq!(
            lines_in_view(42, 20, 35),
            Some(19 - VIEW_MARGIN..=34 + VIEW_MARGIN)
        );
    }

    #[test]
    fn lines_out_of_view_skip_the_blur_at_the_floor() {
        let (opacity, blur) = depth(99, Some(4), false, 1.0, SHEET_DEPTH, Some(&(0..=10)));
        assert_eq!(blur, px(0.));
        assert_eq!(opacity, fade_floor(1.0) * BLURRED_INK);
        assert!(depth(9, Some(4), false, 1.0, SHEET_DEPTH, Some(&(0..=10))).1 > px(0.));
    }

    #[gpui_kit::test]
    fn a_tick_only_redraws_the_lyrics_when_the_sung_line_changes(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        use crate::playhead_tests::{boot, counted};
        boot(cx);
        let (view, cx) = cx.add_window_view(|window, cx| LyricsView::new(true, window, cx));
        let lines = vec![line(0.0, Some(5.0)), line(6.0, Some(9.0))];
        let main = main_indices(&lines);
        view.update(cx, |view, _| view.lyrics = Lyrics::Synced { lines, main });
        cx.run_until_parked();
        let draws = counted(&view, cx);

        let tick = |cx: &mut gpui_kit::VisualTestContext| {
            cx.update(|_, cx| Playhead::global(cx).update(cx, |_, cx| cx.notify()));
            cx.run_until_parked();
        };
        tick(cx);
        assert_eq!(draws.get(), 1, "the first line began to be sung");
        for _ in 0..3 {
            tick(cx);
        }
        assert_eq!(
            draws.get(),
            1,
            "a tick inside the same line leaves the list alone"
        );
    }

    #[gpui_kit::test]
    fn better_words_found_mid_song_are_asked_for(cx: &mut gpui_kit::TestAppContext) {
        crate::playhead_tests::boot(cx);
        let (view, cx) = cx.add_window_view(|window, cx| LyricsView::new(true, window, cx));
        view.update(cx, |view, _| {
            view.key = Some("song".into());
            view.lyrics = Lyrics::Plain("la".into());
        });
        let asked = view.read_with(cx, |view, _| view.generation);
        let changed = |table, cx: &mut gpui_kit::VisualTestContext| {
            cx.update(|_, cx| Invalidation::global(cx).update(cx, |it, cx| it.mark(table, cx)));
            cx.executor().advance_clock(Duration::from_secs(2));
            cx.run_until_parked();
        };

        changed(Table::Tracks, cx);
        view.read_with(cx, |view, _| assert_eq!(view.generation, asked));
        changed(Table::Lyrics, cx);
        view.read_with(cx, |view, _| assert_eq!(view.generation, asked + 1));
    }

    #[gpui_kit::test]
    fn dragging_the_scrollbar_pauses_the_following(cx: &mut gpui_kit::TestAppContext) {
        use crate::playhead_tests::boot;
        use gpui_kit::{Modifiers, MouseButton};
        boot(cx);
        let (view, cx) = cx.add_window_view(|window, cx| LyricsView::new(true, window, cx));
        let words = vec!["la"; 400].join("\n");
        view.update(cx, |view, cx| {
            view.lyrics = Lyrics::Plain(words.into());
            cx.notify();
        });
        cx.run_until_parked();
        // The bar only shows itself once the words have moved, as they do while followed.
        view.update(cx, |view, cx| {
            view.scroll.set_offset(point(px(0.), px(-1.)));
            cx.notify();
        });
        cx.run_until_parked();
        view.read_with(cx, |view, _| assert!(view.auto_sync));

        let bounds = view.read_with(cx, |view, _| view.scroll.bounds());
        let grip = point(bounds.right() - px(6.), bounds.top() + px(12.));
        let drop = point(grip.x, bounds.center().y);
        cx.simulate_mouse_move(grip, None, Modifiers::default());
        cx.simulate_mouse_down(grip, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_move(drop, MouseButton::Left, Modifiers::default());
        cx.run_until_parked();

        view.read_with(cx, |view, _| {
            assert!(!view.auto_sync, "the reader holds the scroll now");
            assert!(view.scroll.offset().y < px(-100.), "the words moved");
        });
    }
}
