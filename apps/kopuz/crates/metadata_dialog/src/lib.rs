//! The track metadata dialog, read-only or editable per `capabilities().edit_tags` (docs/PARITY.md §5.5).

use std::path::PathBuf;

use api::{ArtworkChange, TrackInfo, TrackMetadataPatch};
use components::dialogs::{DialogSize, FormDialog, FormFooter};
use components::format::{duration, t, t_with};
use components::{
    EditableCover, EmptyState, FactList, LabeledInput, Loading, TagFieldGrid, icons, motion, style,
};
use gpui_kit::base::motion::{Easing, Presence, Transition};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::{Disableable as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, Pixels, Render, SharedString, StatefulInteractiveElement as _, Styled,
    Subscription, Task, Window, div, px,
};
use store::{Link, Notice, Notices};

// Measured geometry: the `w-24 h-24` cover, its `rounded-lg`, the `max-h-[60vh]` body.
const COVER_SIZE: Pixels = px(96.);
const BODY_HEIGHT: Pixels = px(360.);
const BODY_SHARE: f32 = 1. / 3.;
/// What the body holds besides its scroller: the cover, the two gaps and a touch-height edit row.
const IN_BODY: Pixels = px(176.);
const LOADING_HEIGHT: Pixels = px(160.);

mod batch;

/// Register the dialog so a track row's "View metadata" can open it.
pub fn register(cx: &mut App) {
    store::TRACK_METADATA.register(
        |(key, editable), window, cx| open(key, editable, window, cx),
        cx,
    );
    store::BATCH_METADATA.register(batch::open, cx);
}

fn open(key: String, editable: bool, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| MetadataDialog::new(key, editable, window, cx));
    let (title, closable, submit, dirty) = (view.clone(), view.clone(), view.clone(), view.clone());
    FormDialog::new(t("metadata"))
        .title_with(move |cx| match title.read(cx).editing {
            true => t("edit_metadata"),
            false => t("metadata"),
        })
        .size(DialogSize::Wide)
        // An edit in progress is typed text; only Cancel or Save may end it.
        .closable_with(move |cx| !closable.read(cx).editing)
        .dirty_with(move |cx| dirty.read(cx).dirty(cx))
        .footer(FormFooter::None)
        .on_submit(move |window, cx| match submit.read(cx).editing {
            true => submit.update(cx, |this, cx| this.save(window, cx)),
            false => window.close_dialog(cx),
        })
        .open(view, window, cx);
}

/// What the editor will do to the embedded cover; a picked file is read when the patch is sent.
#[derive(Clone)]
enum CoverEdit {
    Keep,
    Remove,
    Set(PathBuf),
}

/// The editor's five texts, as loaded and as typed.
#[derive(Debug, Clone, Default, PartialEq)]
struct Fields {
    title: String,
    artist: String,
    album: String,
    track_number: String,
    disc_number: String,
}

/// What a number field asks of the tag when it differs from what was loaded: its new value and whether to clear it.
fn number_change(was: &str, is: &str) -> (Option<u32>, bool) {
    if was == is {
        return (None, false);
    }
    let change = numbered(is);
    (change.value(), change == Numbered::Cleared)
}

/// The tags a save should write: only what differs from what was loaded.
fn patch(key: &str, loaded: &Fields, typed: &Fields) -> TrackMetadataPatch {
    let changed = |was: &str, is: &str| (was != is).then(|| is.to_string());
    let artist = changed(&loaded.artist, &typed.artist);
    let replace_artist = artist.is_some();
    let (track_number, clear_track_number) =
        number_change(&loaded.track_number, &typed.track_number);
    let (disc_number, clear_disc_number) = number_change(&loaded.disc_number, &typed.disc_number);
    TrackMetadataPatch {
        key: key.to_string(),
        title: changed(&loaded.title, &typed.title),
        artist,
        replace_artist,
        album: changed(&loaded.album, &typed.album),
        track_number,
        clear_track_number,
        disc_number,
        clear_disc_number,
        cover: ArtworkChange::Keep,
    }
}

struct MetadataDialog {
    key: String,
    editable: bool,
    track: Option<TrackInfo>,
    loaded: Fields,
    read_error: Option<SharedString>,
    editing: bool,
    saving: bool,
    // Why the last write did not land; the editor stays open holding it.
    failure: Option<SharedString>,
    title: Entity<InputState>,
    artist: Entity<InputState>,
    album: Entity<InputState>,
    track_number: Entity<InputState>,
    disc_number: Entity<InputState>,
    cover: CoverEdit,
    _fetch: Option<Task<()>>,
    _save: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl MetadataDialog {
    fn fetch(key: String, window: &mut Window, cx: &mut Context<Self>) -> Task<()> {
        let call =
            Link::global(cx).call(move |api| async move { api.tracks_by_keys(vec![key]).await });
        cx.spawn_in(window, async move |this, cx| {
            let found = call.await;
            this.update_in(cx, |this, window, cx| match found {
                Ok(rows) => match rows.into_iter().next() {
                    Some(track) => this.adopt(track, window, cx),
                    None => {
                        this.read_error = Some(t("error_code_not_found"));
                        cx.notify();
                    }
                },
                Err(error) => {
                    this.read_error = Some(store::human(&error));
                    cx.notify();
                }
            })
            .ok();
        })
    }

    fn new(key: String, editable: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let fetch = Self::fetch(key.clone(), window, cx);
        let track_number = cx.new(|cx| InputState::new(window, cx));
        let disc_number = cx.new(|cx| InputState::new(window, cx));
        // A number that will not parse is flagged as it is typed, not when Save is pressed.
        let subscriptions = vec![
            cx.subscribe(&track_number, |_, _, _: &InputEvent, cx| cx.notify()),
            cx.subscribe(&disc_number, |_, _, _: &InputEvent, cx| cx.notify()),
        ];
        Self {
            key,
            editable,
            track: None,
            loaded: Fields::default(),
            read_error: None,
            editing: false,
            saving: false,
            failure: None,
            title: cx.new(|cx| InputState::new(window, cx)),
            artist: cx.new(|cx| InputState::new(window, cx)),
            album: cx.new(|cx| InputState::new(window, cx)),
            track_number,
            disc_number,
            cover: CoverEdit::Keep,
            _fetch: Some(fetch),
            _save: None,
            _subscriptions: subscriptions,
        }
    }

    /// Take a row as the truth, refilling the editor with it.
    fn adopt(&mut self, track: TrackInfo, window: &mut Window, cx: &mut Context<Self>) {
        let artist = match track.credits.is_empty() {
            true => track.artist.clone(),
            false => track
                .credits
                .iter()
                .map(|credit| credit.name.as_str())
                .collect::<Vec<_>>()
                .join(", "),
        };
        self.loaded = Fields {
            title: track.title.clone(),
            artist,
            album: track.album.clone(),
            track_number: number(track.track_number),
            disc_number: number(track.disc_number),
        };
        let fields = [
            (&self.title, self.loaded.title.clone()),
            (&self.artist, self.loaded.artist.clone()),
            (&self.album, self.loaded.album.clone()),
            (&self.track_number, self.loaded.track_number.clone()),
            (&self.disc_number, self.loaded.disc_number.clone()),
        ];
        for (input, value) in fields {
            input.update(cx, |state, cx| state.set_value(value, window, cx));
        }
        self.track = Some(track);
        self.cover = CoverEdit::Keep;
        cx.notify();
    }

    fn value(&self, input: &Entity<InputState>, cx: &App) -> String {
        input.read(cx).value().to_string()
    }

    fn typed(&self, cx: &App) -> Fields {
        Fields {
            title: self.value(&self.title, cx),
            artist: self.value(&self.artist, cx),
            album: self.value(&self.album, cx),
            track_number: self.value(&self.track_number, cx),
            disc_number: self.value(&self.disc_number, cx),
        }
    }

    /// Whether the editor holds anything not yet saved.
    fn dirty(&self, cx: &App) -> bool {
        self.editing && (self.typed(cx) != self.loaded || !matches!(self.cover, CoverEdit::Keep))
    }

    /// A picture is shown unless the editor removed the one the track had.
    fn has_cover(&self) -> bool {
        match self.cover {
            CoverEdit::Keep => self
                .track
                .as_ref()
                .is_some_and(|track| track.artwork.is_some()),
            CoverEdit::Remove => false,
            CoverEdit::Set(_) => true,
        }
    }

    fn pick_cover(&mut self, cx: &mut Context<Self>) {
        let this = cx.entity().downgrade();
        store::pick_image(cx, move |path, cx| {
            this.update(cx, |this, cx| {
                this.cover = CoverEdit::Set(path);
                cx.notify();
            })
            .ok();
        });
    }

    fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editing = false;
        self.failure = None;
        if let Some(track) = self.track.clone() {
            self.adopt(track, window, cx);
        }
        cx.notify();
    }

    /// Which number fields hold something that is neither blank nor a number.
    fn unreadable(&self, cx: &Context<Self>) -> (bool, bool) {
        (
            numbered(&self.value(&self.track_number, cx)) == Numbered::Unreadable,
            numbered(&self.value(&self.disc_number, cx)) == Numbered::Unreadable,
        )
    }

    /// Only the fields that differ from what was loaded are sent, and a blank changed number clears that tag.
    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (bad_track, bad_disc) = self.unreadable(cx);
        // Saving now would leave both tags exactly as they are, which is not what the box says.
        if self.saving || bad_track || bad_disc {
            return;
        }
        if !self.dirty(cx) {
            self.cancel(window, cx);
            return;
        }
        let patch = patch(&self.key, &self.loaded, &self.typed(cx));
        let cover = self.cover.clone();
        self.saving = true;
        self.failure = None;
        cx.notify();
        self._save = Some(cx.spawn_in(window, async move |this, cx| {
            let cover = match cover {
                CoverEdit::Keep => ArtworkChange::Keep,
                CoverEdit::Remove => ArtworkChange::Remove,
                CoverEdit::Set(path) => {
                    let read = cx
                        .background_executor()
                        .spawn(async move { std::fs::read(path) })
                        .await;
                    match read {
                        Ok(bytes) => ArtworkChange::Set(bytes),
                        // Reading the picked file, not a daemon call: its own message is the one to show.
                        Err(error) => {
                            let notice = Notice::new(
                                api::NoticeLevel::Error,
                                t_with("cover_read_failed", &[("error", error.to_string().into())]),
                            );
                            this.update(cx, |this, cx| this.held_open(notice, cx)).ok();
                            return;
                        }
                    }
                }
            };
            let patch = TrackMetadataPatch { cover, ..patch };
            let Ok(call) = this.update(cx, |_, cx| {
                Link::global(cx)
                    .call(move |api| async move { api.update_track_metadata(patch).await })
            }) else {
                return;
            };
            let updated = call.await;
            this.update_in(cx, |this, window, cx| {
                this.saving = false;
                match updated {
                    Ok(track) => {
                        this.editing = false;
                        this.adopt(track, window, cx);
                    }
                    // Closing the editor here threw away every edit the daemon had just refused.
                    Err(error) => this.failed(&error, cx),
                }
            })
            .ok();
        }));
    }

    /// The daemon refused the save: keep what was typed, and say why the editor is still open.
    fn failed(&mut self, error: &api::ApiError, cx: &mut Context<Self>) {
        self.held_open(Notice::failure(error, store::human(error)), cx);
    }

    fn held_open(&mut self, notice: Notice, cx: &mut Context<Self>) {
        self.saving = false;
        self.failure = Some(notice.message.clone());
        Notices::push(notice, cx);
        cx.notify();
    }

    fn cover(&self, editing: bool, cx: &Context<Self>) -> EditableCover {
        let (artwork, pending) = match &self.cover {
            CoverEdit::Keep => (
                self.track.as_ref().and_then(|track| track.artwork.clone()),
                None,
            ),
            CoverEdit::Remove => (None, None),
            CoverEdit::Set(path) => (None, Some(path.clone())),
        };
        let cover = EditableCover::new("metadata-cover", artwork.as_ref())
            .size(COVER_SIZE)
            .rounded(style::cover_radius())
            .pending(pending);
        if !editing {
            return cover;
        }
        let (page, removed) = (cx.entity().downgrade(), cx.entity().downgrade());
        cover
            .tooltip(match self.has_cover() {
                true => t("change_photo"),
                false => t("add_photo"),
            })
            .on_pick(move |_, cx| {
                page.update(cx, |this, cx| this.pick_cover(cx)).ok();
            })
            .on_remove(t("remove_photo"), move |_, cx| {
                removed
                    .update(cx, |this, cx| {
                        this.cover = CoverEdit::Remove;
                        cx.notify();
                    })
                    .ok();
            })
    }

    fn editor(&self, cx: &Context<Self>) -> AnyElement {
        let (bad_track, bad_disc) = self.unreadable(cx);
        let invalid = |bad: bool| bad.then(|| t("metadata_number_invalid"));
        TagFieldGrid::new()
            .field(LabeledInput::new(t("title"), &self.title))
            .field(LabeledInput::new(t("artist"), &self.artist))
            .field(LabeledInput::new(t("album"), &self.album))
            .pair(
                LabeledInput::new(t("track_number"), &self.track_number)
                    .problem(invalid(bad_track)),
                LabeledInput::new(t("disc_number"), &self.disc_number).problem(invalid(bad_disc)),
            )
            .failure(self.failure.clone())
            .note(t("metadata_edit_warning"))
            .into_any_element()
    }

    /// The read view, without the "path" row the Dioxus app filled with a `uid`.
    fn details(&self, track: &TrackInfo, cx: &Context<Self>) -> AnyElement {
        let mut facts = FactList::new()
            .row(t("title"), self.value(&self.title, cx))
            .row(t("artist"), self.value(&self.artist, cx))
            .row(t("album"), self.value(&self.album, cx))
            .row(t("track_number"), self.value(&self.track_number, cx))
            .row(t("disc_number"), self.value(&self.disc_number, cx));
        if let Some(secs) = track.duration_secs().filter(|secs| *secs > 0) {
            facts = facts.row(t("duration"), duration(secs * 1000).to_string());
        }
        if track.khz > 0 {
            facts = facts.row(
                t("sample_rate"),
                t_with(
                    "sample_rate_khz",
                    &[(
                        "khz",
                        format!("{:.1}", f64::from(track.khz) / 1000.0).into(),
                    )],
                ),
            );
        }
        if track.bit_depth > 0 {
            facts = facts.row(
                t("bit_depth"),
                t_with("bit_depth_bits", &[("bits", track.bit_depth.into())]),
            );
        }
        if track.bitrate > 0 {
            facts = facts.row(
                t("bitrate"),
                t_with("bitrate_kbps", &[("kbps", track.bitrate.into())]),
            );
        }
        let ids = [
            (t("musicbrainz_release"), &track.musicbrainz_release_id),
            (t("musicbrainz_recording"), &track.musicbrainz_recording_id),
            (t("musicbrainz_track"), &track.musicbrainz_track_id),
        ];
        for (label, id) in ids {
            facts = facts.row(label, id.clone().unwrap_or_default());
        }
        facts.into_any_element()
    }
}

fn number(value: Option<u32>) -> String {
    value.map(|value| value.to_string()).unwrap_or_default()
}

impl Render for MetadataDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(track) = self.track.clone() else {
            if let Some(error) = self.read_error.clone() {
                return EmptyState::failed(
                    t("metadata_read_failed"),
                    cx.listener(|this, _, window, cx| {
                        this.read_error = None;
                        this._fetch = Some(Self::fetch(this.key.clone(), window, cx));
                        cx.notify();
                    }),
                )
                .detail(error)
                .compact()
                .into_any_element();
            }
            return div()
                .h(LOADING_HEIGHT)
                .child(Loading::new())
                .into_any_element();
        };
        let editing = self.editing;
        let (bad_track, bad_disc) = self.unreadable(cx);
        let blocked = bad_track || bad_disc;
        // Keying the fade on the mode makes each switch a fresh entrance rather than a cut.
        let mode = if editing { "edit" } else { "read" };
        let switched = Presence::new(("metadata-mode", mode), true)
            .transition(Transition::new(motion::MEDIUM).easing(Easing::EaseOut))
            .sample(window, cx)
            .progress;
        let height = components::dialogs::body_room(window, cx).map_or_else(
            || BODY_HEIGHT.max(window.viewport_size().height * BODY_SHARE),
            |room| (room - IN_BODY).clamp(px(120.), BODY_HEIGHT),
        );
        v_flex()
            .gap_4()
            .on_action(cx.listener(
                |this, _: &gpui_kit::base::actions::Cancel, window, cx| match (
                    this.editing,
                    this.dirty(cx),
                ) {
                    (false, _) => cx.propagate(),
                    (true, false) => this.cancel(window, cx),
                    (true, true) => {
                        let view = cx.entity().downgrade();
                        components::dialogs::confirm(
                            components::dialogs::ConfirmKind::Discard,
                            t("form_discard_title"),
                            t("form_discard_body"),
                            move |window, cx| {
                                view.update(cx, |this, cx| this.cancel(window, cx)).ok();
                            },
                            window,
                            cx,
                        );
                    }
                },
            ))
            .child(div().child(self.cover(editing, cx)))
            .child(
                div()
                    .id("metadata-body")
                    .max_h(height)
                    .overflow_y_scroll()
                    .opacity(switched)
                    .child(if editing {
                        self.editor(cx)
                    } else {
                        self.details(&track, cx)
                    }),
            )
            .when(self.editable && !editing, |body| {
                body.child(
                    h_flex()
                        .justify_end()
                        .child(components::phone::touch_height(
                            Button::new("metadata-edit")
                                .outline()
                                .icon(icons::icon(icons::EDIT))
                                .label(t("edit"))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.editing = true;
                                    this.title.update(cx, |state, cx| state.focus(window, cx));
                                    cx.notify();
                                })),
                            cx,
                        )),
                )
            })
            .when(editing, |body| {
                body.child(
                    h_flex()
                        .justify_end()
                        .gap_2()
                        .child(components::phone::touch_height(
                            Button::new("metadata-cancel")
                                .ghost()
                                .label(t("cancel"))
                                .disabled(self.saving)
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.cancel(window, cx)),
                                ),
                            cx,
                        ))
                        .child(components::phone::touch_height(
                            Button::new("metadata-save")
                                .primary()
                                .label(if self.saving { t("saving") } else { t("save") })
                                .loading(self.saving)
                                .disabled(self.saving || blocked || !self.dirty(cx))
                                .on_click(cx.listener(|this, _, window, cx| this.save(window, cx))),
                            cx,
                        )),
                )
            })
            .into_any_element()
    }
}

/// What a number field is asking for: blank clears the tag, a number sets it, anything else is a typo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Numbered {
    Cleared,
    Set(u32),
    Unreadable,
}

impl Numbered {
    fn value(self) -> Option<u32> {
        match self {
            Numbered::Set(number) => Some(number),
            _ => None,
        }
    }
}

fn numbered(text: &str) -> Numbered {
    let text = text.trim();
    if text.is_empty() {
        return Numbered::Cleared;
    }
    match text.parse::<u32>() {
        Ok(number) => Numbered::Set(number),
        Err(_) => Numbered::Unreadable,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn loaded() -> Fields {
        Fields {
            title: "Song".into(),
            artist: "A, B".into(),
            album: "Album".into(),
            track_number: "3".into(),
            disc_number: "1".into(),
        }
    }

    #[test]
    fn the_body_leaves_room_for_a_touch_row() {
        assert!(IN_BODY >= COVER_SIZE + px(16.) * 2. + components::phone::TOUCH_TARGET);
    }

    #[test]
    fn an_untouched_editor_sends_nothing() {
        let patch = patch("k", &loaded(), &loaded());
        assert_eq!(patch.title, None);
        assert_eq!(patch.album, None);
        assert_eq!(patch.artist, None);
        assert!(!patch.replace_artist);
        assert_eq!((patch.track_number, patch.disc_number), (None, None));
        assert!(!patch.clear_track_number && !patch.clear_disc_number);
    }

    #[test]
    fn editing_the_artist_sets_replace_artist() {
        let typed = Fields {
            artist: "A".into(),
            ..loaded()
        };
        let patch = patch("k", &loaded(), &typed);
        assert_eq!(patch.artist.as_deref(), Some("A"));
        assert!(patch.replace_artist);
    }

    #[test]
    fn blanking_the_track_number_clears_it_and_nothing_else() {
        let typed = Fields {
            track_number: String::new(),
            ..loaded()
        };
        let patch = patch("k", &loaded(), &typed);
        assert!(patch.clear_track_number);
        assert_eq!(patch.track_number, None);
        assert_eq!(patch.title, None);
        assert_eq!(patch.album, None);
        assert!(!patch.clear_disc_number);
    }

    #[test]
    fn changing_the_title_sends_only_the_title() {
        let typed = Fields {
            title: "Other".into(),
            ..loaded()
        };
        let patch = patch("k", &loaded(), &typed);
        assert_eq!(patch.title.as_deref(), Some("Other"));
        assert_eq!(patch.album, None);
        assert_eq!((patch.track_number, patch.disc_number), (None, None));
    }

    #[test]
    fn an_unreadable_number_sends_nothing_for_it() {
        let typed = Fields {
            track_number: "3/12".into(),
            ..loaded()
        };
        let patch = patch("k", &loaded(), &typed);
        assert_eq!(patch.track_number, None);
        assert!(!patch.clear_track_number);
    }

    #[test]
    fn a_number_that_will_not_parse_never_clears_the_tag() {
        assert_eq!(numbered(""), Numbered::Cleared);
        assert_eq!(numbered("   "), Numbered::Cleared);
        assert_eq!(numbered("7"), Numbered::Set(7));
        assert_eq!(numbered(" 7 "), Numbered::Set(7));
        for typo in ["A1", "03/12", "1-2", "one"] {
            assert_eq!(numbered(typo), Numbered::Unreadable, "{typo}");
            assert_eq!(numbered(typo).value(), None, "{typo}");
        }
    }
}
