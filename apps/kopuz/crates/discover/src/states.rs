//! What a failed discover read says: the daemon's own sentence, or the one case worth wording ourselves.

use api::ApiError;
use components::format::{t, t_with};
use components::{EmptyState, icons};
use gpui_kit::{App, ClickEvent, SharedString, Window};
use store::{Navigator, Route, SourcesModel};

pub use crate::rows::is_signed_out;

/// What a catalog failure says; a source nobody signed into is the one case worth wording ourselves.
pub fn catalog_failure(error: &ApiError, cx: &App) -> SharedString {
    if is_signed_out(error) {
        let source = SourcesModel::global(cx)
            .read(cx)
            .active()
            .map(|source| source.name.clone())
            .unwrap_or_default();
        return t_with("source_signed_out_discover", &[("source", source.into())]);
    }
    t_with(
        "discover_failed",
        &[("error", store::human(error).to_string().into())],
    )
}

/// A failed catalog read, kept with whether signing in is the way out of it.
#[derive(Clone)]
pub struct Failure {
    message: SharedString,
    signed_out: bool,
}

impl Failure {
    pub fn of(error: &ApiError, cx: &App) -> Self {
        Self {
            message: catalog_failure(error, cx),
            signed_out: is_signed_out(error),
        }
    }

    /// The state to draw: Retry for a read that failed, Sign in for one that needs a login.
    pub fn state(
        &self,
        retry: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> EmptyState {
        match self.signed_out {
            true => EmptyState::new(self.message.clone())
                .icon(icons::SIGN_IN)
                .action(t("library_sign_in"), |_, _, cx| {
                    Navigator::navigate(
                        Route::Settings {
                            section: Some("library".into()),
                        },
                        cx,
                    )
                }),
            false => EmptyState::failed(self.message.clone(), retry),
        }
    }
}

/// What a library read's failure says: the daemon's own sentence, not a Rust enum.
pub fn read_failure(error: &ApiError) -> SharedString {
    t_with(
        "discover_read_failed",
        &[("error", store::human(error).to_string().into())],
    )
}
