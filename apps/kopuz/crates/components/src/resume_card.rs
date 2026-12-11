//! The card a page opens with to pick the last queue back up: a cover, the track, and one button.

use std::rc::Rc;

use gpui_kit::component::h_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, px, rems,
};
use store::{Navigator, Pictured, Route, Target};

use crate::format::{t, t_with};
use crate::menus::{Picture, WithContextMenu as _};
use crate::track_meta::{MetaLayout, NowPlayingMeta};
use crate::transport::PlayPauseButton;
use crate::{Cover, focus, measure, menus, motion, phone, style};

const HOVER: u64 = 0;
const WASH: u64 = 1;
const COVER: u64 = 2;
const ROOM: u64 = 3;

/// The cover on the stage, against the 88px it used to be.
const STAGE_COVER: f32 = 132.;
/// The cover once the card is too narrow for the stage's.
const NARROW_COVER: f32 = 76.;

type Press = Rc<dyn Fn(&mut Window, &mut App)>;

/// The queue the last session was interrupted in, and the one button that picks it up.
#[derive(IntoElement)]
pub struct ResumeCard {
    id: SharedString,
    track: api::TrackInfo,
    left: usize,
    playing: bool,
    toggle: Option<Press>,
}

impl ResumeCard {
    pub fn new(id: impl Into<SharedString>, track: &api::TrackInfo) -> Self {
        Self {
            id: id.into(),
            track: track.clone(),
            left: 0,
            playing: false,
            toggle: None,
        }
    }

    /// How many tracks are still queued after this one.
    pub fn left(mut self, left: usize) -> Self {
        self.left = left;
        self
    }

    pub fn playing(mut self, playing: bool) -> Self {
        self.playing = playing;
        self
    }

    pub fn on_toggle(mut self, toggle: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.toggle = Some(Rc::new(toggle));
        self
    }
}

impl RenderOnce for ResumeCard {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let key = self.id;
        let track = self.track;
        let route = match track.album_id.is_empty() {
            false => Some(Route::Album(track.album_id.clone().into())),
            true => Route::artist_of(&track),
        };
        let target = Target::track(track.key.clone(), track.title.clone());
        let focus = focus::handle(format!("resume-focus:{key}"), window, cx);
        let focused = focus.is_focused(window);
        let room = measure::width(motion::channel(&key, ROOM), window, cx);
        let threshold = style::to_px(rems(30.), window);
        let narrow = phone::is_compact(cx)
            || room.below_or(threshold, window.viewport_size().width < threshold, cx);
        let (pointer_over, pointer) = motion::hovered(motion::channel(&key, HOVER), window, cx);
        let over = pointer_over || focused;
        let material = crate::skin::material();
        let m3 = theme::m3(cx);
        let wash = motion::color(
            motion::channel(&key, WASH),
            match (material, over) {
                (true, true) => m3.surface_container_high,
                (true, false) => m3.surface_container,
                (false, true) => style::white(style::HOVER, cx),
                (false, false) => style::white(style::RAISED, cx),
            },
            window,
            cx,
        );
        let toggle = self.toggle;
        let picture = Picture::new(
            track.artwork.as_ref(),
            Pictured::Track {
                artist: track.artist.clone().into(),
                title: track.title.clone().into(),
            },
        );
        let m3_radius = crate::m3::ShapeScale::of(window).large_increased;

        let card = h_flex()
            .id(key.clone())
            .relative()
            .w_full()
            // `overflow_hidden` zeroes the automatic minimum height, so the scroller would crush it.
            .flex_none()
            .map(|card| match narrow {
                true => card.gap_4().p_4(),
                false => card.gap_6().p_6(),
            })
            .items_center()
            .overflow_hidden()
            .map(|card| match material {
                true => card.rounded(m3_radius),
                false => card
                    .rounded(style::radius_xl())
                    .border_1()
                    .border_color(style::white(style::BORDER_SOFT, cx)),
            })
            .bg(wash)
            .cursor_pointer()
            .on_hover(motion::track(pointer))
            .on_click(move |_, _, cx| {
                if let Some(route) = route.clone() {
                    Navigator::navigate(route, cx)
                }
            })
            .child(
                Cover::new(track.artwork.as_ref())
                    .size(match narrow {
                        true => px(NARROW_COVER),
                        false => px(STAGE_COVER),
                    })
                    .rounded(style::to_px(style::radius_lg(), window))
                    .zoom(motion::channel(&key, COVER), over)
                    .spot(picture.as_ref().map(Picture::spot)),
            )
            .child(
                NowPlayingMeta::new(SharedString::from(format!("{key}-meta")), &track)
                    .layout(MetaLayout::Card)
                    .eyebrow(t("home_continue"))
                    .note(
                        (self.left > 0)
                            .then(|| t_with("home_queue_left", &[("count", self.left.into())])),
                    ),
            )
            .child(
                PlayPauseButton::new(SharedString::from(format!("{key}-play")))
                    .map(|play| match narrow {
                        true => play.size(phone::TOUCH_TARGET, px(18.)),
                        false => play.pill(true),
                    })
                    .playing(self.playing)
                    .stop_propagation(true)
                    .on_click(move |_, window, cx| {
                        if let Some(toggle) = &toggle {
                            toggle(window, cx);
                        }
                    }),
            )
            .child(room.probe())
            .when(focus::visible(focused, cx), |card| {
                card.child(focus::ring(style::radius_xl(), cx))
            });
        focus::tab_stop(card, &focus)
            .with_context_menu(menus::pictured(Some(menus::menu_for(target)), picture))
    }
}
