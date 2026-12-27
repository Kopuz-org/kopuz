//! Internet radio: the stations the daemon holds pinned, and the public directory it searches.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use api::{Phase, QueueContext, RadioOrigin, RadioStationInfo, Table};
use components::Loading;
use components::focus::{self, Axis, Roving, Step};
use components::format::{t, t_with};
use components::{
    EmptyState, Heading, PageHeader, SearchField, SectionHeading, StationPlayback, StationRow,
    StationVariant, icons, style,
};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Div, Entity, InteractiveElement as _, IntoElement,
    KeyDownEvent, ListAlignment, ListOffset, ListState, ParentElement as _, Render, SharedString,
    Stateful, Styled, Subscription, Window, div, list, px, rems,
};
use link::Link;
use store::{Notices, PlayerModel, Query, actions};

// Typing settles before the directory is searched; the Dioxus page used the same delay.
const DEBOUNCE: Duration = Duration::from_millis(300);
const RESULTS: u32 = 60;
/// A directory row under a search that is still running dims to this.
const STALE_OPACITY: f32 = 0.55;

// `max-w-sm w-full`: the directory search box.
fn search_width() -> gpui_kit::Rems {
    rems(24.)
}

/// Registry text may be a translation key, so the filter matches what is on screen.
fn matches(station: &RadioStationInfo, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    t(&station.name).to_lowercase().contains(query)
        || t(&station.description).to_lowercase().contains(query)
        || station
            .streams
            .iter()
            .any(|stream| t(&stream.name).to_lowercase().contains(query))
        || station
            .tags
            .iter()
            .any(|tag| tag.to_lowercase().contains(query))
}

fn play(station_id: String, stream_id: String, cx: &mut gpui_kit::App) {
    actions::play_context(
        QueueContext::Radio {
            station_id,
            stream_id,
        },
        Some(0),
        cx,
    );
}

pub struct Radio {
    filter: Entity<InputState>,
    query: String,
    stations: Entity<Query<Vec<RadioStationInfo>>>,
    directory: Entity<Query<Vec<RadioStationInfo>>>,
    pinned: HashSet<String>,
    /// Pin flips the user made that the daemon has not answered yet: id -> wanted.
    pending: HashMap<String, bool>,
    /// The station the player is on and whether it is reached yet.
    playing: Option<(String, StationPlayback)>,
    list: ListState,
    keys: Vec<SharedString>,
    lines: Vec<Line>,
    /// The line index of every station row, in the order the arrows walk them.
    playable: Vec<usize>,
    roving: Roving,
    debounce: store::Debounce,
    _subscriptions: Vec<Subscription>,
}

impl Radio {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let filter =
            cx.new(|cx| InputState::new(window, cx).placeholder(t("radio_search_stations")));
        let stations = cx.new(|cx| {
            Query::new(
                // A source switch changes the "From your server" group.
                &[Table::Stations, Table::Servers],
                |api| async move { api.radio_stations().await },
                cx,
            )
        });
        let directory = cx.new(|cx| {
            Query::new(
                &[],
                |api| async move { api.search_radio(String::new(), RESULTS).await },
                cx,
            )
        });
        let subscriptions = vec![
            cx.subscribe(&filter, |this, state, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    let value = state.read(cx).value().to_string();
                    this.debounce(value, cx);
                }
            }),
            cx.observe(&stations, |this, _, cx| this.adopt_pins(cx)),
            cx.observe(&directory, |this, _, cx| this.relist(cx)),
            cx.observe(&PlayerModel::global(cx), |this, _, cx| {
                this.adopt_playback(cx)
            }),
        ];
        let mut radio = Self {
            filter,
            query: String::new(),
            stations,
            directory,
            pinned: HashSet::new(),
            pending: HashMap::new(),
            playing: None,
            list: ListState::new(0, ListAlignment::Top, px(400.)),
            keys: Vec::new(),
            lines: Vec::new(),
            playable: Vec::new(),
            roving: Roving::new(Axis::Column, cx),
            debounce: store::Debounce::default(),
            _subscriptions: subscriptions,
        };
        radio.playing = radio.playback(cx);
        radio
    }

    /// A newer keystroke replaces the pending task, which cancels it.
    fn debounce(&mut self, value: String, cx: &mut Context<Self>) {
        self.debounce
            .run(DEBOUNCE, cx, move |this, cx| this.apply(value, cx));
    }

    fn apply(&mut self, value: String, cx: &mut Context<Self>) {
        if self.query == value {
            return;
        }
        self.query = value;
        let search = self.query.trim().to_string();
        self.directory.update(cx, |query, cx| {
            query.set_fetch(
                move |api| {
                    let search = search.clone();
                    async move { api.search_radio(search, RESULTS).await }
                },
                cx,
            )
        });
        self.relist(cx);
    }

    /// The server's pins with the flips still in flight laid over them.
    fn adopt_pins(&mut self, cx: &mut Context<Self>) {
        if let Some(stations) = self.stations.read(cx).value() {
            self.pinned = stations
                .iter()
                .filter(|station| station.pinned)
                .map(|station| station.id.clone())
                .collect();
        }
        for (id, wanted) in &self.pending {
            match wanted {
                true => self.pinned.insert(id.clone()),
                false => self.pinned.remove(id),
            };
        }
        self.relist(cx);
    }

    /// What the player is doing with a radio station, if it is on one.
    fn playback(&self, cx: &App) -> Option<(String, StationPlayback)> {
        let player = PlayerModel::global(cx).read(cx);
        let Some(QueueContext::Radio { station_id, .. }) = player.queue_context() else {
            return None;
        };
        let state = match (player.is_loading(), player.state().phase) {
            (true, _) => StationPlayback::Connecting,
            (false, Phase::Playing) => StationPlayback::Live,
            _ => return None,
        };
        Some((station_id.clone(), state))
    }

    fn adopt_playback(&mut self, cx: &mut Context<Self>) {
        let next = self.playback(cx);
        if next != self.playing {
            self.playing = next;
            self.relist(cx);
        }
    }

    fn playback_of(&self, station: &RadioStationInfo) -> Option<StationPlayback> {
        self.playing
            .as_ref()
            .filter(|(id, _)| *id == station.id)
            .map(|(_, state)| *state)
    }

    /// Move the local set first: the answer is a round trip away and a check mark that waits reads as a dead button.
    fn toggle_pin(&mut self, id: String, cx: &mut Context<Self>) {
        let wanted = !self.pinned.contains(&id);
        match wanted {
            true => self.pinned.insert(id.clone()),
            false => self.pinned.remove(&id),
        };
        let in_flight = self.pending.insert(id.clone(), wanted).is_some();
        self.relist(cx);
        // A call is already out for this station; its answer sends whatever is wanted by then.
        if !in_flight {
            self.send_pin(id, wanted, cx);
        }
    }

    fn send_pin(&mut self, id: String, pin: bool, cx: &mut Context<Self>) {
        let call = Link::global(cx).call({
            let id = id.clone();
            move |api| async move { api.pin_radio_station(id, pin).await }
        });
        cx.spawn(async move |this, cx| {
            let result = call.await;
            this.update(cx, |this, cx| match result {
                // The daemon announces the new list on the Stations table, which refetches it.
                Ok(()) => match this.pending.get(&id).copied() {
                    Some(wanted) if wanted != pin => this.send_pin(id, wanted, cx),
                    _ => {
                        this.pending.remove(&id);
                    }
                },
                Err(error) => {
                    tracing::warn!(%error, "pinning a station failed");
                    this.pending.remove(&id);
                    Notices::failed(&error, cx);
                    this.adopt_pins(cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// What a station row does with a stream it is asked to play.
    fn player(station: &RadioStationInfo) -> impl Fn(&str, &mut Window, &mut App) + use<> {
        let id = station.id.clone();
        move |stream, _, cx| play(id.clone(), stream.to_string(), cx)
    }

    /// `text-sm font-bold uppercase tracking-wider text-slate-400`, less the two GPUI cannot draw.
    fn heading(heading: SectionHeading) -> impl IntoElement {
        div()
            .w_full()
            .pt_4()
            .pb_3()
            .child(heading.heading(Heading::Group))
    }

    /// What the list shows, in order: the pinned stations, the source's own, then the directory or its state.
    fn lines(&self, cx: &App) -> (Vec<SharedString>, Vec<Line>) {
        let query = self.query.trim().to_lowercase();
        let mut keys = Vec::new();
        let mut lines = Vec::new();
        let pinned: Vec<RadioStationInfo> = self
            .stations
            .read(cx)
            .value()
            .map(|stations| {
                stations
                    .iter()
                    .filter(|station| self.pinned.contains(&station.id) && matches(station, &query))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        let held = self
            .stations
            .read(cx)
            .value()
            .map(|stations| {
                stations
                    .iter()
                    .filter(|station| self.pinned.contains(&station.id))
                    .count()
            })
            .unwrap_or_default();
        let stations = self.stations.read(cx);
        let pinned_failure = stations.error().map(store::human);
        // The pins are read with the stations, so a failed read cannot say whether there are any.
        if let Some(reason) = pinned_failure.filter(|_| stations.value().is_none()) {
            keys.push(SharedString::new_static("selected"));
            lines.push(Line::SelectedHeading(None));
            keys.push(SharedString::new_static("pinned-failed"));
            lines.push(Line::PinnedFailed(reason));
        }
        if !pinned.is_empty() {
            keys.push(SharedString::new_static("selected"));
            lines.push(Line::SelectedHeading(None));
            let last = pinned.len() - 1;
            for (at, station) in pinned.into_iter().enumerate() {
                keys.push(SharedString::from(format!("pinned-{}", station.id)));
                lines.push(Line::Pinned(station, at == last));
            }
        } else if !query.is_empty() && held > 0 {
            keys.push(SharedString::new_static("selected"));
            lines.push(Line::SelectedHeading(Some(held)));
        }
        let served: Vec<RadioStationInfo> = self
            .stations
            .read(cx)
            .value()
            .map(|stations| {
                stations
                    .iter()
                    .filter(|station| station.origin == RadioOrigin::Source)
                    .filter(|station| matches(station, &query))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        if !served.is_empty() {
            keys.push(SharedString::new_static("from-server"));
            lines.push(Line::ServerHeading);
            let last = served.len() - 1;
            for (at, station) in served.into_iter().enumerate() {
                keys.push(SharedString::from(format!("server-{}", station.id)));
                lines.push(Line::Server(station, at == last));
            }
        }
        let directory = self.directory.read(cx);
        let stale = directory.is_stale();
        let shown = directory.value().map_or(0, Vec::len);
        keys.push(SharedString::new_static("directory"));
        lines.push(Line::DirectoryHeading { stale, shown });
        let status = if !directory.is_settled() {
            Some(Status::Loading)
        } else if let Some(error) = directory.error() {
            Some(Status::Failed(store::human(error)))
        } else if directory.value().is_none_or(|stations| stations.is_empty()) {
            Some(Status::Empty)
        } else {
            None
        };
        match status {
            Some(status) => {
                keys.push(SharedString::new_static("status"));
                lines.push(Line::Status(status));
            }
            None => {
                for station in directory.value().cloned().unwrap_or_default() {
                    keys.push(SharedString::from(format!("station-{}", station.id)));
                    lines.push(Line::Station(station, stale));
                }
            }
        }
        (keys, lines)
    }

    /// Rebuild the lines from what changed, not per frame: render only reads them.
    fn relist(&mut self, cx: &mut Context<Self>) {
        let (keys, lines) = self.lines(cx);
        self.playable = lines
            .iter()
            .enumerate()
            .filter(|(_, line)| line.station().is_some())
            .map(|(at, _)| at)
            .collect();
        self.roving.set_len(self.playable.len());
        if self.roving.cursor() >= self.playable.len() {
            self.roving
                .set_cursor(self.playable.len().saturating_sub(1));
        }
        self.adopt_lines(keys, lines);
        cx.notify();
    }

    /// Point the list at new lines, keeping whichever line was at the top where it was.
    fn adopt_lines(&mut self, keys: Vec<SharedString>, lines: Vec<Line>) {
        self.lines = lines;
        if keys == self.keys {
            return;
        }
        let top = self.list.logical_scroll_top();
        // At the very top nothing is anchored, so a new pin or Selected group shows where it lands.
        if top.item_ix == 0 && top.offset_in_item == px(0.) {
            self.list.reset(keys.len());
            self.keys = keys;
            return;
        }
        let anchor = self.keys.get(top.item_ix).cloned();
        self.list.reset(keys.len());
        if let Some(item_ix) = anchor.and_then(|anchor| keys.iter().position(|key| *key == anchor))
        {
            self.list.scroll_to(ListOffset {
                item_ix,
                offset_in_item: top.offset_in_item,
            });
        }
        self.keys = keys;
    }

    fn key(&mut self, event: &KeyDownEvent, window: &Window, cx: &mut Context<Self>) {
        if !self.roving.is_focused(window) {
            cx.propagate();
            return;
        }
        let modifiers = event.keystroke.modifiers;
        if modifiers.alt || modifiers.control || modifiers.platform {
            cx.propagate();
            return;
        }
        match self.roving.walk(event) {
            Step::Moved(at) => {
                if let Some(line) = self.playable.get(at) {
                    self.list.scroll_to_reveal_item(*line);
                }
                cx.notify();
            }
            Step::Activate(at) => {
                let station = self
                    .playable
                    .get(at)
                    .and_then(|line| self.lines.get(*line))
                    .and_then(Line::station);
                if let Some(station) = station
                    && let Some(stream) = station.streams.first()
                {
                    play(station.id.clone(), stream.id.clone(), cx);
                }
            }
            Step::Ignored => cx.propagate(),
        }
    }

    fn line(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(line) = self.lines.get(index).cloned() else {
            return div().into_any_element();
        };
        let cursor = self.roving.cursor();
        let ringed = self.playable.get(cursor) == Some(&index)
            && focus::visible(self.roving.is_active(cursor, window), cx);
        match line {
            Line::SelectedHeading(hidden) => Self::heading(
                SectionHeading::new(t("radio_selected")).when_some(hidden, |heading, count| {
                    heading.count(t_with("radio_selected_hidden", &[("count", count.into())]))
                }),
            )
            .into_any_element(),
            Line::ServerHeading => {
                Self::heading(SectionHeading::new(t("radio_from_server"))).into_any_element()
            }
            Line::Pinned(station, last) => {
                let list = self.list.clone();
                let this = cx.entity().downgrade();
                let id = station.id.clone();
                let row = StationRow::new(&station)
                    .playing(self.playback_of(&station))
                    .on_play(Self::player(&station))
                    .on_unpin(move |_, cx| {
                        this.update(cx, |this, cx| this.toggle_pin(id.clone(), cx))
                            .ok();
                    })
                    .on_resize(move |_, _| list.remeasure());
                slot(row, last, ringed, cx).into_any_element()
            }
            Line::Server(station, last) => {
                let list = self.list.clone();
                let row = StationRow::new(&station)
                    .playing(self.playback_of(&station))
                    .on_play(Self::player(&station))
                    .on_resize(move |_, _| list.remeasure());
                slot(row, last, ringed, cx)
                    .id(SharedString::from(format!("server-{}", station.id)))
                    .into_any_element()
            }
            Line::DirectoryHeading { stale, shown } => {
                let searching = !self.query.trim().is_empty();
                let title = match searching {
                    true => t("radio_search_results"),
                    false => t("radio_top_stations"),
                };
                Self::heading(
                    SectionHeading::new(title)
                        .when(shown == RESULTS as usize, |heading| {
                            heading.count(t_with("radio_showing_top", &[("count", shown.into())]))
                        })
                        .when(stale, |heading| heading.trailing(Loading::new().compact()))
                        .trailing(
                            div()
                                .text_xs()
                                .text_color(style::ink(style::TEXT_MUTED, cx))
                                .child(t("radio_powered_by")),
                        ),
                )
                .into_any_element()
            }
            Line::Status(Status::Loading) => Loading::new()
                .label(t("radio_loading_stations"))
                .into_any_element(),
            Line::Status(Status::Failed(error)) => EmptyState::failed(
                t("radio_search_failed"),
                cx.listener(|this, _, _, cx| {
                    this.directory.update(cx, |query, cx| query.refresh(cx));
                }),
            )
            .detail(error)
            .into_any_element(),
            Line::PinnedFailed(reason) => EmptyState::failed(
                t("library_read_failed"),
                cx.listener(|this, _, _, cx| {
                    this.stations.update(cx, |query, cx| query.refresh(cx));
                }),
            )
            .detail(reason)
            .compact()
            .into_any_element(),
            Line::Status(Status::Empty) => match self.query.trim().is_empty() {
                true => EmptyState::new(t("radio_no_stations"))
                    .icon(icons::RADIO)
                    .action(
                        t("retry"),
                        cx.listener(|this, _, _, cx| {
                            this.directory.update(cx, |query, cx| query.refresh(cx));
                        }),
                    )
                    .into_any_element(),
                false => EmptyState::new(t("radio_no_stations_match"))
                    .icon(icons::RADIO)
                    .action(
                        t("discover_clear_search"),
                        cx.listener(|this, _, window, cx| {
                            this.filter
                                .update(cx, |state, cx| state.set_value("", window, cx));
                            this.apply(String::new(), cx);
                        }),
                    )
                    .into_any_element(),
            },
            Line::Station(station, stale) => {
                let this = cx.entity().downgrade();
                let id = station.id.clone();
                let row = StationRow::new(&station)
                    .variant(StationVariant::Directory)
                    .pinned(self.pinned.contains(&station.id))
                    .playing(self.playback_of(&station))
                    .on_play(Self::player(&station))
                    .on_pin(move |_, cx| {
                        this.update(cx, |this, cx| this.toggle_pin(id.clone(), cx))
                            .ok();
                    });
                div()
                    .w_full()
                    .relative()
                    .pb_3()
                    .when(stale, |slot| slot.opacity(STALE_OPACITY))
                    .child(row)
                    .when(stale, |slot| {
                        slot.child(div().absolute().inset_0().occlude())
                    })
                    .when(ringed, |slot| {
                        slot.child(focus::ring(style::radius_xl(), cx))
                    })
                    .into_any_element()
            }
        }
    }

    /// The virtualized list inside the one tab stop its arrows walk.
    fn rows(&self, cx: &mut Context<Self>) -> Stateful<gpui_kit::Div> {
        self.roving
            .group(div().id("radio-list"), "RadioList")
            .flex_1()
            .min_h_0()
            .w_full()
            .on_key_down(
                cx.listener(|this, event: &KeyDownEvent, window, cx| this.key(event, window, cx)),
            )
            .child(
                // Virtualized: a whole directory rebuilt on every scrolled frame is what made this page lag.
                list(
                    self.list.clone(),
                    cx.processor(|this, index: usize, window, cx| this.line(index, window, cx)),
                )
                .size_full(),
            )
    }

    /// The search box, which hands the arrow keys to the list when Down is pressed in it.
    fn search(&self, cx: &mut Context<Self>) -> gpui_kit::Div {
        div()
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "down" && !this.playable.is_empty() {
                    window.focus(this.roving.focus_handle(), cx);
                    this.roving.set_cursor(0);
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .child(SearchField::new(&self.filter).cleanable(true))
    }
}

/// A pinned or server row's slot: the gap that follows it and the focus ring over it.
fn slot(row: StationRow, last: bool, ringed: bool, cx: &App) -> Div {
    div()
        .w_full()
        .relative()
        .map(|slot| match last {
            true => slot.pb_8(),
            false => slot.pb_3(),
        })
        .child(row)
        .when(ringed, |slot| {
            slot.child(focus::ring(style::radius_xl(), cx))
        })
}

/// What the directory says in place of stations.
#[derive(Clone)]
enum Status {
    Loading,
    Failed(SharedString),
    Empty,
}

/// One line of the page's list; only the ones on screen are ever built.
#[derive(Clone)]
enum Line {
    /// The pinned group's title; the count is how many pins the search hides when it hides them all.
    SelectedHeading(Option<usize>),
    // The last pinned row carries the gap before the directory.
    Pinned(RadioStationInfo, bool),
    ServerHeading,
    // The last row of the group carries the gap before what follows, as the pinned one does.
    Server(RadioStationInfo, bool),
    /// `stale` while a newer search is out; `shown` is how many stations the directory holds.
    DirectoryHeading {
        stale: bool,
        shown: usize,
    },
    Status(Status),
    /// The pinned stations could not be read; they are still pinned, so the section says so.
    PinnedFailed(SharedString),
    /// A directory row, dimmed while its search is stale.
    Station(RadioStationInfo, bool),
}

impl Line {
    /// The station a row plays, for the lines the arrows stop on.
    fn station(&self) -> Option<&RadioStationInfo> {
        match self {
            Line::Pinned(station, _) | Line::Server(station, _) | Line::Station(station, _) => {
                Some(station)
            }
            _ => None,
        }
    }
}

impl Render for Radio {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if ::theme::mobile::is_compact(cx) {
            return self.phone(cx).into_any_element();
        }
        let search = self
            .search(cx)
            .id("radio-search")
            .w(search_width())
            .max_w_full()
            .min_w(rems(12.))
            .flex_shrink(1.);
        components::page()
            .child(
                div().w_full().mb_8().child(
                    PageHeader::new(t("radio"))
                        .icon(icons::RADIO)
                        .subtitle(t("radio_subtitle"))
                        .flush()
                        .action(search),
                ),
            )
            .child(self.rows(cx))
            .into_any_element()
    }
}

impl Radio {
    /// A phone has no room for the search box beside the title, so it gets its own full-width line.
    fn phone(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let search = self.search(cx).w_full().mb_4();
        components::page()
            .px_4()
            .pt_4()
            .child(
                div().w_full().mb_4().child(
                    PageHeader::new(t("radio"))
                        .icon(icons::RADIO)
                        .subtitle(t("radio_subtitle"))
                        .flush(),
                ),
            )
            .child(search)
            .child(self.rows(cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::component::Root;
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{ElementId, Entity, TestAppContext, px};

    struct ViewportFixture {
        width: gpui_kit::Pixels,
        radio: Entity<Radio>,
    }

    impl Render for ViewportFixture {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().w(self.width).h(px(600.)).child(self.radio.clone())
        }
    }

    #[gpui_kit::test]
    fn search_box_renders_with_finite_width_and_shrinks_in_narrow_layouts(cx: &mut TestAppContext) {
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

        let (wide, wide_input) = {
            let mut input_id = None;
            let handle = cx.add_window(|window, cx| {
                let radio = cx.new(|cx| Radio::new(window, cx));
                input_id = Some(ElementId::from((
                    "input",
                    radio.read(cx).filter.entity_id().as_u64(),
                )));
                let fixture = cx.new(|_| ViewportFixture {
                    width: px(960.),
                    radio,
                });
                Root::new(fixture, window, cx)
            });
            (handle, input_id.unwrap())
        };
        cx.update_window(wide.into(), |_, window, cx| {
            window.render_frame(cx);
            let bounds = window.find(wide_input).bounds();
            assert!(bounds.size.width > px(200.));
            assert!(bounds.right() <= px(960.));
        })
        .unwrap();

        let (narrow, narrow_input) = {
            let mut input_id = None;
            let handle = cx.add_window(|window, cx| {
                let radio = cx.new(|cx| Radio::new(window, cx));
                input_id = Some(ElementId::from((
                    "input",
                    radio.read(cx).filter.entity_id().as_u64(),
                )));
                let fixture = cx.new(|_| ViewportFixture {
                    width: px(320.),
                    radio,
                });
                Root::new(fixture, window, cx)
            });
            (handle, input_id.unwrap())
        };
        cx.update_window(narrow.into(), |_, window, cx| {
            window.render_frame(cx);
            let bounds = window.find(narrow_input).bounds();
            assert!(bounds.size.width >= px(180.));
            assert!(bounds.right() <= px(320.));
        })
        .unwrap();
    }
}
