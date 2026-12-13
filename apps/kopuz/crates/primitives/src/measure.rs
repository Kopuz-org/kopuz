//! A container's own width, read back a frame late, so a layout can answer to the room it has.

use gpui_kit::{
    AnyElement, App, ElementId, Entity, IntoElement as _, Pixels, Styled as _, Window, canvas, px,
};

/// The width of the element whose probe it hosts; `None` until that element has been laid out once.
pub struct Measure {
    width: Entity<Option<Pixels>>,
}

/// Hold a width keyed by `key`; add [`Measure::probe`] to the `.relative()` element it measures.
pub fn width(key: impl Into<ElementId>, window: &mut Window, cx: &mut App) -> Measure {
    Measure {
        width: window.use_keyed_state(key.into(), cx, |_, _| None),
    }
}

impl Measure {
    /// The last measured width, or `None` before the first layout.
    pub fn get(&self, cx: &App) -> Option<Pixels> {
        *self.width.read(cx)
    }

    /// Whether the element is narrower than `threshold`; false before the first layout.
    pub fn below(&self, threshold: Pixels, cx: &App) -> bool {
        self.below_or(threshold, false, cx)
    }

    /// Whether the element is narrower than `threshold`, or `unmeasured` before its first layout.
    pub fn below_or(&self, threshold: Pixels, unmeasured: bool, cx: &App) -> bool {
        self.get(cx).map_or(unmeasured, |width| width < threshold)
    }

    /// An invisible fill of the parent, which must be `.relative()`.
    pub fn probe(&self) -> AnyElement {
        let held = self.width.clone();
        canvas(
            move |bounds, window, cx| {
                let width = bounds.size.width;
                let moved = held
                    .read(cx)
                    .is_none_or(|held| (held - width).abs() >= px(1.));
                if moved {
                    held.update(cx, |held, cx| {
                        *held = Some(width);
                        cx.notify();
                    });
                    // `refresh` does nothing while drawing, so ask for the next frame instead.
                    window.request_animation_frame();
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0()
        .into_any_element()
    }
}
