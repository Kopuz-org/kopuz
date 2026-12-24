use super::*;
use gpui_kit::size;
use gpui_kit::{Render, ScrollDelta, ScrollWheelEvent, StatefulInteractiveElement as _};

struct Harness {
    modal: ModalFocus,
    background: FocusHandle,
    background_events: usize,
    player_events: usize,
}

impl Render for Harness {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .relative()
            .child(
                div()
                    .id("background")
                    .size_full()
                    .track_focus(&self.background)
                    .on_any_mouse_down(cx.listener(|this, _, _, _| this.background_events += 1))
                    .on_scroll_wheel(cx.listener(|this, _, _, _| this.background_events += 1))
                    .on_key_down(cx.listener(|this, _, _, _| this.background_events += 1)),
            )
            .when(self.modal.open, |root| {
                root.child(
                    div().absolute().inset_0().child(
                        surface()
                            .on_key_down(cx.listener(|this, _, _, _| this.player_events += 1))
                            .child(
                                div()
                                    .id("player-control")
                                    .absolute()
                                    .top(px(100.))
                                    .left(px(100.))
                                    .size(px(40.))
                                    .on_click(cx.listener(|this, _, _, _| this.player_events += 1)),
                            )
                            .focus_trap("test-player-focus", &self.modal.handle),
                    ),
                )
            })
    }
}

#[test]
fn a_tall_stage_keeps_the_preset_hero() {
    let stage = Some(size(px(720.), px(1440.)));
    assert_eq!(hero_side(Some(px(560.)), stage, 0.6), px(560.));
}

#[test]
fn a_narrow_stage_shrinks_the_hero_to_its_width_share() {
    let stage = Some(size(px(600.), px(1440.)));
    assert!(hero_side(Some(px(560.)), stage, 0.6) <= px(468.));
}

#[test]
fn a_short_stage_shrinks_the_hero_to_its_height_share() {
    let stage = Some(size(px(1200.), px(500.)));
    assert_eq!(hero_side(Some(px(560.)), stage, 0.5), px(210.));
}

#[test]
fn an_unmeasured_stage_keeps_the_preset() {
    assert_eq!(hero_side(Some(px(420.)), None, 0.5), px(420.));
    assert_eq!(hero_side(None, None, 0.68), px(420.));
}

#[test]
fn a_stage_smaller_than_its_padding_leaves_no_negative_hero() {
    let stage = Some(size(px(60.), px(60.)));
    assert_eq!(hero_side(Some(px(420.)), stage, 0.5), px(0.));
    assert_eq!(hero_side(None, stage, 0.68), px(0.));
}

#[test]
fn auto_hero_scales_up_on_large_stage_and_leaves_room_on_small_stage() {
    let large = hero_side(None, Some(size(px(1200.), px(1360.))), 0.68);
    let compact = hero_side(None, Some(size(px(800.), px(600.))), 0.68);
    assert!(
        large > px(700.),
        "auto should fill large stages, got {large:?}"
    );
    assert!(
        compact <= px(300.),
        "auto should reserve room for controls on short stages, got {compact:?}"
    );
    assert!(compact > px(200.));
}

#[gpui_kit::test]
fn the_cover_has_a_place_to_land_in_wide_and_tall_windows(cx: &mut gpui_kit::TestAppContext) {
    crate::playhead_tests::boot(cx);
    let (player, cx) = cx.add_window_view(NowPlaying::detached_sheet);
    for window in [size(px(1400.), px(900.)), size(px(1000.), px(1600.))] {
        cx.simulate_resize(window);
        for _ in 0..3 {
            cx.run_until_parked();
            cx.update(|window, cx| window.simulate_next_frame(cx));
        }
        let hero = player.read_with(cx, |player, _| player.hero.expect("the slot was laid out"));
        assert_eq!(hero.size.width, hero.size.height);
        assert!(hero.size.width > px(300.), "{window:?} {hero:?}");
    }
}

#[test]
fn a_tall_narrow_extent_stacks() {
    assert!(is_stacked(size(px(720.), px(1440.))));
    assert!(!is_stacked(size(px(1440.), px(900.))));
}

#[gpui_kit::test]
fn fullscreen_blocks_background_input_and_restores_focus(cx: &mut gpui_kit::TestAppContext) {
    cx.update(gpui_kit::base::init);
    let (view, cx) = cx.add_window_view(|_, cx| Harness {
        modal: ModalFocus::new(cx),
        background: cx.focus_handle(),
        background_events: 0,
        player_events: 0,
    });
    cx.update(|window, cx| {
        view.read(cx).background.clone().focus(window, cx);
        window.draw(cx).clear(cx);
    });
    let scroll = ScrollWheelEvent {
        position: point(px(20.), px(20.)),
        delta: ScrollDelta::Pixels(point(px(0.), px(-50.))),
        ..Default::default()
    };
    cx.simulate_click(point(px(20.), px(20.)), Default::default());
    cx.simulate_event(scroll.clone());
    cx.simulate_keystrokes("a");
    assert_eq!(view.read_with(cx, |view, _| view.background_events), 3);

    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.modal.set_open(true, window, cx);
            cx.notify();
        });
        window.draw(cx).clear(cx);
        assert!(gpui_kit::base::active_focus_trap(window, cx).is_some());
    });
    cx.simulate_click(point(px(20.), px(20.)), Default::default());
    cx.simulate_mouse_down(
        point(px(20.), px(20.)),
        gpui_kit::MouseButton::Right,
        Default::default(),
    );
    cx.simulate_mouse_up(
        point(px(20.), px(20.)),
        gpui_kit::MouseButton::Right,
        Default::default(),
    );
    cx.simulate_event(scroll);
    cx.simulate_keystrokes("a");
    cx.simulate_click(point(px(120.), px(120.)), Default::default());
    assert_eq!(view.read_with(cx, |view, _| view.background_events), 3);
    assert_eq!(view.read_with(cx, |view, _| view.player_events), 2);

    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.modal.set_open(false, window, cx);
            cx.notify();
        });
        window.draw(cx).clear(cx);
        assert!(view.read(cx).background.is_focused(window));
    });
    cx.simulate_click(point(px(20.), px(20.)), Default::default());
    assert_eq!(view.read_with(cx, |view, _| view.background_events), 4);
}
