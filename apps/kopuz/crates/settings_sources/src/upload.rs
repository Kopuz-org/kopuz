//! The upload dialog: the files queued for a source, the album they join, and how each one went.

use std::io::{self, Read as _};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use api::{JobKind, Table, UploadAlbum};
use components::dialogs::{DialogSize, FormDialog};
use components::format::{t, t_with};
use components::settings::Choice;
use components::{IconButton, ProgressBar, StatusRow, icons, style};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Sizable as _, WindowExt as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, Context, Entity, ExternalPaths, InteractiveElement as _, IntoElement,
    ParentElement as _, PathPromptOptions, Render, SharedString, StatefulInteractiveElement as _,
    Styled, Subscription, Window, px,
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
    let view = cx.new(|cx| UploadDialog::new(source_id, Rc::new(uploaded), cx));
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

struct Entry {
    path: PathBuf,
    name: SharedString,
    size: SharedString,
    state: State,
}

struct UploadDialog {
    source_id: String,
    albums: Entity<Query<Vec<UploadAlbum>>>,
    /// The album every file joins; `None` leaves each one to its own tags.
    album: Option<String>,
    files: Vec<Entry>,
    running: bool,
    uploaded: Uploaded,
    _subscription: Subscription,
}

impl UploadDialog {
    fn new(source_id: String, uploaded: Uploaded, cx: &mut Context<Self>) -> Self {
        let id = source_id.clone();
        let albums = cx.new(|cx| {
            Query::new(
                &[Table::Servers],
                move |api| {
                    let id = id.clone();
                    async move { api.upload_albums(id).await }
                },
                cx,
            )
        });
        let subscription = cx.observe(&albums, |_, _, cx| cx.notify());
        Self {
            source_id,
            albums,
            album: None,
            files: Vec::new(),
            running: false,
            uploaded,
            _subscription: subscription,
        }
    }

    fn waiting(&self) -> usize {
        self.files
            .iter()
            .filter(|file| file.state == State::Waiting)
            .count()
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

    /// One file at a time: the daemon takes one upload at a time anyway.
    fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let queue: Vec<(PathBuf, String)> = self
            .files
            .iter()
            .filter(|file| file.state == State::Waiting)
            .map(|file| (file.path.clone(), file.name.to_string()))
            .collect();
        if self.running || queue.is_empty() {
            return;
        }
        self.running = true;
        cx.notify();
        let source = self.source_id.clone();
        let album = self.album.clone();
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
                    Err(error) => Err(t_with(
                        "music_upload_read_failed",
                        &[("error", error.to_string().into())],
                    )),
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
            this.update_in(cx, |this, window, cx| {
                this.running = false;
                cx.notify();
                if uploaded > 0 {
                    Notices::info(t_with("music_uploaded", &[("count", uploaded.into())]), cx);
                    let active = SourcesModel::global(cx)
                        .read(cx)
                        .active()
                        .is_some_and(|source| source.id == this.source_id);
                    if active {
                        JobsModel::global(cx)
                            .update(cx, |jobs, cx| jobs.start(JobKind::LibrarySync, cx));
                    }
                    (this.uploaded)(cx);
                }
                // A file that failed keeps the dialog open, so its reason can be read.
                if this.files.iter().all(|file| file.state == State::Done) {
                    window.close_dialog(cx);
                }
            })
            .ok();
        })
        .detach();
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

    fn album_row(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let albums = self.albums.read(cx).value().filter(|all| !all.is_empty())?;
        let options = std::iter::once((String::new(), t("upload_album_from_tags")))
            .chain(albums.iter().map(|album| {
                let label = match &album.artist {
                    Some(artist) => format!("{} · {artist}", album.title),
                    None => album.title.clone(),
                };
                (album.id.clone(), label.into())
            }))
            .collect();
        let this = cx.entity().downgrade();
        Some(
            h_flex()
                .w_full()
                .gap_3()
                .justify_between()
                .child(ui::label(t("album")))
                .child(
                    Choice::new(
                        "upload-album",
                        self.album.clone().unwrap_or_default(),
                        options,
                    )
                    .on_change(move |picked: String, cx| {
                        this.update(cx, |this, cx| {
                            if !this.running {
                                this.album = (!picked.is_empty()).then_some(picked);
                                cx.notify();
                            }
                        })
                        .ok();
                    }),
                ),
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
        let current = self
            .files
            .iter()
            .find(|file| file.state == State::Uploading)
            .map(|file| file.name.clone());
        let rows: Vec<_> = self.files.iter().map(|file| self.row(file, cx)).collect();
        v_flex()
            .gap_3()
            .child(ui::hint(t("upload_tags_hint"), cx))
            .child(self.drop_zone(cx))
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
                        Some(settled as f32 / total),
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
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(
                        Button::new("upload-start")
                            .primary()
                            .label(t_with("upload_start", &[("count", waiting.into())]))
                            .loading(self.running)
                            .disabled(self.running || waiting == 0)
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
        let (dialog, cx) = cx.add_window_view(|_, cx| {
            super::UploadDialog::new("locker".into(), std::rc::Rc::new(|_| {}), cx)
        });
        dialog.update(cx, |dialog, cx| {
            let album = api::UploadAlbum {
                id: "7".into(),
                title: "Hits".into(),
                artist: Some("Ada".into()),
            };
            dialog.albums = cx.new(|cx| store::Query::held(&[], vec![album], cx));
            dialog.add(&[song.clone(), song.clone(), "cover.jpg".into()], cx);
        });
        cx.run_until_parked();
        dialog.read_with(cx, |dialog, _| {
            assert_eq!(dialog.waiting(), 1);
            assert_eq!(dialog.files[0].size, "0.0 MiB");
        });
        dialog.update(cx, |dialog, cx| dialog.remove(&song, cx));
        cx.run_until_parked();
        assert!(dialog.read_with(cx, |dialog, _| dialog.files.is_empty()));
        let _ = std::fs::remove_file(&song);
    }

    #[test]
    fn only_audio_files_are_queued() {
        assert!(is_audio("a/Song.FLAC".as_ref()));
        assert!(!is_audio("a/cover.jpg".as_ref()));
        assert!(!is_audio("a/flac".as_ref()));
    }
}
