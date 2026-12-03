//! The "For you" row: the mix once it is in, pulsing tiles while it is asked for, and why it failed.

use std::rc::Rc;

use components::format::t;
use components::{Arrows, Carousel, EmptyState, SectionHeading, motion, skeleton};
use gpui_kit::component::v_flex;
use gpui_kit::{
    AnyElement, App, IntoElement, ParentElement as _, ScrollHandle, SharedString, Styled, Window,
    div, px,
};
use store::{ForYouModel, ForYouState};

use api::ApiError;

use crate::cards::{GAP, tile_size};
use crate::data::{Shelf, Tile};

/// Enough placeholders to fill a wide window; the daemon's mix is about this long anyway.
const PLACEHOLDERS: usize = 8;

/// Where the mix stands, as the row draws it.
#[derive(Clone, Default)]
pub(crate) struct Status {
    pub(crate) shown: bool,
    pub(crate) idle: bool,
    filled: bool,
    failed: Option<ApiError>,
}

impl Status {
    pub(crate) fn read(cx: &App) -> Self {
        let model = ForYouModel::global(cx).read(cx);
        Self {
            shown: model.is_shown(),
            idle: *model.state() == ForYouState::Idle,
            filled: model.shown_mix().is_some(),
            failed: match model.state() {
                ForYouState::Failed(error) => Some(error.clone()),
                _ => None,
            },
        }
    }
}

pub(crate) fn row(
    shelf: &Shelf,
    shared: &crate::Shared,
    last: &Rc<[Tile]>,
    handle: &ScrollHandle,
    fade: &mut motion::Fade,
    window: &mut Window,
    cx: &App,
) -> AnyElement {
    let title = t(crate::shelf::title(shelf.name));
    let (status, now) = (&shared.for_you, &shared.now);
    let filled = status.filled;
    let shown = fade.sample(filled, motion::MEDIUM, window, cx);
    if filled {
        let content = crate::shelf::carousel(shelf, handle, now, tile_size(cx)).action(refresh());
        // The pulsing row stays under the mix while it fades in, so the row never empties.
        let placeholder = (shown < 1.).then(|| placeholder(title.clone(), false, cx));
        return skeleton::reveal(content, placeholder, shown);
    }
    if shown > 0. && status.failed.is_none() && !last.is_empty() {
        // A refresh lets the mix go, so it fades out over the pulsing row rather than cutting to it.
        let leaving = Shelf {
            name: shelf.name,
            tiles: last.clone(),
            form: shelf.form,
        };
        let content = crate::shelf::carousel(&leaving, handle, now, tile_size(cx));
        let placeholder = placeholder(title, true, cx);
        return skeleton::reveal(content, Some(placeholder), shown);
    }
    match &status.failed {
        Some(error) => v_flex()
            .w_full()
            .gap_4()
            .child(SectionHeading::new(title).trailing(refresh()))
            .child(
                EmptyState::failed(t("for_you_failed"), |_, _, cx| {
                    ForYouModel::global(cx).update(cx, |model, cx| model.refresh(cx));
                })
                .detail(store::human(error))
                .compact(),
            )
            .into_any_element(),
        None => placeholder(title, true, cx),
    }
}

/// The pulsing row; the copy under a fading mix leaves the refresh link to the mix.
fn placeholder(title: SharedString, with_refresh: bool, cx: &App) -> AnyElement {
    let row = Carousel::new(
        "for_you_loading",
        title,
        PLACEHOLDERS,
        tile_size(cx),
        |slot, _, _, cx| pulsing(slot, cx),
    )
    .gap(px(GAP))
    .arrows(Arrows::Always)
    .grow_arrows(true);
    match with_refresh {
        true => row.action(refresh()).into_any_element(),
        false => row.into_any_element(),
    }
}

fn pulsing(slot: usize, cx: &App) -> AnyElement {
    motion::pulse(
        div().child(skeleton::shelf_tile(tile_size(cx), cx)),
        SharedString::from(format!("for-you-pulse-{slot}")),
        cx,
    )
}

fn refresh() -> components::Link {
    components::heading_link("for-you-refresh", t("refresh")).on_click(|_, _, cx| {
        ForYouModel::global(cx).update(cx, |model, cx| model.refresh(cx));
    })
}
