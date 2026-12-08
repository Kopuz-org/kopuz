//! The upload dialog: the files queued for a source, the album they join, and how each one went.

use std::io::{self, Read as _};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use api::{JobKind, Table, UploadTargets};
use components::dialogs::{ConfirmKind, DialogSize, FormDialog, confirm};
use components::format::{t, t_with};
use components::settings::Choice;
use components::{IconButton, LabeledInput, ProgressBar, StatusRow, icons, style};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::InputState;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Sizable as _, WindowExt as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, Context, Entity, ExternalPaths, InteractiveElement as _, IntoElement,
    ParentElement as _, PathPromptOptions, Render, SharedString, StatefulInteractiveElement as _,
    Styled, Subscription, Window, div, px,
};
use link::Link;
use store::{JobsModel, Notices, Query, SourcesModel};

use crate::source_tools::mebibytes;
use crate::ui;

/// The `accept` list the Dioxus upload input offered.
const AUDIO: &[&str] = &["mp3", "m4a", "flac", "wav", "ogg", "opus", "wma", "aiff"];

/// The tallest the queue grows before it scrolls.
const QUEUE: f32 = 240.;
const ROW_BUTTON: f32 = 24.;
const ROW_GLYPH: f32 = 12.;

type Uploaded = Rc<dyn Fn(&mut App)>;

pub fn open(
    source_id: String,
    uploaded: impl Fn(&mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let view = cx.new(|cx| UploadDialog::new(source_id, Rc::new(uploaded), window, cx));
    let (busy, dirty) = (view.clone(), view.clone());
    FormDialog::new(t("upload_music"))
        .size(DialogSize::Wide)
        .busy_with(move |cx| busy.read(cx).running)
        .dirty_with(move |cx| dirty.read(cx).waiting() > 0)
        .open(view, window, cx);
}

#[derive(Clone, PartialEq)]
enum State {
    Waiting,
    Uploading,
    Done,
    Failed(SharedString),
}

/// Where the queued files go.
#[derive(Clone, PartialEq)]
enum Album {
    /// Wherever each file's own tags put it.
    Tags,
    /// One new album holding all of them.
    New,
    Existing(String),
}

struct Entry {
    path: PathBuf,
    name: SharedString,
    size: SharedString,
    state: State,
}

struct UploadDialog {
    source_id: String,
    targets: Entity<Query<UploadTargets>>,
    album: Album,
    title: Entity<InputState>,
    artist: Entity<InputState>,
    files: Vec<Entry>,
    running: bool,
    uploaded: Uploaded,
    _subscriptions: [Subscription; 3],
}

impl UploadDialog {
    fn new(
        source_id: String,
        uploaded: Uploaded,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let id = source_id.clone();
        let targets = cx.new(|cx| {
            Query::new(
                &[Table::Servers],
                move |api| {
                    let id = id.clone();
                    async move { api.upload_targets(id).await }
                },
                cx,
            )
        });
        let title = cx.new(|cx| InputState::new(window, cx));
        let artist =
            cx.new(|cx| InputState::new(window, cx).placeholder(t("upload_album_artist_hint")));
        let subscriptions = [
            cx.observe(&targets, |_, _, cx| cx.notify()),
            cx.observe(&title, |_, _, cx| cx.notify()),
            cx.observe(&artist, |_, _, cx| cx.notify()),
        ];
        Self {
            source_id,
            targets,
            album: Album::Tags,
            title,
            artist,
            files: Vec::new(),
            running: false,
            uploaded,
            _subscriptions: subscriptions,
        }
    }

    fn waiting(&self) -> usize {
        self.files
            .iter()
            .filter(|file| file.state == State::Waiting)
            .count()
    }

    fn typed(&self, input: &Entity<InputState>, cx: &App) -> Option<String> {
        let value = input.read(cx).value().trim().to_string();
        (!value.is_empty()).then_some(value)
    }

    /// Whether the queue can go: a new album also needs its title.
    fn ready(&self, cx: &App) -> bool {
        !self.running
            && self.waiting() > 0
            && (self.album != Album::New || self.typed(&self.title, cx).is_some())
    }

    fn pick(&mut self, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else {
                return;
            };
            this.update(cx, |this, cx| this.add(&paths, cx)).ok();
        })
        .detach();
    }

    fn add(&mut self, paths: &[PathBuf], cx: &mut Context<Self>) {
        for path in paths {
            if !is_audio(path) || self.files.iter().any(|file| &file.path == path) {
                continue;
            }
            let length = std::fs::metadata(path).map(|meta| meta.len()).ok();
            let state = match length {
                Some(length) if length > api::MAX_MUSIC_UPLOAD_BYTES as u64 => {
                    State::Failed(t("music_upload_too_large"))
                }
                _ => State::Waiting,
            };
            self.files.push(Entry {
                name: path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default()
                    .into(),
                size: length.map(mebibytes).unwrap_or_default().into(),
                path: path.clone(),
                state,
            });
        }
        cx.notify();
    }

    fn set(&mut self, path: &Path, state: State, cx: &mut Context<Self>) {
        if let Some(file) = self.files.iter_mut().find(|file| file.path == path) {
            file.state = state;
            cx.notify();
        }
    }

    fn remove(&mut self, path: &Path, cx: &mut Context<Self>) {
        self.files.retain(|file| file.path != path);
        cx.notify();
    }

    fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.ready(cx) {
            return;
        }
        let queue: Vec<(PathBuf, String)> = self
            .files
            .iter()
            .filter(|file| file.state == State::Waiting)
            .map(|file| (file.path.clone(), file.name.to_string()))
            .collect();
        self.running = true;
        cx.notify();
        match self.album.clone() {
            Album::New => self.send_album(queue, window, cx),
            Album::Tags => self.send_each(queue, None, window, cx),
            Album::Existing(id) => self.send_each(queue, Some(id), window, cx),
        }
    }

    /// One file at a time: the daemon takes one upload at a time anyway.
    fn send_each(
        &mut self,
        queue: Vec<(PathBuf, String)>,
        album: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let source = self.source_id.clone();
        let link = Link::global(cx).clone();
        cx.spawn_in(window, async move |this, cx| {
            let mut uploaded: i64 = 0;
            for (path, filename) in queue {
                let at = path.clone();
                if this
                    .update(cx, |this, cx| this.set(&at, State::Uploading, cx))
                    .is_err()
                {
                    return;
                }
                let read = {
                    let path = path.clone();
                    cx.background_executor()
                        .spawn(async move { read_capped(&path, api::MAX_MUSIC_UPLOAD_BYTES) })
                        .await
                };
                let sent = match read {
                    Ok(Some(content)) => {
                        let upload = api::TrackUpload {
                            source_id: source.clone(),
                            filename,
                            content,
                            album: album.clone(),
                        };
                        link.call(move |api| async move { api.upload_track(upload).await })
                            .await
                            .map_err(|error| store::human(&error))
                    }
                    Ok(None) => Err(t("music_upload_too_large")),
                    Err(error) => Err(read_failed(&error)),
                };
                let state = match sent {
                    Ok(()) => {
                        uploaded += 1;
                        State::Done
                    }
                    Err(reason) => State::Failed(reason),
                };
                this.update(cx, |this, cx| this.set(&path, state, cx)).ok();
            }
            this.update_in(cx, |this, window, cx| this.finish(uploaded, window, cx))
                .ok();
        })
        .detach();
    }

    /// Every file in one call: the source makes the album out of what arrives together.
    fn send_album(
        &mut self,
        queue: Vec<(PathBuf, String)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Some(title), artist) = (self.typed(&self.title, cx), self.typed(&self.artist, cx))
        else {
            return;
        };
        for (path, _) in &queue {
            self.set(path, State::Uploading, cx);
        }
        let source_id = self.source_id.clone();
        let link = Link::global(cx).clone();
        cx.spawn_in(window, async move |this, cx| {
            let read = {
                let queue = queue.clone();
                cx.background_executor()
                    .spawn(async move { read_album(&queue, api::MAX_MUSIC_UPLOAD_BYTES) })
                    .await
            };
            let sent = match read {
                Ok(Some(files)) => {
                    let upload = api::AlbumUpload {
                        source_id,
                        title,
                        artist,
                        files,
                    };
                    link.call(move |api| async move { api.upload_album(upload).await })
                        .await
                        .map_err(|error| store::human(&error))
                }
                Ok(None) => Err(t("upload_album_too_large")),
                Err(error) => Err(read_failed(&error)),
            };
            this.update_in(cx, |this, window, cx| {
                let (state, uploaded) = match sent {
                    Ok(()) => (State::Done, queue.len() as i64),
                    Err(reason) => (State::Failed(reason), 0),
                };
                for (path, _) in &queue {
                    this.set(path, state.clone(), cx);
                }
                this.finish(uploaded, window, cx);
            })
            .ok();
        })
        .detach();
    }

    fn finish(&mut self, uploaded: i64, window: &mut Window, cx: &mut Context<Self>) {
        self.running = false;
        cx.notify();
        if uploaded > 0 {
            Notices::info(t_with("music_uploaded", &[("count", uploaded.into())]), cx);
            let active = SourcesModel::global(cx)
                .read(cx)
                .active()
                .is_some_and(|source| source.id == self.source_id);
            if active {
                JobsModel::global(cx).update(cx, |jobs, cx| jobs.start(JobKind::LibrarySync, cx));
            }
            (self.uploaded)(cx);
        }
        // A file that failed keeps the dialog open, so its reason can be read.
        if self.files.iter().all(|file| file.state == State::Done) {
            window.close_dialog(cx);
        }
    }

    fn drop_zone(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let border = cx.theme().border;
        let lit = cx.theme().primary;
        v_flex()
            .id("upload-drop")
            .w_full()
            .items_center()
            .gap_2()
            .py_5()
            .rounded(cx.theme().radius)
            .border_1()
            .border_dashed()
            .border_color(border)
            .drag_over::<ExternalPaths>(move |zone, _, _, _| zone.border_color(lit))
            .on_drop(cx.listener(|this, dropped: &ExternalPaths, _, cx| {
                if !this.running {
                    this.add(dropped.paths(), cx);
                }
            }))
            .child(
                icons::icon(icons::IMPORT)
                    .size_5()
                    .text_color(style::slate_400(cx)),
            )
            .child(ui::hint(t("upload_drop_hint"), cx))
            .child(components::phone::touch_height(
                Button::new("upload-choose")
                    .custom(style::soft_button(cx.theme().foreground, cx))
                    .small()
                    .icon(icons::icon(icons::PLUS))
                    .label(t("upload_choose_files"))
                    .disabled(self.running)
                    .on_click(cx.listener(|this, _, _, cx| this.pick(cx))),
                cx,
            ))
    }

    /// Said in place of the album picker when the source would not list its albums.
    fn albums_failed(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let reason = store::human(self.targets.read(cx).error()?);
        Some(
            h_flex()
                .w_full()
                .gap_3()
                .justify_between()
                .child(
                    div()
                        .min_w_0()
                        .text_xs()
                        .text_color(cx.theme().danger)
                        .child(reason),
                )
                .child(
                    Button::new("upload-albums-retry")
                        .ghost()
                        .small()
                        .label(t("retry"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.targets.update(cx, |targets, cx| targets.refresh(cx));
                        })),
                ),
        )
    }

    fn album_row(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        if self.targets.read(cx).error().is_some() {
            return None;
        }
        let targets = self.targets.read(cx).value()?;
        if targets.albums.is_empty() && !targets.new_albums {
            return None;
        }
        let existing = targets.albums.iter().map(|album| {
            let label = match &album.artist {
                Some(artist) => format!("{} · {artist}", album.title),
                None => album.title.clone(),
            };
            (Album::Existing(album.id.clone()), label.into())
        });
        let options = std::iter::once((Album::Tags, t("upload_album_from_tags")))
            .chain(
                targets
                    .new_albums
                    .then(|| (Album::New, t("upload_album_new"))),
            )
            .chain(existing)
            .collect();
        let this = cx.entity().downgrade();
        Some(
            v_flex()
                .w_full()
                .gap_3()
                .child(
                    h_flex()
                        .w_full()
                        .gap_3()
                        .justify_between()
                        .child(ui::label(t("album")))
                        .child(
                            Choice::new("upload-album", self.album.clone(), options).on_change(
                                move |picked: Album, cx| {
                                    this.update(cx, |this, cx| {
                                        if !this.running {
                                            this.album = picked;
                                            cx.notify();
                                        }
                                    })
                                    .ok();
                                },
                            ),
                        ),
                )
                .when(self.album == Album::New, |column| {
                    column
                        .child(LabeledInput::new(t("title"), &self.title))
                        .child(LabeledInput::new(t("artist"), &self.artist))
                }),
        )
    }

    fn row(&self, file: &Entry, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let key = file.path.to_string_lossy().into_owned();
        let button = |id: &str, icon: &'static str, tip: SharedString| {
            IconButton::new(format!("{id}-{key}"), icon)
                .size(px(ROW_BUTTON))
                .glyph(px(ROW_GLYPH))
                .tooltip(tip)
        };
        let remove = {
            let path = file.path.clone();
            button("upload-remove", icons::CLOSE, t("remove"))
                .on_click(cx.listener(move |this, _, _, cx| this.remove(&path, cx)))
        };
        let row = StatusRow::new(format!("upload-{key}")).title(file.name.clone());
        match &file.state {
            State::Waiting => row
                .glyph(icons::MUSIC, style::slate_400(cx))
                .detail(file.size.clone(), None)
                .when(!self.running, |row| row.trailing(remove)),
            State::Uploading => row
                .glyph(icons::MUSIC, cx.theme().primary)
                .detail(file.size.clone(), None)
                .trailing(Spinner::new().small().color(cx.theme().primary)),
            State::Done => row
                .glyph(icons::CHECK, cx.theme().success)
                .detail(t("upload_done"), None),
            State::Failed(reason) => {
                let path = file.path.clone();
                let retry = button("upload-retry", icons::REFRESH, t("retry")).on_click(
                    cx.listener(move |this, _, _, cx| this.set(&path, State::Waiting, cx)),
                );
                row.glyph(icons::WARNING, cx.theme().danger)
                    .detail(reason.clone(), Some(cx.theme().danger))
                    .when(!self.running, |row| {
                        row.trailing(h_flex().flex_shrink_0().child(retry).child(remove))
                    })
            }
        }
    }
}

impl Render for UploadDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let waiting = self.waiting();
        let settled = self
            .files
            .iter()
            .filter(|file| matches!(file.state, State::Done | State::Failed(_)))
            .count();
        let sending = self.album == Album::New;
        let current = match sending {
            true => self.typed(&self.title, cx).map(SharedString::from),
            false => self
                .files
                .iter()
                .find(|file| file.state == State::Uploading)
                .map(|file| file.name.clone()),
        }
        .filter(|_| self.running);
        let rows: Vec<_> = self.files.iter().map(|file| self.row(file, cx)).collect();
        v_flex()
            .gap_3()
            .child(ui::hint(t("upload_tags_hint"), cx))
            .child(self.drop_zone(cx))
            .children(self.albums_failed(cx))
            .children(self.album_row(cx))
            .when(!rows.is_empty(), |column| {
                column.child(
                    v_flex()
                        .id("upload-queue")
                        .w_full()
                        .max_h(px(QUEUE))
                        .overflow_y_scroll()
                        .rounded(cx.theme().radius)
                        .border_1()
                        .border_color(cx.theme().border)
                        .children(rows),
                )
            })
            .when_some(current, |column, name| {
                let total = (settled + waiting + 1) as f32;
                column
                    .child(ui::hint(
                        t_with("uploading_music", &[("name", name.to_string().into())]),
                        cx,
                    ))
                    .child(ProgressBar::new(
                        "upload-progress",
                        (!sending).then_some(settled as f32 / total),
                    ))
            })
            .child(
                h_flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("upload-close")
                            .ghost()
                            .label(t("close"))
                            .disabled(self.running)
                            .on_click(move |_, window, cx| match waiting {
                                0 => window.close_dialog(cx),
                                _ => confirm(
                                    ConfirmKind::Discard,
                                    t("form_discard_title"),
                                    t("form_discard_body"),
                                    |window, cx| window.close_dialog(cx),
                                    window,
                                    cx,
                                ),
                            }),
                    )
                    .child(
                        Button::new("upload-start")
                            .primary()
                            .label(t_with("upload_start", &[("count", waiting.into())]))
                            .loading(self.running)
                            .disabled(!self.ready(cx))
                            .on_click(cx.listener(|this, _, window, cx| this.start(window, cx))),
                    ),
            )
    }
}

fn is_audio(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            AUDIO
                .iter()
                .any(|audio| extension.eq_ignore_ascii_case(audio))
        })
}

fn read_failed(error: &io::Error) -> SharedString {
    t_with(
        "music_upload_read_failed",
        &[("error", error.to_string().into())],
    )
}

/// Every queued file, or `None` when together they are over `limit`.
fn read_album(
    queue: &[(PathBuf, String)],
    limit: usize,
) -> io::Result<Option<Vec<api::UploadFile>>> {
    let mut room = limit;
    let mut files = Vec::with_capacity(queue.len());
    for (path, filename) in queue {
        let Some(content) = read_capped(path, room)? else {
            return Ok(None);
        };
        room -= content.len();
        files.push(api::UploadFile {
            filename: filename.clone(),
            content,
        });
    }
    Ok(Some(files))
}

/// The file, or `None` when it is over `limit`: sized from metadata first, and never more than `limit + 1` bytes read.
fn read_capped(path: &Path, limit: usize) -> io::Result<Option<Vec<u8>>> {
    let file = std::fs::File::open(path)?;
    if file.metadata()?.len() > limit as u64 {
        return Ok(None);
    }
    let mut content = Vec::new();
    file.take(limit as u64 + 1).read_to_end(&mut content)?;
    Ok((content.len() <= limit).then_some(content))
}

#[cfg(test)]
mod tests {
    use super::{is_audio, read_capped};

    #[test]
    fn read_capped_refuses_a_file_over_the_limit() {
        let path = std::env::temp_dir().join(format!("kopuz-upload-{}", std::process::id()));
        std::fs::write(&path, [7u8; 10]).unwrap();
        assert_eq!(read_capped(&path, 9).unwrap(), None);
        assert_eq!(read_capped(&path, 10).unwrap(), Some(vec![7u8; 10]));
        let _ = std::fs::remove_file(&path);
    }

    #[gpui_kit::test]
    fn the_queue_takes_each_audio_file_once(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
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
        let song = std::env::temp_dir().join(format!("kopuz-queue-{}.flac", std::process::id()));
        std::fs::write(&song, [7u8; 10]).unwrap();
        let (dialog, cx) = cx.add_window_view(|window, cx| {
            super::UploadDialog::new("locker".into(), std::rc::Rc::new(|_| {}), window, cx)
        });
        dialog.update(cx, |dialog, cx| {
            let album = api::UploadAlbum {
                id: "7".into(),
                title: "Hits".into(),
                artist: Some("Ada".into()),
            };
            let targets = api::UploadTargets {
                albums: vec![album],
                new_albums: true,
            };
            dialog.targets = cx.new(|cx| store::Query::held(&[], targets, cx));
            dialog.album = super::Album::New;
            dialog.add(&[song.clone(), song.clone(), "cover.jpg".into()], cx);
        });
        cx.run_until_parked();
        dialog.read_with(cx, |dialog, cx| {
            assert!(!dialog.ready(cx), "a new album waits for its title");
            assert_eq!(dialog.waiting(), 1);
            assert_eq!(dialog.files[0].size, "0.0 MiB");
        });
        dialog.update(cx, |dialog, cx| dialog.remove(&song, cx));
        cx.run_until_parked();
        assert!(dialog.read_with(cx, |dialog, _| dialog.files.is_empty()));
        let _ = std::fs::remove_file(&song);
    }

    #[test]
    fn an_album_is_read_whole_or_not_at_all() {
        let path = std::env::temp_dir().join(format!("kopuz-album-{}", std::process::id()));
        std::fs::write(&path, [7u8; 10]).unwrap();
        let queue = [
            (path.clone(), "one.flac".to_string()),
            (path.clone(), "two.flac".to_string()),
        ];
        assert!(super::read_album(&queue, 19).unwrap().is_none());
        let files = super::read_album(&queue, 20).unwrap().unwrap();
        assert_eq!(files.len(), 2);
        assert_eq!(files[1].filename, "two.flac");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn only_audio_files_are_queued() {
        assert!(is_audio("a/Song.FLAC".as_ref()));
        assert!(!is_audio("a/cover.jpg".as_ref()));
        assert!(!is_audio("a/flac".as_ref()));
    }
}
