//! The one menu builder, reached from below: `commands` registers it, every row and card calls it.

use std::cell::Cell;
use std::rc::Rc;

use api::ArtworkRef;
use gpui_kit::component::menu::{ContextMenuExt, PopupMenu, PopupMenuItem};
use gpui_kit::component::{ActiveTheme as _, Icon, h_flex};
use gpui_kit::{
    AnyElement, App, Bounds, ClickEvent, Context, Global, InputEvent as _, IntoElement,
    MouseMoveEvent, ParentElement as _, Pixels, SharedString, Styled as _, Window, point, px,
};
use store::{Pictured, Target};

use crate::format::t;
use crate::icons;
use gpui_kit::prelude::FluentBuilder as _;

type Builder = Rc<dyn Fn(Target, PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu>;

#[derive(Default)]
struct Menus {
    build: Option<Builder>,
}

impl Global for Menus {}

/// Install the registry's builder; `commands::init` is the only caller.
pub fn register(
    builder: impl Fn(Target, PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static,
    cx: &mut App,
) {
    cx.set_global(Menus {
        build: Some(Rc::new(builder)),
    });
}

/// Fill `menu` with what applies to `target`; an unregistered builder leaves it untouched.
pub fn build(
    target: Target,
    menu: PopupMenu,
    window: &mut Window,
    cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    let builder = cx
        .try_global::<Menus>()
        .and_then(|menus| menus.build.clone());
    match builder {
        // The mini player's window is shorter than a track's menu.
        Some(builder) => builder(target, menu, window, cx)
            .scrollable(true)
            .max_h(window.viewport_size().height - WINDOW_EDGE * 2.),
        None => {
            tracing::warn!("no menu builder is registered");
            menu
        }
    }
}

/// The closure `dropdown_menu` and `context_menu` both take.
pub fn builder(
    target: Target,
) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + Clone + 'static {
    move |menu, window, cx| build(target.clone(), menu, window, cx)
}

/// One builder shared by a dots button and a right-click, so the two menus cannot drift apart.
pub type Menu = Rc<dyn Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu>;

/// The menu for `target`, ready to hand to a [`crate::MenuButton`] or [`WithContextMenu`].
pub fn menu_for(target: Target) -> Menu {
    Rc::new(builder(target))
}

/// Right-click opens `menu`, when there is one.
pub trait WithContextMenu: ContextMenuExt + IntoElement + Sized + 'static {
    fn with_context_menu(self, menu: Option<Menu>) -> AnyElement {
        match menu.map(undisturbed) {
            Some(menu) => self
                .context_menu(move |popup, window, cx| menu(popup, window, cx))
                .into_any_element(),
            None => self.into_any_element(),
        }
    }
}

/// `menu`, dropping the tooltip about to show over it: GPUI only lets go of one still waiting when the pointer leaves.
pub(crate) fn undisturbed(menu: Menu) -> Menu {
    Rc::new(move |popup, window, cx| {
        window.defer(cx, |window, cx| {
            if window.last_input_was_keyboard() {
                return;
            }
            let left = MouseMoveEvent {
                position: point(px(-1.), px(-1.)),
                pressed_button: None,
                modifiers: window.modifiers(),
            };
            window.dispatch_event(left.to_platform_input(), cx);
        });
        menu(popup, window, cx)
    })
}

impl<T: ContextMenuExt + IntoElement + Sized + 'static> WithContextMenu for T {}

/// Where a thumbnail was drawn this frame, so its menu can tell a right-click on it from one beside it.
#[derive(Clone, Default)]
pub struct Spot(Rc<SpotState>);

#[derive(Default)]
struct SpotState {
    drawn: Cell<Option<Bounds<Pixels>>>,
    broken: Cell<bool>,
}

impl Spot {
    pub(crate) fn drawn(&self, bounds: Bounds<Pixels>) {
        self.0.drawn.set(Some(bounds));
    }

    /// The picture would not load, so the thumbnail is a placeholder after all.
    pub(crate) fn broken(&self) {
        self.0.broken.set(true);
    }

    fn under(&self, window: &Window) -> bool {
        !self.0.broken.get()
            && self
                .0
                .drawn
                .get()
                .is_some_and(|bounds| bounds.contains(&window.mouse_position()))
    }
}

/// A thumbnail's picture as its menu offers it: where it is drawn, what to fetch, and what it is of.
#[derive(Clone)]
pub struct Picture {
    spot: Spot,
    artwork: ArtworkRef,
    of: Pictured,
}

impl Picture {
    /// Nothing for a placeholder: only real artwork can be copied or saved.
    pub fn new(artwork: Option<&ArtworkRef>, of: Pictured) -> Option<Self> {
        artwork.map(|artwork| Self {
            spot: Spot::default(),
            artwork: artwork.clone(),
            of,
        })
    }

    /// What the thumbnail records itself into; hand it to its [`crate::Cover`].
    pub fn spot(&self) -> Spot {
        self.spot.clone()
    }
}

/// `menu`, ending in Copy image and Save image when the right-click landed on `picture`'s thumbnail.
pub fn pictured(menu: Option<Menu>, picture: Option<Picture>) -> Option<Menu> {
    let menu = menu?;
    let Some(picture) = picture else {
        return Some(menu);
    };
    Some(Rc::new(move |popup, window, cx| {
        let popup = menu(popup, window, cx);
        match picture.spot.under(window) {
            true => picture_items(popup, &picture, cx),
            false => popup,
        }
    }))
}

/// `menu`, giving way to `inner` when the right-click landed on `spot`: of two nested context menus both would open.
pub fn yielding(menu: Option<Menu>, spot: Spot, inner: Option<Menu>) -> Option<Menu> {
    let Some(inner) = inner else {
        return menu;
    };
    let menu = menu?;
    Some(Rc::new(move |popup, window, cx| match spot.under(window) {
        true => inner(popup, window, cx),
        false => menu(popup, window, cx),
    }))
}

fn picture_items(popup: PopupMenu, picture: &Picture, cx: &App) -> PopupMenu {
    let (artwork, of) = (picture.artwork.clone(), picture.of.clone());
    let (copy, save) = (artwork.target.clone(), artwork.target.clone());
    let view_of = of.clone();
    popup
        .separator()
        .item(
            menu_item(t("view_full_cover"), Some(icons::EXPAND))
                .on_click(move |_, window, cx| {
                    store::COVER_LIGHTBOX.open((artwork.clone(), view_of.clone()), window, cx)
                })
                .build(cx),
        )
        .item(
            menu_item(t("copy_image"), Some(icons::COPY))
                .on_click(move |_, _, cx| store::copy_picture(copy.clone(), cx))
                .build(cx),
        )
        .item(
            menu_item(t("save_image"), Some(icons::DOWNLOAD))
                .on_click(move |_, _, cx| store::save_picture(save.clone(), of.clone(), cx))
                .build(cx),
        )
}

/// The room a menu leaves between itself and the window's top and bottom.
const WINDOW_EDGE: Pixels = px(12.);

/// How wide a touch screen's menus open, so a finger-sized entry is not a sliver.
pub const TOUCH_MENU_WIDTH: Pixels = px(240.);

/// The glyph a touch screen's menu entry leads with.
const TOUCH_GLYPH: Pixels = px(20.);

/// A menu entry. The popup draws its own 26 px tall in small type, too small to hit with a finger,
/// so a touch screen gets a row of its own as tall as a touch target.
pub fn entry(
    label: impl Into<SharedString>,
    icon: Option<Icon>,
    danger: bool,
    cx: &App,
) -> PopupMenuItem {
    let label = label.into();
    if crate::phone::is_touch(cx) {
        return PopupMenuItem::element(move |_, cx| {
            h_flex()
                .items_center()
                .h(crate::phone::TOUCH_TARGET)
                .gap_3()
                .text_size(crate::phone::ROW_TITLE)
                .when(danger, |row| row.text_color(cx.theme().danger))
                .children(icon.clone().map(|icon| icon.size(TOUCH_GLYPH)))
                .child(label.clone())
                .into_any_element()
        });
    }
    let entry = match danger {
        true => PopupMenuItem::element(move |_, cx| {
            h_flex()
                .text_color(cx.theme().danger)
                .child(label.clone())
                .into_any_element()
        }),
        false => PopupMenuItem::new(label),
    };
    let ink = danger.then(|| cx.theme().danger);
    match icon {
        Some(icon) => entry.icon(match ink {
            Some(ink) => icon.text_color(ink),
            None => icon,
        }),
        None => entry,
    }
}

type OnPick = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// One menu entry: a label, an optional glyph, and a danger colour for what takes something away.
pub struct MenuItem {
    label: SharedString,
    icon: Option<&'static str>,
    danger: bool,
    pick: Option<OnPick>,
}

pub fn menu_item(label: impl Into<SharedString>, icon: Option<&'static str>) -> MenuItem {
    MenuItem {
        label: label.into(),
        icon,
        danger: false,
        pick: None,
    }
}

impl MenuItem {
    pub fn danger(mut self, danger: bool) -> Self {
        self.danger = danger;
        self
    }

    pub fn on_click(mut self, pick: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.pick = Some(Rc::new(pick));
        self
    }
}

impl MenuItem {
    pub fn build(self, cx: &App) -> PopupMenuItem {
        let MenuItem {
            label,
            icon,
            danger,
            pick,
        } = self;
        let entry = entry(label, icon.map(crate::icons::icon), danger, cx);
        match pick {
            // The menu hands focus back only after this returns, and a dialog gives it back to whoever holds it when it opens.
            Some(pick) => entry.on_click(move |event, window, cx| {
                let (pick, event) = (pick.clone(), event.clone());
                window.defer(cx, move |window, cx| pick(&event, window, cx));
            }),
            None => entry,
        }
    }
}

/// The same builder for a target that is costly to make, such as a long selection: made when the menu opens.
pub fn lazy_builder(
    target: impl Fn() -> Target + 'static,
) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static {
    move |menu, window, cx| build(target(), menu, window, cx)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use gpui_kit::component::tooltip::Tooltip;
    use gpui_kit::{
        InteractiveElement as _, Modifiers, MouseButton, Render, StatefulInteractiveElement as _,
        TestAppContext, div,
    };

    use super::*;

    struct Fixture(Rc<Cell<usize>>);

    impl Render for Fixture {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let shown = self.0.clone();
            div()
                .id("cover")
                .size(px(200.))
                .tooltip(move |window, cx| {
                    shown.set(shown.get() + 1);
                    Tooltip::new("Change photo").build(window, cx)
                })
                .with_context_menu(Some(Rc::new(|popup, _, _| popup.label("Play"))))
        }
    }

    #[gpui_kit::test]
    fn a_menu_opened_before_the_tooltip_keeps_it_away(cx: &mut TestAppContext) {
        crate::a11y_tests::boot(cx);
        let shown = Rc::new(Cell::new(0));
        let (_, cx) = cx.add_window_view(|_, _| Fixture(shown.clone()));
        let at = point(px(50.), px(50.));
        for (menu, tooltips) in [(false, 1), (true, 1)] {
            cx.simulate_mouse_move(point(px(500.), px(500.)), None, Modifiers::none());
            cx.simulate_mouse_move(at, None, Modifiers::none());
            if menu {
                cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::none());
                cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::none());
            }
            cx.executor().advance_clock(Duration::from_secs(1));
            cx.run_until_parked();
            assert_eq!(shown.get(), tooltips, "menu: {menu}");
        }
    }
}
