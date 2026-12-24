//! Wrapping for right-to-left text. GPUI breaks a line as if it always grew rightwards, so a line holding such text is broken here, before it is shaped.

use std::ops::Range;

use gpui_kit::{
    AnyElement, App, AvailableSpace, Bounds, Element, ElementId, GlobalElementId,
    InspectorElementId, IntoElement, LayoutId, LineLayout, ParentElement as _, Pixels,
    SharedString, Size, Style, Styled as _, TextRun, Window, div, px, size,
};

// Invisible marks that start a row, so it reads the way its whole line does whatever it begins with.
const LEFT_TO_RIGHT: char = '\u{200E}';
const RIGHT_TO_LEFT: char = '\u{200F}';
// Rows are summed glyph by glyph, which can miss the shaped width by a rounding error.
const ROUNDING: Pixels = px(0.01);

fn is_rtl_char(ch: char) -> bool {
    matches!(ch as u32, 0x0590..=0x08FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF)
}

/// Whether the first letter of `text` belongs to a right-to-left script.
pub fn is_rtl(text: &str) -> bool {
    text.chars()
        .find(|ch| is_rtl_char(*ch) || ch.is_alphabetic())
        .is_some_and(is_rtl_char)
}

/// `text` for a paragraph's place, each row in full whichever way it reads.
pub fn wrapped(text: impl Into<SharedString>) -> AnyElement {
    reflowed(text.into(), |rows| rows.text.into_any_element())
}

/// What `build` draws for `text`, handed the text broken to the room it gets when any of it runs right to left.
pub fn reflowed(text: SharedString, build: impl Fn(Rows) -> AnyElement + 'static) -> AnyElement {
    if !text.chars().any(is_rtl_char) {
        return build(Rows::whole(text));
    }
    Reflowed {
        text,
        build: Box::new(build),
        drawn: None,
    }
    .into_any_element()
}

/// Text broken into rows by newlines, and where its bytes went.
#[derive(Debug, Clone, PartialEq)]
pub struct Rows {
    pub text: SharedString,
    /// The original index of every row that a break put a direction mark before.
    breaks: Vec<usize>,
}

impl Rows {
    fn whole(text: SharedString) -> Self {
        Self {
            text,
            breaks: Vec::new(),
        }
    }

    /// Where the original text's `range` is now.
    pub fn range(&self, range: &Range<usize>) -> Range<usize> {
        let mark = RIGHT_TO_LEFT.len_utf8();
        let start = self.breaks.partition_point(|at| *at <= range.start);
        let end = self.breaks.partition_point(|at| *at < range.end);
        range.start + start * mark..range.end + end * mark
    }

    /// `text` broken at the spaces where its rows would outgrow `width`, `advance` giving the room a byte range takes.
    fn broken(text: &str, width: Pixels, advance: impl Fn(Range<usize>) -> Pixels) -> Self {
        let mut rows = String::with_capacity(text.len());
        let mut breaks = Vec::new();
        let (mut row, mut rtl) = (px(0.), is_rtl(text));
        let mut at = 0;
        for word in text.split_inclusive([' ', '\n']) {
            let end = at + word.len();
            let letters = at..at + word.trim_end().len();
            let fits = letters.is_empty() || row + advance(letters) <= width + ROUNDING;
            if !fits && rows.ends_with(' ') {
                rows.pop();
                rows.push('\n');
                rows.push(if rtl { RIGHT_TO_LEFT } else { LEFT_TO_RIGHT });
                breaks.push(at);
                row = px(0.);
            }
            rows.push_str(word);
            row += advance(at..end);
            at = end;
            if word.ends_with('\n') {
                (row, rtl) = (px(0.), is_rtl(&text[at..]));
            }
        }
        Self {
            text: rows.into(),
            breaks,
        }
    }

    /// Only the first `most` rows, the last of them ending in an ellipsis when more were cut.
    fn clamped(mut self, most: usize) -> Self {
        let mut ends = self.text.match_indices('\n').map(|(at, _)| at);
        if let Some(end) = ends.nth(most.saturating_sub(1)) {
            let kept = &self.text[..end];
            let kept = kept.rsplit_once(' ').map_or(kept, |(kept, _)| kept);
            self.text = format!("{kept}…").into();
        }
        self
    }
}

/// How much of the line each glyph takes, by the byte it starts at, whichever order the platform lists them in.
fn advances(line: &LineLayout) -> Vec<(usize, Pixels)> {
    let glyphs = line.runs.iter().flat_map(|run| &run.glyphs);
    let mut glyphs: Vec<_> = glyphs
        .map(|glyph| (glyph.position.x, glyph.index))
        .collect();
    glyphs.sort_by(|a, b| a.0.as_f32().total_cmp(&b.0.as_f32()));
    let ends = glyphs.iter().skip(1).map(|next| next.0).chain([line.width]);
    let mut taken: Vec<_> = glyphs
        .iter()
        .zip(ends)
        .map(|((x, index), end)| (*index, end - *x))
        .collect();
    taken.sort_by_key(|(index, _)| *index);
    taken
}

struct Reflowed {
    text: SharedString,
    build: Box<dyn Fn(Rows) -> AnyElement>,
    drawn: Option<AnyElement>,
}

/// The text style a [`Reflowed`] measures and draws with.
#[derive(Clone)]
struct Type {
    size: Pixels,
    leading: Pixels,
    most: Option<usize>,
    run: TextRun,
}

impl Type {
    fn of(window: &Window) -> Self {
        let style = window.text_style();
        let size = style.font_size.to_pixels(window.rem_size());
        let leading = style.line_height.to_pixels(size.into(), window.rem_size());
        Self {
            size,
            leading: window.pixel_snap(leading),
            most: style.line_clamp,
            run: style.to_run(0),
        }
    }

    fn run(&self, text: &str) -> [TextRun; 1] {
        [TextRun {
            len: text.len(),
            ..self.run.clone()
        }]
    }

    fn rows(&self, text: &SharedString, width: Pixels, window: &Window) -> Rows {
        let mut lines = Vec::new();
        let mut start = 0;
        for line in text.split('\n') {
            let shaped = window
                .text_system()
                .layout_line(line, self.size, &self.run(line), None);
            let taken = advances(&shaped);
            lines.extend(taken.into_iter().map(|(index, room)| (start + index, room)));
            start += line.len() + 1;
        }
        let rows = Rows::broken(text, width, |range| {
            let from = lines.partition_point(|(index, _)| *index < range.start);
            let to = lines.partition_point(|(index, _)| *index < range.end);
            lines[from..to].iter().map(|(_, room)| *room).sum()
        });
        match self.most {
            Some(most) => rows.clamped(most),
            None => rows,
        }
    }

    fn measure(&self, rows: &Rows, window: &Window) -> Size<Pixels> {
        let mut widest = px(0.);
        let mut count = 0;
        for line in rows.text.split('\n') {
            let text = window.text_system();
            let shaped = text.layout_line(line, self.size, &self.run(line), None);
            widest = widest.max(shaped.width);
            count += 1;
        }
        size(widest.ceil(), self.leading * count as f32)
    }
}

impl IntoElement for Reflowed {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}

impl Element for Reflowed {
    type RequestLayoutState = Type;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        _: &mut App,
    ) -> (LayoutId, Type) {
        let (text, style) = (self.text.clone(), Type::of(window));
        let measured = style.clone();
        let id = window.request_measured_layout(Style::default(), move |known, room, window, _| {
            let width = known.width.or(match room.width {
                AvailableSpace::Definite(width) => Some(width),
                _ => None,
            });
            let rows = match width {
                Some(width) => measured.rows(&text, width, window),
                None => Rows::whole(text.clone()),
            };
            measured.measure(&rows, window)
        });
        (id, style)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        style: &mut Type,
        window: &mut Window,
        cx: &mut App,
    ) {
        let rows = style.rows(&self.text, bounds.size.width, window);
        let mut drawn = div()
            .w(bounds.size.width)
            .whitespace_nowrap()
            .child((self.build)(rows))
            .into_any_element();
        drawn.prepaint_as_root(bounds.origin, bounds.size.into(), window, cx);
        self.drawn = Some(drawn);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut Type,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(drawn) = &mut self.drawn {
            drawn.paint(window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `text` broken at `width` letters, whatever each takes to store.
    fn broken(text: &str, width: usize) -> Rows {
        let room = |range: Range<usize>| px(text[range].chars().count() as f32);
        Rows::broken(text, px(width as f32), room)
    }

    #[test]
    fn a_line_breaks_into_rows_that_keep_its_direction_and_every_word() {
        let rows = broken("שלום Discord עולם גדול", 12);
        assert_eq!(rows.text.as_ref(), "שלום Discord\n\u{200F}עולם גדול");
        let rows = broken("play שלום עולם now", 9);
        assert_eq!(rows.text.as_ref(), "play שלום\n\u{200E}עולם now");
        // A word on its own too long for a row, and the space a row ends with, break nothing.
        assert_eq!(broken("שלוםעולם אב", 4).breaks, [17]);
        assert_eq!(broken("שלום עולם ", 9).text.as_ref(), "שלום עולם ");
    }

    #[test]
    fn a_word_is_found_again_after_the_breaks_before_it() {
        let text = "שלום עולם גדול";
        let rows = broken(text, 5);
        assert_eq!(rows.text.lines().count(), 3);
        let mut at = 0;
        for word in text.split_inclusive(' ') {
            let now = rows.range(&(at..at + word.len()));
            assert_eq!(rows.text[now].trim_end(), word.trim_end());
            at += word.len();
        }
    }

    #[test]
    fn a_clamp_says_that_rows_were_cut() {
        let rows = broken("אב גד הו זח", 5);
        assert_eq!(rows.clone().clamped(2), rows);
        assert_eq!(rows.clamped(1).text.as_ref(), "אב…");
    }

    #[test]
    fn the_first_letter_decides_the_direction() {
        assert!(is_rtl("12 مرحبا world"));
        assert!(!is_rtl("Hello مرحبا"));
        assert!(!is_rtl("12"));
    }

    #[test]
    fn a_glyph_takes_the_same_room_in_either_order() {
        let line = |glyphs: [(usize, f32); 3]| LineLayout {
            width: px(35.),
            runs: vec![gpui_kit::ShapedRun {
                font_id: gpui_kit::FontId(0),
                glyphs: glyphs
                    .map(|(index, x)| gpui_kit::ShapedGlyph {
                        id: gpui_kit::GlyphId(0),
                        position: gpui_kit::point(px(x), px(0.)),
                        index,
                        is_emoji: false,
                    })
                    .to_vec(),
            }],
            ..Default::default()
        };
        let taken = vec![(0, px(5.)), (2, px(20.)), (4, px(10.))];
        assert_eq!(advances(&line([(0, 30.), (2, 10.), (4, 0.)])), taken);
        assert_eq!(advances(&line([(4, 0.), (2, 10.), (0, 30.)])), taken);
    }
}
