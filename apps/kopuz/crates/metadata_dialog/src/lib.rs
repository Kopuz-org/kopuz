//! The track metadata dialog, read-only or editable per `capabilities().edit_tags` (docs/PARITY.md §5.5).

use std::path::PathBuf;

use api::{ApiError, ArtworkChange, StatsView, TrackInfo, TrackMetadataPatch, TrackTags};
use components::dialogs::{DialogSize, FormDialog, FormFooter};
use components::format::{duration, t, t_with};
use components::settings::Toggle;
use components::{
    EditableCover, EmptyState, FactList, LabeledInput, Loading, TagFieldGrid, icons, motion,
    scroll, style,
};
use gpui_kit::base::StyledExt as _;
use gpui_kit::base::motion::{Easing, Presence, Transition};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Sizable as _, WindowExt as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, ClickEvent, Context, Entity, FocusHandle,
    InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Render, ScrollHandle,
    SharedString, StatefulInteractiveElement as _, Styled, Subscription, Task, Window, div, px,
};
use store::{
    FavoritesModel, Link, Navigator, Notice, Notices, PlaylistsModel, Route, SourcesModel, actions,
};

// Measured geometry: the `w-24 h-24` cover, its `rounded-lg`, the `max-h-[60vh]` body.
const COVER_SIZE: Pixels = px(96.);
const BODY_HEIGHT: Pixels = px(360.);
const BODY_SHARE: f32 = 1. / 3.;
/// What the body holds besides its scroller: the cover, the two gaps and a touch-height edit row.
const IN_BODY: Pixels = px(176.);
/// What a text box has above its text: its label and padding.
const FIELD_ROOM: Pixels = px(28.);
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
    show(view, window, cx);
}

fn show(view: Entity<MetadataDialog>, window: &mut Window, cx: &mut App) {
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

/// The editor's texts, as loaded and as typed.
#[derive(Debug, Clone, Default, PartialEq)]
struct Fields {
    title: String,
    artist: String,
    album: String,
    album_artist: String,
    track_number: String,
    track_total: String,
    disc_number: String,
    disc_total: String,
    release_date: String,
    composer: String,
    publisher: String,
    isrc: String,
    comment: String,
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
fn patch(key: &str, loaded: &Fields, typed: &Fields, keep_dates: bool) -> TrackMetadataPatch {
    let changed = |was: &str, is: &str| (was != is).then(|| is.to_string());
    let (track_number, clear_track_number) =
        number_change(&loaded.track_number, &typed.track_number);
    let (track_total, clear_track_total) = number_change(&loaded.track_total, &typed.track_total);
    let (disc_number, clear_disc_number) = number_change(&loaded.disc_number, &typed.disc_number);
    let (disc_total, clear_disc_total) = number_change(&loaded.disc_total, &typed.disc_total);
    TrackMetadataPatch {
        key: key.to_string(),
        title: changed(&loaded.title, &typed.title),
        artist: changed(&loaded.artist, &typed.artist),
        album: changed(&loaded.album, &typed.album),
        track_number,
        clear_track_number,
        disc_number,
        clear_disc_number,
        cover: ArtworkChange::Keep,
        album_artist: changed(&loaded.album_artist, &typed.album_artist),
        track_total,
        clear_track_total,
        disc_total,
        clear_disc_total,
        composer: changed(&loaded.composer, &typed.composer),
        publisher: changed(&loaded.publisher, &typed.publisher),
        isrc: changed(&loaded.isrc, &typed.isrc),
        comment: changed(&loaded.comment, &typed.comment),
        release_date: changed(&loaded.release_date, &typed.release_date),
        keep_dates,
    }
}

struct MetadataDialog {
    key: String,
    editable: bool,
    reveal_exists: bool,
    track: Option<TrackInfo>,
    stats: Option<StatsView>,
    /// What the file holds beyond the row, and why it could not be read.
    tags: TrackTags,
    tags_error: Option<SharedString>,
    loaded: Fields,
    read_error: Option<SharedString>,
    editing: bool,
    saving: bool,
    // Why the last write did not land; the editor stays open holding it.
    failure: Option<SharedString>,
    title: Entity<InputState>,
    artist: Entity<InputState>,
    album: Entity<InputState>,
    album_artist: Entity<InputState>,
    track_number: Entity<InputState>,
    track_total: Entity<InputState>,
    disc_number: Entity<InputState>,
    disc_total: Entity<InputState>,
    release_date: Entity<InputState>,
    composer: Entity<InputState>,
    publisher: Entity<InputState>,
    isrc: Entity<InputState>,
    comment: Entity<InputState>,
    keep_dates: bool,
    cover: CoverEdit,
    scroll: ScrollHandle,
    reveal: scroll::Reveal,
    focus: FocusHandle,
    /// What held focus when Escape asked about unsaved edits; closing that question focuses it again.
    asked_from: Option<FocusHandle>,
    _fetch: Option<Task<()>>,
    _save: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl MetadataDialog {
    fn fetch(key: String, editable: bool, window: &mut Window, cx: &mut Context<Self>) -> Task<()> {
        let call = Link::global(cx).call(move |api| async move {
            let rows = api.tracks_by_keys(vec![key.clone()]).await?;
            let stats = api.stats().await.ok();
            let tags = match editable {
                true => api.track_tags(key).await,
                false => Ok(TrackTags::default()),
            };
            Ok((rows, stats, tags))
        });
        cx.spawn_in(window, async move |this, cx| {
            let found = call.await;
            this.update_in(cx, |this, window, cx| match found {
                Ok((rows, stats, tags)) => {
                    this.stats = stats;
                    match rows.into_iter().next() {
                        Some(track) => this.adopt(track, tags, window, cx),
                        None => {
                            this.read_error = Some(t("error_code_not_found"));
                            cx.notify();
                        }
                    }
                }
                Err(error) => {
                    this.read_error = Some(store::human(&error));
                    cx.notify();
                }
            })
            .ok();
        })
    }

    fn new(key: String, editable: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let fetch = Self::fetch(key.clone(), editable, window, cx);
        let [
            title,
            artist,
            album,
            album_artist,
            track_number,
            track_total,
            disc_number,
            disc_total,
            release_date,
            composer,
            publisher,
            isrc,
            comment,
        ] = std::array::from_fn(|_| cx.new(|cx| InputState::new(window, cx)));
        let mut subscriptions = Vec::from(
            [
                &title,
                &artist,
                &album,
                &album_artist,
                &track_number,
                &track_total,
                &disc_number,
                &disc_total,
                &release_date,
                &composer,
                &publisher,
                &isrc,
                &comment,
            ]
            .map(|input| {
                cx.subscribe_in(
                    input,
                    window,
                    |this, input, event: &InputEvent, window, cx| {
                        if matches!(event, InputEvent::Focus) {
                            this.reveal(input, window, cx);
                        }
                        // A number or date that will not parse is flagged as it is typed, not when Save is pressed.
                        cx.notify();
                    },
                )
            }),
        );
        subscriptions.push(cx.observe(&FavoritesModel::global(cx), |_, _, cx| cx.notify()));
        subscriptions.push(cx.observe(&PlaylistsModel::global(cx), |_, _, cx| cx.notify()));
        let scroll = ScrollHandle::new();
        let reveal_path = PathBuf::from(&key);
        let reveal_exists = editable && reveal_path.is_absolute() && reveal_path.exists();
        Self {
            key,
            editable,
            reveal_exists,
            track: None,
            stats: None,
            tags: TrackTags::default(),
            tags_error: None,
            loaded: Fields::default(),
            read_error: None,
            editing: false,
            saving: false,
            failure: None,
            title,
            artist,
            album,
            album_artist,
            track_number,
            track_total,
            disc_number,
            disc_total,
            release_date,
            composer,
            publisher,
            isrc,
            comment,
            keep_dates: false,
            cover: CoverEdit::Keep,
            reveal: scroll::Reveal::new(scroll.clone()),
            scroll,
            focus: cx.focus_handle(),
            asked_from: None,
            _fetch: Some(fetch),
            _save: None,
            _subscriptions: subscriptions,
        }
    }

    /// Take a row and its file's tags as the truth, refilling the editor with them.
    fn adopt(
        &mut self,
        track: TrackInfo,
        tags: Result<TrackTags, ApiError>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.tags_error = tags.as_ref().err().map(store::human);
        self.tags = tags.unwrap_or_default();
        // As the daemon splits a list, since a name can hold a comma.
        let artist = match track.credits.is_empty() {
            true => track.artist.clone(),
            false => track
                .credits
                .iter()
                .map(|credit| credit.name.as_str())
                .collect::<Vec<_>>()
                .join("; "),
        };
        self.keep_dates = false;
        self.loaded = Fields {
            title: track.title.clone(),
            artist,
            album: track.album.clone(),
            album_artist: self.tags.album_artist.clone(),
            track_number: number(track.track_number),
            track_total: number(self.tags.track_total),
            disc_number: number(track.disc_number),
            disc_total: number(self.tags.disc_total),
            release_date: self.tags.release_date.clone(),
            composer: self.tags.composer.clone(),
            publisher: self.tags.publisher.clone(),
            isrc: self.tags.isrc.clone(),
            // The one-line box would drop the breaks and run the words together.
            comment: self.tags.comment.lines().collect::<Vec<_>>().join(" "),
        };
        let fields = [
            (&self.title, self.loaded.title.clone()),
            (&self.artist, self.loaded.artist.clone()),
            (&self.album, self.loaded.album.clone()),
            (&self.album_artist, self.loaded.album_artist.clone()),
            (&self.track_number, self.loaded.track_number.clone()),
            (&self.track_total, self.loaded.track_total.clone()),
            (&self.disc_number, self.loaded.disc_number.clone()),
            (&self.disc_total, self.loaded.disc_total.clone()),
            (&self.release_date, self.loaded.release_date.clone()),
            (&self.composer, self.loaded.composer.clone()),
            (&self.publisher, self.loaded.publisher.clone()),
            (&self.isrc, self.loaded.isrc.clone()),
            (&self.comment, self.loaded.comment.clone()),
        ];
        for (input, value) in fields {
            input.update(cx, |state, cx| state.set_value(value, window, cx));
        }
        // What a one-line box dropped from a value must not count as an edit.
        self.loaded = self.typed(cx);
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
            album_artist: self.value(&self.album_artist, cx),
            track_number: self.value(&self.track_number, cx),
            track_total: self.value(&self.track_total, cx),
            disc_number: self.value(&self.disc_number, cx),
            disc_total: self.value(&self.disc_total, cx),
            release_date: self.value(&self.release_date, cx),
            composer: self.value(&self.composer, cx),
            publisher: self.value(&self.publisher, cx),
            isrc: self.value(&self.isrc, cx),
            comment: self.value(&self.comment, cx),
        }
    }

    /// Scroll the box focus moved to into view, once a frame has drawn it and so says where it is.
    fn reveal(&self, input: &Entity<InputState>, window: &mut Window, cx: &mut Context<Self>) {
        let input = input.clone();
        cx.on_next_frame(window, move |this, _, cx| {
            let text = input.read(cx).input_bounds();
            let top = text.top() - FIELD_ROOM - this.reveal.offset();
            this.reveal.ask(top, text.size.height + FIELD_ROOM * 2.);
            cx.notify();
        });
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

    /// Back to the read view, taking focus from whatever goes with the editor.
    fn stop_editing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editing = false;
        if self.focus.contains_focused(window, cx) {
            self.focus.focus(window, cx);
        }
    }

    fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.stop_editing(window, cx);
        self.failure = None;
        if let Some(track) = self.track.clone() {
            self.adopt(track, Ok(self.tags.clone()), window, cx);
        }
        cx.notify();
    }

    /// Whether a number field holds something that is neither blank nor a number.
    fn unreadable(&self, input: &Entity<InputState>, cx: &App) -> bool {
        numbered(&self.value(input, cx)) == Numbered::Unreadable
    }

    /// Whether the release date was changed to something the daemon will not write.
    fn bad_date(&self, cx: &App) -> bool {
        misdated(
            &self.loaded.release_date,
            &self.value(&self.release_date, cx),
        )
    }

    /// Saving now would leave a tag unlike what its box says.
    fn blocked(&self, cx: &App) -> bool {
        let numbers = [
            &self.track_number,
            &self.track_total,
            &self.disc_number,
            &self.disc_total,
        ];
        self.bad_date(cx) || numbers.iter().any(|input| self.unreadable(input, cx))
    }

    /// Only the fields that differ from what was loaded are sent, and a blank changed number clears that tag.
    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.saving || self.blocked(cx) {
            return;
        }
        if !self.dirty(cx) {
            self.cancel(window, cx);
            return;
        }
        let patch = patch(&self.key, &self.loaded, &self.typed(cx), self.keep_dates);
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
                Link::global(cx).call(move |api| async move {
                    let key = patch.key.clone();
                    let track = api.update_track_metadata(patch).await?;
                    Ok((track, api.track_tags(key).await))
                })
            }) else {
                return;
            };
            let updated = call.await;
            this.update_in(cx, |this, window, cx| {
                this.saving = false;
                match updated {
                    Ok((track, tags)) => {
                        this.stop_editing(window, cx);
                        this.adopt(track, tags, window, cx);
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

    fn editor(&self, cx: &mut Context<Self>) -> AnyElement {
        let number = |label: &str, input: &Entity<InputState>| {
            LabeledInput::new(t(label), input).problem(
                self.unreadable(input, cx)
                    .then(|| t("metadata_number_invalid")),
            )
        };
        let keep_dates = self.keep_dates;
        v_flex()
            .gap_3()
            .child(
                TagFieldGrid::new()
                    .field(LabeledInput::new(t("title"), &self.title))
                    .field(LabeledInput::new(t("artist"), &self.artist))
                    .field(LabeledInput::new(t("album"), &self.album))
                    .field(LabeledInput::new(t("album_artist"), &self.album_artist))
                    .pair(
                        number("track_number", &self.track_number),
                        number("track_total", &self.track_total),
                    )
                    .pair(
                        number("disc_number", &self.disc_number),
                        number("disc_total", &self.disc_total),
                    )
                    .pair(
                        LabeledInput::new(t("release_date"), &self.release_date)
                            .problem(self.bad_date(cx).then(|| t("metadata_date_invalid"))),
                        LabeledInput::new(t("isrc"), &self.isrc),
                    )
                    .pair(
                        LabeledInput::new(t("composer"), &self.composer),
                        LabeledInput::new(t("publisher"), &self.publisher),
                    )
                    .field(LabeledInput::new(t("comment"), &self.comment))
                    .failure(self.failure.clone())
                    .note(t("metadata_edit_warning")),
            )
            .child(
                h_flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .px_1()
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(div().text_sm().child(t("keep_file_dates")))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(style::slate_400(cx))
                                    .child(t("keep_file_dates_description")),
                            ),
                    )
                    .child(
                        Toggle::new("metadata-keep-dates")
                            .enabled(keep_dates)
                            .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                this.keep_dates = *checked;
                                cx.notify();
                            })),
                    ),
            )
            .into_any_element()
    }

    /// The read view, without the "path" row the Dioxus app filled with a `uid`.
    fn details(&self, track: &TrackInfo, cx: &Context<Self>) -> AnyElement {
        let mut facts = FactList::new()
            .row(t("title"), self.value(&self.title, cx))
            .row(t("artist"), self.value(&self.artist, cx))
            .row(t("album"), self.value(&self.album, cx))
            .row(t("album_artist"), self.value(&self.album_artist, cx))
            .row(t("track_number"), self.value(&self.track_number, cx))
            .row(t("track_total"), self.value(&self.track_total, cx))
            .row(t("disc_number"), self.value(&self.disc_number, cx))
            .row(t("disc_total"), self.value(&self.disc_total, cx))
            .row(t("release_date"), self.value(&self.release_date, cx))
            .row(t("composer"), self.value(&self.composer, cx))
            .row(t("publisher"), self.value(&self.publisher, cx))
            .row(t("isrc"), self.value(&self.isrc, cx))
            .row(t("comment"), self.value(&self.comment, cx));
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
        if let Some(plays) = self
            .stats
            .as_ref()
            .and_then(|s| s.listen_counts.get(&track.uid).copied())
            .filter(|count| *count > 0)
        {
            facts = facts.row(t("plays"), plays.to_string());
        }
        if let Some(stars) = self
            .stats
            .as_ref()
            .and_then(|s| s.ratings.get(&track.key).copied())
            .filter(|stars| *stars > 0)
        {
            facts = facts.row(t("rating"), "★".repeat(usize::from(stars)));
        }
        let is_favorite = FavoritesModel::global(cx).read(cx).is_favorite(&track.key);
        if is_favorite {
            facts = facts.row(t("favorites"), t("yes").to_string());
        }
        if track.offline || track.cached {
            facts = facts.row(
                t("offline_availability"),
                if track.offline {
                    t("downloaded").to_string()
                } else {
                    t("cached").to_string()
                },
            );
        }

        let credits = track
            .credits
            .iter()
            .filter(|credit| !credit.name.trim().is_empty())
            .enumerate()
            .map(|(i, credit)| {
                let key = credit.key.clone();
                link(format!("song-credit-{i}"), &credit.name, cx)
                    .disabled(key.is_none())
                    .when_some(key, |button, key| {
                        button.on_click(leave_to(Route::Artist(key)))
                    })
            })
            .collect();
        let playlists = PlaylistsModel::global(cx)
            .read(cx)
            .playlists()
            .iter()
            .filter(|playlist| playlist.track_keys.contains(&track.key))
            .map(|playlist| {
                link(format!("song-playlist-{}", playlist.id), &playlist.name, cx)
                    .icon(icons::icon(icons::LIST))
                    .on_click(leave_to(Route::Playlist(playlist.id.clone().into())))
            })
            .collect();

        let can_radio = SourcesModel::global(cx).read(cx).capabilities().track_radio;
        let radio_key = track.key.clone();
        let radio_section = can_radio.then(|| {
            h_flex().w_full().pt_3().child(
                Button::new("song-detail-radio")
                    .outline()
                    .small()
                    .icon(icons::icon(icons::RADIO))
                    .label(t("start_track_radio"))
                    .on_click(move |_, window, cx| {
                        window.close_dialog(cx);
                        actions::start_track_radio(radio_key.clone(), cx);
                    }),
            )
        });

        v_flex()
            .w_full()
            .child(facts)
            .children(links("song_credits", credits, cx))
            .children(links("in_playlists", playlists, cx))
            .children(radio_section)
            .into_any_element()
    }
}

/// A heading over the pages this track leads to; nothing when it leads to none.
fn links(title: &str, buttons: Vec<Button>, cx: &App) -> Option<impl IntoElement> {
    if buttons.is_empty() {
        return None;
    }
    Some(
        v_flex()
            .w_full()
            .gap_1p5()
            .pt_3()
            .child(
                div()
                    .text_xs()
                    .font_semibold()
                    .text_color(cx.theme().muted_foreground)
                    .child(t(title)),
            )
            .child(h_flex().w_full().flex_wrap().gap_1p5().children(buttons)),
    )
}

fn link(id: String, label: &str, cx: &App) -> Button {
    Button::new(SharedString::from(id))
        .custom(style::soft_button(cx.theme().foreground, cx))
        .small()
        .label(label.to_string())
}

/// Closes the dialog, and the phone's player sheet under it, to show `route`.
fn leave_to(route: Route) -> impl Fn(&ClickEvent, &mut Window, &mut App) {
    move |_, window, cx| {
        window.close_dialog(cx);
        store::Chrome::global(cx).update(cx, |chrome, cx| chrome.set_sheet(false, cx));
        Navigator::global(cx).update(cx, |nav, cx| nav.go(route.clone(), cx));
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
                        let (key, editable) = (this.key.clone(), this.editable);
                        this._fetch = Some(Self::fetch(key, editable, window, cx));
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
        let asked_from = self.asked_from.as_ref();
        if !editing && asked_from.is_some_and(|held| held.is_focused(window)) {
            self.focus.focus(window, cx);
        }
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
        scroll::smooth_revealing("metadata-body", &self.reveal, window, cx);
        v_flex()
            .track_focus(&self.focus)
            .gap_4()
            .on_action(cx.listener(
                |this, _: &gpui_kit::base::actions::Cancel, window, cx| match (
                    this.editing,
                    this.dirty(cx),
                ) {
                    (false, _) => cx.propagate(),
                    (true, false) => this.cancel(window, cx),
                    (true, true) => {
                        this.asked_from = window.focused(cx);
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
            .child(h_flex().child(self.cover(editing, cx)))
            .child(
                div()
                    .id("metadata-body")
                    .max_h(height)
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .opacity(switched)
                    .child(if editing {
                        self.editor(cx)
                    } else {
                        self.details(&track, cx)
                    }),
            )
            .when(self.editable && !editing, |body| {
                let reveal_path = PathBuf::from(&self.key);
                let can_reveal = self.reveal_exists;
                body.child(
                    h_flex()
                        .justify_end()
                        .gap_2()
                        .when(can_reveal, |row| {
                            row.child(components::phone::touch_height(
                                Button::new("metadata-show-in-folder")
                                    .ghost()
                                    .icon(icons::icon(icons::FOLDER))
                                    .label(t("show_file_in_folder"))
                                    .on_click(move |_, _, cx| cx.reveal_path(&reveal_path)),
                                cx,
                            ))
                        })
                        .child(components::phone::touch_height(
                            Button::new("metadata-edit")
                                .outline()
                                .icon(icons::icon(icons::EDIT))
                                .label(t("edit"))
                                // Blank boxes over tags that could not be read would pass for missing ones.
                                .disabled(self.tags_error.is_some())
                                .when_some(self.tags_error.clone(), |edit, why| edit.tooltip(why))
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
                                .disabled(self.saving || self.blocked(cx) || !self.dirty(cx))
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

/// A date as loaded stays savable whatever its shape, since it is not sent.
fn misdated(was: &str, is: &str) -> bool {
    was != is && !is.trim().is_empty() && api::parse_release_date(is).is_none()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn loaded() -> Fields {
        Fields {
            title: "Song".into(),
            artist: "A; B".into(),
            album: "Album".into(),
            track_number: "3".into(),
            disc_number: "1".into(),
            ..Fields::default()
        }
    }

    #[test]
    fn the_body_leaves_room_for_a_touch_row() {
        assert!(IN_BODY >= COVER_SIZE + px(16.) * 2. + components::phone::TOUCH_TARGET);
    }

    #[test]
    fn an_untouched_editor_sends_nothing() {
        let patch = patch("k", &loaded(), &loaded(), false);
        assert_eq!(patch.title, None);
        assert_eq!(patch.album, None);
        assert_eq!(patch.artist, None);
        assert_eq!((patch.track_number, patch.disc_number), (None, None));
        assert!(!patch.clear_track_number && !patch.clear_disc_number);
        assert!(!patch.keep_dates);
    }

    #[test]
    fn blanking_the_track_number_clears_it_and_nothing_else() {
        let typed = Fields {
            track_number: String::new(),
            ..loaded()
        };
        let patch = patch("k", &loaded(), &typed, true);
        assert!(patch.clear_track_number);
        assert_eq!(patch.track_number, None);
        assert_eq!(patch.title, None);
        assert_eq!(patch.album, None);
        assert!(!patch.clear_disc_number);
        assert!(patch.keep_dates);
    }

    #[test]
    fn changing_the_title_sends_only_the_title() {
        let typed = Fields {
            title: "Other".into(),
            ..loaded()
        };
        let patch = patch("k", &loaded(), &typed, false);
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
        let patch = patch("k", &loaded(), &typed, false);
        assert_eq!(patch.track_number, None);
        assert!(!patch.clear_track_number);
    }

    #[test]
    fn extended_tag_fields_only_send_changes() {
        let typed = Fields {
            composer: "Bach".into(),
            release_date: "2024-05-19".into(),
            track_total: "12".into(),
            ..loaded()
        };
        let patch = patch("k", &loaded(), &typed, true);
        assert_eq!(patch.composer.as_deref(), Some("Bach"));
        assert_eq!(patch.release_date.as_deref(), Some("2024-05-19"));
        assert_eq!(patch.track_total, Some(12));
        assert_eq!(patch.publisher, None);
        assert!(patch.keep_dates);
    }

    #[test]
    fn only_a_changed_date_can_be_wrong() {
        assert!(misdated("2020", "17.05.2020"));
        assert!(!misdated("", "2020-05-17"));
        assert!(!misdated("2020", " "));
        assert!(!misdated("Spring 2020", "Spring 2020"));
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

    use gpui_kit::component::Root;
    use gpui_kit::{TestAppContext, VisualTestContext};

    struct Host;

    impl Render for Host {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div()
                .size_full()
                .children(Root::render_dialog_layer(window, cx))
        }
    }

    /// The dialog in a window of its own, showing a track with its editor open.
    fn editing(cx: &mut TestAppContext) -> (Entity<MetadataDialog>, VisualTestContext) {
        // The link talks to its tokio runtime from another thread, which the test scheduler refuses by default.
        cx.executor().allow_parking();
        cx.update(|cx| {
            gpui_kit::init(cx);
            i18n::init("en");
            link::init(
                link::Address::Socket("/nonexistent/kopuz.sock".into()),
                false,
                cx,
            )
            .expect("a link that has not connected yet");
            store::init(cx);
            theme::apply_named("default", None, cx);
        });
        let window = cx.add_window(|window, cx| Root::new(cx.new(|_| Host), window, cx));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        let dialog = cx.update(|window, cx| {
            let dialog = cx.new(|cx| MetadataDialog::new("k".into(), true, window, cx));
            dialog.update(cx, |dialog, cx| {
                dialog.adopt(TrackInfo::default(), Ok(TrackTags::default()), window, cx);
            });
            show(dialog.clone(), window, cx);
            window.activate_window();
            dialog
        });
        edit(&dialog, &mut cx);
        (dialog, cx)
    }

    fn edit(dialog: &Entity<MetadataDialog>, cx: &mut VisualTestContext) {
        dialog.update_in(cx, |dialog, window, cx| {
            dialog.editing = true;
            dialog.title.update(cx, |state, cx| state.focus(window, cx));
            cx.notify();
        });
        cx.run_until_parked();
    }

    #[gpui_kit::test]
    fn leaving_the_editor_keeps_focus_in_the_dialog(cx: &mut TestAppContext) {
        let (dialog, mut cx) = editing(cx);
        let closed = |cx: &mut VisualTestContext| {
            dialog.update_in(cx, |dialog, window, _| {
                !dialog.editing && dialog.focus.is_focused(window)
            })
        };
        cx.simulate_keystrokes("escape");
        assert!(closed(&mut cx), "nothing typed, nothing asked");

        edit(&dialog, &mut cx);
        cx.simulate_input("Other");
        cx.simulate_keystrokes("escape");
        assert!(!closed(&mut cx), "unsaved edits are asked about");
        cx.simulate_keystrokes("enter");
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(1));
        cx.run_until_parked();
        assert!(closed(&mut cx), "the question hands focus back");
    }

    #[gpui_kit::test]
    fn tab_scrolls_to_the_box_it_reaches(cx: &mut TestAppContext) {
        let (dialog, mut cx) = editing(cx);
        let shown = |cx: &mut VisualTestContext,
                     field: fn(&MetadataDialog) -> &Entity<InputState>| {
            for _ in 0..4 {
                cx.update(|window, cx| window.simulate_next_frame(cx));
                cx.executor().advance_clock(scroll::GLIDE);
                cx.run_until_parked();
            }
            dialog.read_with(cx, |dialog, cx| {
                let text = field(dialog).read(cx).input_bounds();
                let view = dialog.scroll.bounds();
                assert!(dialog.scroll.max_offset().y > px(0.), "the editor scrolls");
                text.top() >= view.top() && text.bottom() <= view.bottom()
            })
        };
        assert!(shown(&mut cx, |dialog| &dialog.title));
        for _ in 0..12 {
            cx.simulate_keystrokes("tab");
        }
        assert!(shown(&mut cx, |dialog| &dialog.comment));
        for _ in 0..12 {
            cx.simulate_keystrokes("shift-tab");
        }
        assert!(shown(&mut cx, |dialog| &dialog.title));
    }
}
