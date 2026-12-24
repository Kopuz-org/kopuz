//! Clip the sung layer against shaped text, preserving wrapping and syllable timing.

use std::ops::Range;

use gpui_kit::{
    AnyElement, App, Bounds, ContentMask, Element, ElementId, GlobalElementId, HighlightStyle,
    Hsla, InspectorElementId, IntoElement, LayoutId, LineLayout, Pixels, SharedString, StyledText,
    TextAlign, TextRun, Window, WrappedLine, point, px, size,
};

use crate::bidi;

// The soft band either side of the wipe's edge, as a share of the syllable: the Dioxus gradient's 8% of 220%.
const BAND: f32 = 0.088;
// GPUI paints with no per-layer opacity, so the band is stepped through this many translucent slices.
const FEATHER_STEPS: usize = 5;

/// One sung word or syllable: its byte range of the line and how far the voice is through it.
#[derive(Debug, Clone, PartialEq)]
pub struct Syllable {
    pub range: Range<usize>,
    pub fill: f32,
}

/// One visual row of the wrapped text: its byte range, shaped line, and where it is drawn.
struct Row {
    range: Range<usize>,
    shaped: std::sync::Arc<LineLayout>,
    left: Pixels,
    x: Pixels,
    y: Pixels,
    offset: usize,
}

/// The left and right edge of the glyphs of `range`, whichever order the platform lists them in.
fn extent(line: &LineLayout, range: Range<usize>) -> Option<(Pixels, Pixels)> {
    let mut glyphs: Vec<(Pixels, usize)> = line
        .runs
        .iter()
        .flat_map(|run| &run.glyphs)
        .map(|glyph| (glyph.position.x, glyph.index))
        .collect();
    // macOS lists right-to-left glyphs from the left edge, Linux from the right.
    glyphs.sort_by(|a, b| a.0.as_f32().total_cmp(&b.0.as_f32()));
    let mut edges: Option<(Pixels, Pixels)> = None;
    for (at, &(left, index)) in glyphs.iter().enumerate() {
        if range.contains(&index) {
            let right = glyphs.get(at + 1).map_or(line.width, |next| next.0);
            edges = Some((edges.map_or(left, |held| held.0), right));
        }
    }
    edges
}

/// Whether `ch` belongs to the glyph before it, as marks, vowel signs and joiners do.
fn is_cluster_continuation(ch: char) -> bool {
    let cp = ch as u32;
    matches!(
        cp,
        0x0300..=0x036F
            | 0x0591..=0x05C7
            | 0x0610..=0x061A
            | 0x064B..=0x065F
            | 0x0670
            | 0x06D6..=0x06ED
            | 0x0900..=0x0903
            | 0x093A..=0x094F
            | 0x0951..=0x0957
            | 0x0962..=0x0963
            | 0x0981..=0x0983
            | 0x09BC..=0x09CD
            | 0x0A01..=0x0A03
            | 0x0A3C..=0x0A4D
            | 0x0A81..=0x0A83
            | 0x0ABC..=0x0ACD
            | 0x0AE2..=0x0AE3
            | 0x0B01..=0x0B03
            | 0x0B3C..=0x0B4D
            | 0x0B82
            | 0x0BBE..=0x0BCD
            | 0x0BD7
            | 0x0C00..=0x0C04
            | 0x0C3E..=0x0C4D
            | 0x0C81..=0x0C83
            | 0x0CBC..=0x0CCD
            | 0x0D00..=0x0D03
            | 0x0D3B..=0x0D4D
            | 0x0E31
            | 0x0E34..=0x0E3A
            | 0x0E47..=0x0E4E
            | 0x200C..=0x200D
            | 0xFE00..=0xFE0F
    )
}

/// Whether `ch` joins the consonant after it into one glyph, as a virama does.
fn binds_following_cluster(ch: char) -> bool {
    let cp = ch as u32;
    matches!(
        cp,
        0x094D | 0x09CD | 0x0A4D | 0x0ACD | 0x0B4D | 0x0BCD | 0x0C4D | 0x0CCD | 0x0D4D | 0x200D
    )
}

/// `range` widened to whole characters and to every mark or conjunct a glyph takes with it.
fn snap_cluster_range(source: &str, range: &Range<usize>) -> Range<usize> {
    let len = source.len();
    let mut start = range.start.min(len);
    let mut end = range.end.min(len);
    while start > 0 && !source.is_char_boundary(start) {
        start -= 1;
    }
    while end < len && !source.is_char_boundary(end) {
        end += 1;
    }
    while start > 0 {
        let Some(ch) = source[start..].chars().next() else {
            break;
        };
        let prev_binds = source[..start]
            .chars()
            .next_back()
            .is_some_and(binds_following_cluster);
        if is_cluster_continuation(ch) || prev_binds {
            start -= source[..start]
                .chars()
                .next_back()
                .map_or(0, char::len_utf8);
        } else {
            break;
        }
    }
    while end < len {
        let Some(ch) = source[end..].chars().next() else {
            break;
        };
        let prev_binds = source[..end]
            .chars()
            .next_back()
            .is_some_and(binds_following_cluster);
        if is_cluster_continuation(ch) || prev_binds {
            end += ch.len_utf8();
        } else {
            break;
        }
    }
    start..end.max(start)
}

pub struct KaraokeText {
    text: StyledText,
    source: SharedString,
    color: Hsla,
    bright: Vec<WrappedLine>,
    run: Option<(Pixels, Option<Pixels>, TextRun)>,
    syllables: Vec<Syllable>,
}

impl KaraokeText {
    /// The line in full rows whichever way it reads, its syllables lit by their fills.
    pub fn line(
        source: SharedString,
        color: Hsla,
        dim: Hsla,
        syllables: Vec<Syllable>,
    ) -> AnyElement {
        bidi::reflowed(source, move |rows| {
            let moved = syllables.iter().map(|syllable| Syllable {
                range: rows.range(&syllable.range),
                fill: syllable.fill,
            });
            let syllables = moved.collect();
            Self::new(rows.text, color, dim, syllables).into_any_element()
        })
    }

    fn new(source: SharedString, color: Hsla, dim: Hsla, syllables: Vec<Syllable>) -> Self {
        let text = StyledText::new(source.clone()).with_highlights([(
            0..source.len(),
            HighlightStyle {
                color: Some(dim),
                ..Default::default()
            },
        )]);
        Self {
            text,
            source,
            color,
            bright: Vec::new(),
            run: None,
            syllables,
        }
    }

    fn rows(&self, align: TextAlign) -> (Vec<Row>, Pixels) {
        let layout = self.text.layout();
        let bounds = layout.bounds();
        let height = layout.line_height();
        let mut rows = Vec::new();
        let mut offset = 0;
        let mut y = bounds.origin.y;
        for line in layout.line_layouts() {
            let shaped = &line.unwrapped_layout;
            let ends = line
                .wrap_boundaries
                .iter()
                .map(|boundary| shaped.runs[boundary.run_ix].glyphs[boundary.glyph_ix].index)
                .chain([line.len()]);
            let mut start = 0;
            for end in ends {
                let (left, right) = extent(shaped, start..end).unwrap_or_default();
                let width = right - left;
                let inset = match align {
                    TextAlign::Center => (bounds.size.width - width) / 2.,
                    TextAlign::Right => bounds.size.width - width,
                    _ => px(0.),
                };
                rows.push(Row {
                    range: offset + start..offset + end,
                    shaped: shaped.clone(),
                    left,
                    x: bounds.origin.x + inset,
                    y,
                    offset,
                });
                start = end;
                y += height;
            }
            offset += line.len() + 1;
        }
        (rows, height)
    }

    /// Where a syllable's glyphs sit, one box per row it spans, plus whether the run flows RTL.
    fn segments(
        source: &str,
        range: &Range<usize>,
        rows: &[Row],
        height: Pixels,
    ) -> (Vec<Bounds<Pixels>>, bool) {
        let snapped = snap_cluster_range(source, range);
        // The space after a phrase that reads against its line is drawn before all of it, not after its last word.
        let word = source[snapped.clone()].trim_end().len();
        let snapped = snapped.start..snapped.start + word;
        let rtl = bidi::is_rtl(&source[snapped.clone()]);
        let mut segments = Vec::new();
        for row in rows {
            let start = snapped.start.max(row.range.start);
            let end = snapped.end.min(row.range.end);
            if start >= end {
                continue;
            }
            let rel_start = start - row.offset;
            let rel_end = end - row.offset;
            let Some((left, right)) = extent(&row.shaped, rel_start..rel_end) else {
                continue;
            };
            if right > left {
                segments.push(Bounds::new(
                    point(row.x + left - row.left, row.y),
                    size(right - left, height),
                ));
            }
        }
        (segments, rtl)
    }

    /// The lit boxes and the alpha each is painted at: solid up to the wipe's edge, then a stepped feather.
    fn masks(&self, rows: &[Row], height: Pixels) -> Vec<(Bounds<Pixels>, f32)> {
        let mut masks = Vec::new();
        for syllable in &self.syllables {
            if syllable.fill <= 0. {
                continue;
            }
            let (segments, rtl) = Self::segments(&self.source, &syllable.range, rows, height);
            for (from, to, alpha) in feather(syllable.fill) {
                masks.extend(
                    span_segments(&segments, from, to, rtl)
                        .into_iter()
                        .map(|mask| (mask, alpha)),
                );
            }
        }
        masks
    }

    fn shape(&self, color: Hsla, window: &mut Window) -> Vec<WrappedLine> {
        let Some((font_size, wrap_width, run)) = self.run.clone() else {
            return Vec::new();
        };
        let run = TextRun { color, ..run };
        window
            .text_system()
            .shape_text(self.source.clone(), font_size, &[run], wrap_width, None)
            .map(|lines| lines.into_vec())
            .unwrap_or_else(|error| {
                tracing::warn!(%error, "could not shape karaoke text");
                Vec::new()
            })
    }
}

/// The share of a syllable lit by `fill`, as (from, to, alpha) spans along it.
fn feather(fill: f32) -> Vec<(f32, f32, f32)> {
    let edge = -BAND + (1. + 2. * BAND) * fill.clamp(0., 1.);
    let mut spans = vec![(0., edge - BAND, 1.)];
    let step = 2. * BAND / FEATHER_STEPS as f32;
    for index in 0..FEATHER_STEPS {
        let from = edge - BAND + step * index as f32;
        let alpha = 1. - (index as f32 + 0.5) / FEATHER_STEPS as f32;
        spans.push((from, from + step, alpha));
    }
    spans
        .into_iter()
        .map(|(from, to, alpha)| (from.clamp(0., 1.), to.clamp(0., 1.), alpha))
        .filter(|(from, to, _)| to > from)
        .collect()
}

/// The part of the row boxes lying between `from` and `to`, as shares of their combined width, from the right edge when `rtl`.
fn span_segments(
    segments: &[Bounds<Pixels>],
    from: f32,
    to: f32,
    rtl: bool,
) -> Vec<Bounds<Pixels>> {
    let total = segments
        .iter()
        .map(|segment| segment.size.width)
        .sum::<Pixels>();
    let (from, to) = (total * from, total * to);
    let mut walked = px(0.);
    segments
        .iter()
        .filter_map(|segment| {
            let start = walked;
            walked += segment.size.width;
            let left = from.max(start);
            let right = to.min(walked);
            (right > left).then(|| {
                let width = right - left;
                let x = if rtl {
                    segment.origin.x + segment.size.width - (right - start)
                } else {
                    segment.origin.x + left - start
                };
                Bounds::new(point(x, segment.origin.y), size(width, segment.size.height))
            })
        })
        .collect()
}

#[cfg(test)]
fn filled_segments(segments: &[Bounds<Pixels>], fill: f32) -> Vec<Bounds<Pixels>> {
    span_segments(segments, 0., fill.clamp(0., 1.), false)
}

impl IntoElement for KaraokeText {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}

impl Element for KaraokeText {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        self.text.request_layout(id, inspector, window, cx)
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        state: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.text.prepaint(id, inspector, bounds, state, window, cx);
        let layouts = self.text.layout().line_layouts();
        let Some(first) = layouts.first() else { return };
        let mut style = window.text_style();
        style.color = self.color;
        let run = style.to_run(self.source.len());
        self.run = Some((first.font_size(), first.wrap_width, run));
        self.bright = self.shape(self.color, window);
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        state: &mut (),
        prepaint: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.text
            .paint(id, inspector, bounds, state, prepaint, window, cx);
        let layout = self.text.layout();
        let text_bounds = layout.bounds();
        let line_height = layout.line_height();
        let align = window.text_style().text_align;
        let (rows, height) = self.rows(align);
        let paint = |lines: &[WrappedLine], mask, window: &mut Window, cx: &mut App| {
            window.with_content_mask(Some(ContentMask { bounds: mask }), |window| {
                let mut origin = text_bounds.origin;
                for line in lines {
                    if let Err(error) =
                        line.paint(origin, line_height, align, Some(text_bounds), window, cx)
                    {
                        tracing::warn!(%error, "could not paint karaoke text");
                    }
                    origin.y += line.size(line_height).height;
                }
            });
        };

        let masks = self.masks(&rows, height);
        // The solid fill uses the layer shaped in prepaint; each feather step gets one of its own.
        let mut layers: Vec<(f32, Vec<WrappedLine>)> = Vec::new();
        // GPUI's own layer for a line ignores its alignment, so centered sung text could land under the dim.
        window.paint_layer(text_bounds, |window| {
            for (mask, alpha) in masks {
                if alpha >= 1. {
                    paint(&self.bright, mask, window, cx);
                    continue;
                }
                let index = match layers.iter().position(|(held, _)| *held == alpha) {
                    Some(index) => index,
                    None => {
                        let lines = self.shape(self.color.alpha(self.color.a * alpha), window);
                        layers.push((alpha, lines));
                        layers.len() - 1
                    }
                };
                paint(&layers[index].1, mask, window, cx);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wrapped_word_fills_across_rows_without_lighting_the_next_row_early() {
        let rows = [
            Bounds::new(point(px(10.), px(20.)), size(px(60.), px(24.))),
            Bounds::new(point(px(5.), px(44.)), size(px(40.), px(24.))),
        ];
        let halfway = filled_segments(&rows, 0.5);
        assert_eq!(halfway.len(), 1);
        assert_eq!(halfway[0].size.width, px(50.));
        let later = filled_segments(&rows, 0.8);
        assert_eq!(later[0], rows[0]);
        assert_eq!(later[1].origin, rows[1].origin);
        assert_eq!(later[1].size.width, px(20.));
        assert!(filled_segments(&rows, 0.).is_empty());
        assert_eq!(filled_segments(&rows, 1.), rows);
    }

    #[test]
    fn rtl_arabic_syllables_wipe_right_to_left() {
        let seg = [Bounds::new(
            point(px(10.), px(20.)),
            size(px(100.), px(24.)),
        )];
        let half = span_segments(&seg, 0., 0.5, true);
        assert_eq!(half.len(), 1);
        assert_eq!(half[0].origin.x, px(60.));
        assert_eq!(half[0].size.width, px(50.));
    }

    #[test]
    fn indic_conjunct_and_arabic_diacritic_clusters_stay_intact() {
        // Devanagari "क्ष" (क + ् + ष) must not split across the virama.
        let hindi = "नमस्ते क्ष";
        let ksha_start = hindi.find('क').unwrap();
        let virama_end = ksha_start + 'क'.len_utf8() + '\u{094D}'.len_utf8();
        let snapped = snap_cluster_range(hindi, &(ksha_start..virama_end));
        assert_eq!(&hindi[snapped], "क्ष");

        // Arabic base letter + fatha diacritic stays grouped together.
        let arabic = "سَلام";
        let base_end = 'س'.len_utf8();
        let snapped_ar = snap_cluster_range(arabic, &(0..base_end));
        assert_eq!(&arabic[snapped_ar], "سَ");
    }

    #[test]
    fn tamil_words_snap_to_themselves() {
        let words = ["காதல் ", "என்றும் ", "வாழ்க ", "நண்பா"];
        let line = words.concat();
        let mut start = 0;
        for word in words {
            let range = start..start + word.len();
            assert_eq!(snap_cluster_range(&line, &range), range, "{word}");
            start = range.end;
        }
        // A vowel sign still stays with its consonant.
        assert_eq!(snap_cluster_range("கா", &(0..3)), 0..6);
    }

    #[test]
    fn a_right_to_left_word_has_the_same_box_in_either_glyph_order() {
        let line = |glyphs: [(usize, f32); 4]| LineLayout {
            width: px(40.),
            len: 8,
            runs: vec![gpui_kit::ShapedRun {
                font_id: gpui_kit::FontId(0),
                glyphs: glyphs
                    .map(|(index, x)| gpui_kit::ShapedGlyph {
                        id: gpui_kit::GlyphId(0),
                        position: point(px(x), px(0.)),
                        index,
                        is_emoji: false,
                    })
                    .to_vec(),
            }],
            ..Default::default()
        };
        // Four two-byte letters, the first of them at the right edge.
        let logical = line([(0, 30.), (2, 20.), (4, 10.), (6, 0.)]);
        let visual = line([(6, 0.), (4, 10.), (2, 20.), (0, 30.)]);
        for shaped in [logical, visual] {
            assert_eq!(extent(&shaped, 0..4), Some((px(20.), px(40.))));
            assert_eq!(extent(&shaped, 4..8), Some((px(0.), px(20.))));
            assert_eq!(extent(&shaped, 0..8), Some((px(0.), px(40.))));
            assert_eq!(extent(&shaped, 8..8), None);
        }
    }

    #[test]
    fn the_last_word_of_an_embedded_phrase_is_only_as_wide_as_its_letters() {
        // A Hebrew line around "ab cd": the space after the phrase is at 10, left of all of it.
        let source = "א ab cd ב";
        let glyphs = [
            (0, 80.),
            (2, 70.),
            (3, 20.),
            (4, 30.),
            (5, 40.),
            (6, 50.),
            (7, 60.),
            (8, 10.),
            (9, 0.),
        ];
        let glyphs = glyphs.map(|(index, x)| gpui_kit::ShapedGlyph {
            id: gpui_kit::GlyphId(0),
            position: point(px(x), px(0.)),
            index,
            is_emoji: false,
        });
        let row = Row {
            range: 0..source.len(),
            shaped: std::sync::Arc::new(LineLayout {
                width: px(90.),
                len: source.len(),
                runs: vec![gpui_kit::ShapedRun {
                    font_id: gpui_kit::FontId(0),
                    glyphs: glyphs.to_vec(),
                }],
                ..Default::default()
            }),
            left: px(0.),
            x: px(0.),
            y: px(0.),
            offset: 0,
        };
        let (boxes, rtl) = KaraokeText::segments(source, &(6..9), &[row], px(24.));
        assert!(!rtl);
        assert_eq!(
            boxes,
            [Bounds::new(point(px(50.), px(0.)), size(px(20.), px(24.)))]
        );
    }

    #[test]
    fn the_wipe_feathers_its_edge_and_lands_whole() {
        assert!(feather(0.).is_empty());
        let halfway = feather(0.5);
        assert_eq!(halfway[0].2, 1.);
        assert!(halfway.windows(2).all(|pair| pair[1].2 < pair[0].2));
        assert_eq!(feather(1.)[0], (0., 1., 1.));
    }

    struct Fixture {
        text: gpui_kit::SharedString,
        fill: f32,
        layout: std::rc::Rc<std::cell::RefCell<Option<gpui_kit::TextLayout>>>,
    }

    impl gpui_kit::Render for Fixture {
        fn render(&mut self, _: &mut Window, _: &mut gpui_kit::Context<Self>) -> impl IntoElement {
            use gpui_kit::{ParentElement as _, Styled as _};
            let karaoke = KaraokeText::new(
                self.text.clone(),
                gpui_kit::white(),
                gpui_kit::black(),
                vec![Syllable {
                    range: 0..self.text.len(),
                    fill: self.fill,
                }],
            );
            *self.layout.borrow_mut() = Some(karaoke.text.layout().clone());
            gpui_kit::div()
                .w(px(160.))
                .text_size(px(24.))
                .text_center()
                .child(karaoke)
        }
    }

    #[gpui_kit::test]
    fn native_text_keeps_identical_wrapping_as_words_fill(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        let layout = std::rc::Rc::new(std::cell::RefCell::new(None));
        let view = cx.add_window({
            let layout = layout.clone();
            move |_, _| Fixture {
                text: "深海 52Hz — words across several wrapped lines".into(),
                fill: 0.,
                layout,
            }
        });
        let before = cx
            .update_window(view.into(), |_, window, cx| {
                window.draw(cx).clear(cx);
                let layout = layout.borrow();
                let layout = layout.as_ref().unwrap();
                (layout.bounds(), layout.wrapped_text())
            })
            .unwrap();
        cx.update_window(view.into(), |root, window, cx| {
            root.downcast::<Fixture>().unwrap().update(cx, |view, cx| {
                view.fill = 0.5;
                cx.notify();
            });
            window.draw(cx).clear(cx);
        })
        .unwrap();
        let layout = layout.borrow();
        let layout = layout.as_ref().unwrap();
        assert_eq!(layout.bounds(), before.0);
        assert_eq!(layout.wrapped_text(), before.1);
        assert!(layout.bounds().size.height > layout.line_height());
    }
}
