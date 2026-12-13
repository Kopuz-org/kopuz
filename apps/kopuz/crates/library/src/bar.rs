//! The chrome over the listing: the facet switch, the filter bar and the selection pill.

use std::rc::Rc;

use api::{AlbumPresentation, FavoritesSyncMode, JobKind, SourceCapabilities, TrackFilter};
use commands::Command;
use components::format::{t, t_with};
use components::{
    DetailActions, FilterBar, FilterChip, FilterEntry, IconButton, Look, PageHeader, ProgressBar,
    Segment, Segmented, SortControl, SyncStatus, icons, style,
};
use config::{SortCriterion, SortDirection};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Anchor, AnyElement, App, Context, FontWeight, IntoElement, ParentElement as _, SharedString,
    Styled as _, WeakEntity, Window, div, px, rems,
};
use store::layout::{Density, TileSize, ViewMode};
use store::{JobsModel, Link, SourcesModel, Target};

use crate::Library;
use crate::facet::Facet;
use crate::filters::{Chip, Filters};

impl Library {
    /// The heading, the facet switch, the filter bar and the facet's own controls.
    pub(crate) fn chrome(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let count = self.total();
        let filter_bar = self.filter_bar(cx);
        let capabilities = SourcesModel::global(cx).read(cx).capabilities();
        let plays_order = self.sort().field == "plays";
        let syncing = JobsModel::global(cx)
            .read(cx)
            .progress(JobKind::FavoritesSync)
            .is_some();
        let paginated = capabilities.favorites_sync == FavoritesSyncMode::Paginated;
        let sync = (self.is_liked() && (paginated || syncing)).then(|| {
            SyncStatus::new(JobKind::FavoritesSync)
                .total(count)
                .on_refresh(|_, _, cx| start(JobKind::FavoritesSync, cx))
        });
        // A server's flat playlist catalog is pulled in by a job, whose progress the Dioxus page showed.
        let playlist_sync = (!self.is_liked()
            && self.filters().facet == Facet::Playlists
            && !capabilities.folders
            && capabilities.albums == AlbumPresentation::Remote)
            .then(|| {
                let total = store::PlaylistsModel::global(cx).read(cx).playlists().len();
                SyncStatus::new(JobKind::PlaylistSync)
                    .total(total)
                    .on_refresh(|_, _, cx| start(JobKind::PlaylistSync, cx))
            });
        let refreshing = (!self.standalone())
            .then(|| {
                let jobs = JobsModel::global(cx).read(cx);
                jobs.progress(JobKind::Scan)
                    .or_else(|| jobs.progress(JobKind::LibrarySync))
                    .map(ProgressBar::job)
            })
            .flatten();
        if components::phone::is_compact(cx) {
            let playlist_syncing = JobsModel::global(cx)
                .read(cx)
                .progress(JobKind::PlaylistSync)
                .is_some();
            let status = [
                sync.filter(|_| syncing).map(IntoElement::into_any_element),
                playlist_sync
                    .filter(|_| playlist_syncing)
                    .map(IntoElement::into_any_element),
                refreshing.map(IntoElement::into_any_element),
            ];
            // Favorites is one facet, so there is nothing to switch between.
            let switch = (!self.standalone()).then(|| self.facet_switch(false, cx));
            return self.phone_chrome(count, &capabilities, status, switch, filter_bar, cx);
        }
        let room = components::measure::width(("library-chrome-width", cx.entity_id()), window, cx);
        let narrow = room.below_or(
            style::to_px(rems(40.), window),
            window.viewport_size().width < px(900.),
            cx,
        );
        let controls = self.controls(cx);
        let standalone = self.standalone();
        // The tab row carries the counts, so the header repeats one only for a filtered total or a page without tabs.
        let show_count = standalone || self.filters().is_narrowed();
        let mut header = PageHeader::new(self.title())
            .when(show_count, |header| {
                header.count(self.count_label(count, cx))
            })
            .flush()
            .when(self.is_activity() && plays_order, |header| {
                header.subtitle(t("most_played_tracks"))
            });
        if self.is_liked() {
            header = header.when_some(self.favorites_actions(cx), |header, actions| {
                header.action(actions)
            });
        }
        let tabs = match standalone {
            true => {
                header = header.action(controls);
                None
            }
            false => {
                let switch = self.facet_switch(!narrow, cx);
                Some(
                    h_flex()
                        .w_full()
                        .flex_wrap()
                        .items_center()
                        .gap_2()
                        .child(switch)
                        .child(div().ml_auto().child(controls)),
                )
            }
        };
        for button in self.header_buttons(&capabilities, cx) {
            header = header.action(button);
        }
        v_flex()
            .relative()
            .w_full()
            .flex_shrink_0()
            .gap_4()
            .pb_4()
            .child(header)
            .children(self.is_activity().then(|| self.activity_switch(cx)))
            .children(self.listening.clone())
            .children(sync)
            .children(playlist_sync)
            .children(refreshing)
            .children(tabs)
            .child(filter_bar)
            .child(room.probe())
            .into_any_element()
            .tap(window)
    }

    /// The Activity page's heading over its recap, in place of the listing's chrome.
    pub(crate) fn recap_chrome(&self, cx: &mut Context<Self>) -> AnyElement {
        v_flex()
            .w_full()
            .flex_shrink_0()
            .gap_4()
            .pb_4()
            .child(PageHeader::new(self.title()).flush())
            .child(self.activity_switch(cx))
            .into_any_element()
    }

    /// Most played or the recap: the two things the Activity page shows.
    fn activity_switch(&self, cx: &mut Context<Self>) -> AnyElement {
        let page = cx.entity().downgrade();
        div()
            .flex()
            .self_start()
            .child(
                Segmented::new("activity-view")
                    .segment(
                        Segment::new("most-played")
                            .icon(icons::ACTIVITY)
                            .label(t("recap_tab_most_played")),
                    )
                    .segment(
                        Segment::new("recap")
                            .icon(icons::HISTORY)
                            .label(t("recap_tab")),
                    )
                    .selected(Some(usize::from(self.showing_recap())))
                    .on_select(move |index, _, cx| {
                        page.update(cx, |this, cx| this.show_recap(*index == 1, cx))
                            .ok();
                    }),
            )
            .into_any_element()
    }

    /// The header's count, in the facet's own unit; the playlists facet counts playlists, not the folders beside them.
    fn count_label(&self, count: usize, cx: &App) -> SharedString {
        match self.filters().facet {
            Facet::Tracks => t_with("track_count", &[("count", count.into())]),
            Facet::Albums if components::phone::is_compact(cx) => {
                t_with("album_count", &[("count", count.into())])
            }
            Facet::Artists if components::phone::is_compact(cx) => {
                t_with("artist_count", &[("count", count.into())])
            }
            Facet::Playlists => {
                let query = self.filters().search.trim().to_lowercase();
                let playlists = store::PlaylistsModel::global(cx)
                    .read(cx)
                    .playlists()
                    .iter()
                    .filter(|playlist| {
                        query.is_empty() || playlist.name.to_lowercase().contains(&query)
                    })
                    .count();
                t_with("playlist_folder_count", &[("count", playlists.into())])
            }
            _ => t_with("library_count", &[("count", count.into())]),
        }
    }

    /// A tab's name with the whole library's count of it, which a phone's summary line carries instead.
    fn tab_label(&self, facet: Facet, compact: bool, cx: &App) -> SharedString {
        let label = t(facet.label_key());
        if compact {
            return label;
        }
        let held = self.counts.read(cx).value().copied();
        let count = match facet {
            Facet::Tracks => held.and_then(|counts| counts.tracks),
            Facet::Albums => held.and_then(|counts| counts.albums),
            Facet::Artists => held.and_then(|counts| counts.artists),
            Facet::Playlists => {
                let playlists = store::PlaylistsModel::global(cx).read(cx);
                playlists
                    .is_loaded()
                    .then(|| playlists.playlists().len() as u32)
            }
        };
        SharedString::from(facet_tab_text(&label, count))
    }

    /// Tracks, Albums, Artists, Playlists: the same listing, presented four ways.
    fn facet_switch(&self, glyphs: bool, cx: &mut Context<Self>) -> AnyElement {
        let active = self.filters().facet;
        let page = cx.entity().downgrade();
        let compact = components::phone::is_compact(cx);
        let glyphs = glyphs && !compact;
        let labels: Vec<SharedString> = Facet::ALL
            .iter()
            .map(|facet| self.tab_label(*facet, compact, cx))
            .collect();
        div()
            .flex()
            .map(|row| match compact {
                true => row.w_full(),
                false => row.self_start(),
            })
            .child(
                Segmented::new("library-facet")
                    .fill(compact)
                    .segments(Facet::ALL.iter().zip(labels).map(move |(facet, label)| {
                        let segment = Segment::new(facet.name());
                        let segment = match glyphs {
                            true => segment.icon(facet.icon()),
                            false => segment,
                        };
                        segment.label(label)
                    }))
                    .selected(Facet::ALL.iter().position(|facet| *facet == active))
                    .on_select(move |index, _, cx| {
                        let Some(facet) = Facet::ALL.get(*index).copied() else {
                            return;
                        };
                        page.update(cx, |this, cx| {
                            let mut filters = this.filters().clone();
                            filters.facet = facet;
                            this.set_filters(filters, true, cx);
                        })
                        .ok();
                    }),
            )
            .into_any_element()
    }

    /// Type to filter, then the chips that compose on top of what was typed.
    fn filter_bar(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let filters = self.filters().clone();
        // On Favorites the liked filter is the page itself, not a narrowing to clear.
        let narrowed = match self.is_liked() {
            true => filters != Filters::default().held_to_liked(),
            false => filters.is_narrowed(),
        };
        let mut bar = FilterBar::new(&self.search)
            .narrowed(narrowed)
            .on_clear(cx.listener(|this, _, window, cx| {
                let cleared = this.filters().cleared();
                this.search
                    .update(cx, |state, cx| state.set_value("", window, cx));
                this.set_filters(cleared, true, cx);
            }));
        let liked = self.is_liked();
        let capabilities = SourcesModel::global(cx).read(cx).capabilities();
        let shown: Vec<Chip> = Chip::ALL
            .iter()
            .copied()
            .filter(|chip| filters.applies(*chip))
            .filter(|chip| !(liked && *chip == Chip::Favorites))
            .filter(|chip| self.offered(*chip, &filters, &capabilities, cx))
            .collect();
        for chip in shown {
            bar = bar.chip(self.chip(chip, &filters, cx));
        }
        bar.into_any_element()
    }

    /// Whether the source and the library have anything behind a chip; one that is lit stays so it can be cleared.
    fn offered(
        &self,
        chip: Chip,
        filters: &Filters,
        capabilities: &SourceCapabilities,
        cx: &App,
    ) -> bool {
        match chip {
            Chip::Downloaded => capabilities.downloads || filters.downloaded,
            Chip::Folder => {
                (capabilities.scan_folders && !scan_roots(cx).is_empty())
                    || filters.folder.is_some()
            }
            Chip::Genre => !self.known_genres(cx).is_empty() || filters.genre.is_some(),
            Chip::Years => !decades(self.year_span(cx)).is_empty() || filters.years.is_some(),
            Chip::Favorites => true,
        }
    }

    /// One chip: lit when it is narrowing, and carrying its own menu when it picks a value.
    fn chip(&self, chip: Chip, filters: &Filters, cx: &mut Context<Self>) -> FilterChip {
        let (lit, label) = match chip {
            Chip::Favorites => (filters.favorites, t(chip.label_key())),
            Chip::Downloaded => (filters.downloaded, t(chip.label_key())),
            Chip::Genre => match &filters.genre {
                Some(genre) => (true, SharedString::from(genre.clone())),
                None => (false, t(chip.label_key())),
            },
            Chip::Years => match filters.years {
                Some((from, to)) => (true, SharedString::from(format!("{from}–{to}"))),
                None => (false, t(chip.label_key())),
            },
            Chip::Folder => match &filters.folder {
                Some(folder) => (true, SharedString::from(leaf_of(folder))),
                None => (false, t(chip.label_key())),
            },
        };
        let page = cx.entity().downgrade();
        if !chip.has_menu() {
            return FilterChip::toggle(chip.id(), chip.icon(), label, lit, move |_, cx| {
                page.update(cx, |this, cx| {
                    let mut filters = this.filters().clone();
                    match chip {
                        Chip::Favorites => filters.favorites = !filters.favorites,
                        Chip::Downloaded => filters.downloaded = !filters.downloaded,
                        _ => {}
                    }
                    this.set_filters(filters, true, cx);
                })
                .ok();
            });
        }
        let entries = self.chip_entries(chip, cx);
        FilterChip::menu(
            chip.id(),
            chip.icon(),
            label,
            lit,
            entries,
            move |value, _, cx| {
                page.update(cx, |this, cx| {
                    let mut filters = this.filters().clone();
                    apply_chip(&mut filters, chip, value);
                    this.set_filters(filters, true, cx);
                })
                .ok();
            },
        )
    }

    /// What a menu chip offers: the value it would set, what to call it, and whether it is on.
    fn chip_entries(&self, chip: Chip, cx: &App) -> Vec<FilterEntry> {
        let filters = self.filters();
        let entry = |value: Option<String>, label: SharedString, checked: bool| FilterEntry {
            value,
            label,
            checked,
        };
        let mut entries = vec![entry(
            None,
            t("library_chip_any"),
            chip_is_off(filters, chip),
        )];
        match chip {
            Chip::Genre => {
                for genre in self.known_genres(cx) {
                    let checked = filters.genre.as_deref() == Some(genre.as_str());
                    entries.push(entry(
                        Some(genre.clone()),
                        SharedString::from(genre),
                        checked,
                    ));
                }
            }
            Chip::Years => {
                for (from, to) in decades(self.year_span(cx)) {
                    let checked = filters.years == Some((from, to));
                    entries.push(entry(
                        Some(format!("{from}-{to}")),
                        SharedString::from(format!("{from}–{to}")),
                        checked,
                    ));
                }
            }
            Chip::Folder => {
                for root in scan_roots(cx) {
                    let checked = filters.folder.as_deref() == Some(root.as_str());
                    entries.push(entry(
                        Some(root.clone()),
                        SharedString::from(leaf_of(&root)),
                        checked,
                    ));
                }
            }
            _ => {}
        }
        entries
    }

    /// The facet's own knobs: how it is ordered, then one menu for how it is drawn.
    fn controls(&self, cx: &mut Context<Self>) -> AnyElement {
        let sort = match self.filters().facet {
            Facet::Tracks => self.track_sort_control(cx),
            _ => self.grid_sort_control(cx),
        };
        h_flex()
            .gap_2()
            .items_center()
            .child(sort)
            .child(self.view_menu(cx))
            .into_any_element()
    }

    /// How the facet is drawn: grouping, row height and columns for tracks, grid or list and tile size for the rest.
    fn view_menu(&self, cx: &mut Context<Self>) -> AnyElement {
        let facet = self.filters().facet;
        let page = cx.entity().downgrade();
        let group = self.group_by().map(str::to_string);
        let density = self.density();
        let columns = self.columns().to_vec();
        let (mode, tile) = (self.mode, self.tile);
        self.quiet("library-view-menu", icons::SLIDERS, t("view"), cx)
            .dropdown_menu(move |menu, window, cx| {
                if facet == Facet::Tracks {
                    let menu = menu.label(t("library_group_by"));
                    let menu = group_items(menu, &page, group.as_deref());
                    let menu = menu.separator().label(t("library_density"));
                    let menu = density_items(menu, &page, density);
                    let menu = menu.separator().label(t("library_columns"));
                    return crate::tracks::columns_menu(page.clone(), &columns, menu, window, cx);
                }
                let mut menu = menu.label(t("view"));
                for (value, key) in [
                    (ViewMode::Grid, "view_grid"),
                    (ViewMode::Table, "view_list"),
                ] {
                    let page = page.clone();
                    menu = menu.item(PopupMenuItem::new(t(key)).checked(mode == value).on_click(
                        move |_, _, cx| {
                            page.update(cx, |this, cx| {
                                this.write_facet(cx, move |facet| facet.mode = value)
                            })
                            .ok();
                        },
                    ));
                }
                if mode == ViewMode::Grid {
                    menu = menu.separator().label(t("library_tile_size"));
                    menu = tile_items(menu, &page, tile);
                }
                menu
            })
            .into_any_element()
    }

    /// Play and shuffle the whole of Favorites; nothing to play while it is empty.
    fn favorites_actions(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.total() == 0 {
            return None;
        }
        let (play, shuffle) = (cx.weak_entity(), cx.weak_entity());
        Some(
            DetailActions::new("favorites-actions", Rc::<[String]>::from([]))
                .look(Look::Compact)
                .play_with(move |_, _, cx| {
                    play.update(cx, |this, cx| this.play_whole(false, cx)).ok();
                })
                .shuffle_with(move |_, _, cx| {
                    shuffle
                        .update(cx, |this, cx| this.play_whole(true, cx))
                        .ok();
                })
                .into_any_element(),
        )
    }

    /// Favorites starts the source's radio of them; the library pulls itself in again, and playlists are made here.
    fn header_buttons(
        &self,
        capabilities: &SourceCapabilities,
        cx: &mut Context<Self>,
    ) -> Vec<IconButton> {
        if self.is_activity() {
            return Vec::new();
        }
        if self.is_liked() {
            let Some(id) = capabilities.favorites_playlist.clone() else {
                return Vec::new();
            };
            return vec![
                IconButton::new("favorites-radio", icons::RADIO)
                    .tooltip(t("start_radio"))
                    .on_click(move |_, _, cx| store::actions::start_playlist_radio(id.clone(), cx)),
            ];
        }
        let mut buttons = match self.filters().facet {
            Facet::Playlists => self.playlist_buttons(cx),
            _ => Vec::new(),
        };
        let (kind, label) = match (capabilities.scan_folders, capabilities.sync) {
            (true, _) => (JobKind::Scan, "rescan_library"),
            (false, true) => (JobKind::LibrarySync, "refresh_music_library"),
            (false, false) => return buttons,
        };
        let running = JobsModel::global(cx).read(cx).progress(kind).is_some();
        buttons.push(
            IconButton::new("library-refresh", icons::REFRESH)
                .tooltip(t(label))
                .loading(running)
                .disabled(running)
                .on_click(move |_, _, cx| start(kind, cx)),
        );
        buttons
    }

    /// A phone's chrome, all of it outside the scroller so the tabs and the filter stay put: the title over
    /// one summary line that carries the counts, the tabs, one row of controls, and the filter. A sync shows
    /// its row only while it runs; its refresh waits in the more-menu.
    fn phone_chrome(
        &mut self,
        count: usize,
        capabilities: &SourceCapabilities,
        status: [Option<AnyElement>; 3],
        switch: Option<AnyElement>,
        filter_bar: AnyElement,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let summary = self.summary_line(cx);
        let header = PageHeader::new(self.title())
            .when(summary.is_none(), |header| {
                header.count(self.count_label(count, cx))
            })
            .flush()
            .when(
                self.is_activity() && self.sort().field == "plays",
                |header| header.subtitle(t("most_played_tracks")),
            )
            .when_some(summary, |header, summary| header.subtitle(summary));
        let controls = self.phone_controls(capabilities, cx);
        v_flex()
            .w_full()
            .flex_shrink_0()
            .gap_3()
            .pb_3()
            .child(header)
            .children(status.into_iter().flatten())
            .children(switch)
            .child(controls)
            .child(filter_bar)
            .into_any_element()
    }

    /// What the library holds, on one muted line in place of the desktop's four cards.
    fn summary_line(&self, cx: &App) -> Option<SharedString> {
        if self.standalone() {
            return None;
        }
        let counts = self.counts.read(cx).value().copied()?;
        let playlists = store::PlaylistsModel::global(cx).read(cx);
        let playlists = playlists
            .is_loaded()
            .then(|| playlists.playlists().len() as u32);
        let parts: Vec<String> = [
            counts
                .tracks
                .map(|count| t_with("track_count", &[("count", count.into())])),
            counts
                .albums
                .map(|count| t_with("album_count", &[("count", count.into())])),
            counts
                .artists
                .map(|count| t_with("artist_count", &[("count", count.into())])),
            playlists.map(|count| t_with("playlist_folder_count", &[("count", count.into())])),
        ]
        .into_iter()
        .flatten()
        .map(|part| part.to_string())
        .collect();
        (!parts.is_empty()).then(|| SharedString::from(parts.join(" · ")))
    }

    /// One row that fits the width: how the tab is drawn, sized and ordered on the left, and one menu on the right
    /// holding refresh, making and whatever else is pressed less often. Every control is a touch target's box
    /// set edge to edge, so no two presses overlap and the row is never wider than six of them.
    fn phone_controls(
        &self,
        capabilities: &SourceCapabilities,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let facet = self.filters().facet;
        let actions = self.phone_actions(capabilities, cx);
        let more = phone_more(&self.title(), actions, cx);
        h_flex()
            .w_full()
            .flex_shrink_0()
            .items_center()
            .when(facet == Facet::Tracks, |row| {
                row.child(self.track_sort_control(cx))
                    .child(self.group_control(cx))
                    .child(self.density_control(cx))
            })
            .when(facet != Facet::Tracks, |row| {
                row.child(self.phone_view_control(cx))
                    .child(self.phone_tile_control(cx))
                    .child(self.grid_sort_control(cx))
            })
            .child(div().flex_1())
            .children(more)
            .into_any_element()
    }

    /// What a phone's more-menu offers: the header's buttons on desktop, each as an item that does the same.
    fn phone_actions(
        &self,
        capabilities: &SourceCapabilities,
        cx: &Context<Self>,
    ) -> Vec<MenuAction> {
        if self.is_activity() {
            return Vec::new();
        }
        let jobs = JobsModel::global(cx).read(cx);
        let refresh = |kind: JobKind| {
            MenuAction::new(icons::REFRESH, t("refresh"), move |_, cx| start(kind, cx))
                .disabled(jobs.progress(kind).is_some())
        };
        if self.is_liked() {
            let mut actions = Vec::new();
            if self.total() > 0 {
                let (play, shuffle) = (cx.weak_entity(), cx.weak_entity());
                actions.push(MenuAction::new(icons::PLAY, t("play"), move |_, cx| {
                    play.update(cx, |this, cx| this.play_whole(false, cx)).ok();
                }));
                actions.push(MenuAction::new(
                    icons::SHUFFLE,
                    t("shuffle"),
                    move |_, cx| {
                        shuffle
                            .update(cx, |this, cx| this.play_whole(true, cx))
                            .ok();
                    },
                ));
            }
            if let Some(id) = capabilities.favorites_playlist.clone() {
                actions.push(MenuAction::new(
                    icons::RADIO,
                    t("start_radio"),
                    move |_, cx| store::actions::start_playlist_radio(id.clone(), cx),
                ));
            }
            if capabilities.favorites_sync == FavoritesSyncMode::Paginated {
                actions.push(refresh(JobKind::FavoritesSync));
            }
            return actions;
        }
        let mut actions = match self.filters().facet {
            Facet::Playlists => crate::playlists::playlist_actions(cx),
            _ => Vec::new(),
        };
        if self.filters().facet == Facet::Playlists
            && !capabilities.folders
            && capabilities.albums == AlbumPresentation::Remote
        {
            actions.push(refresh(JobKind::PlaylistSync));
        }
        let (kind, label) = match (capabilities.scan_folders, capabilities.sync) {
            (true, _) => (JobKind::Scan, "rescan_library"),
            (false, true) => (JobKind::LibrarySync, "refresh_music_library"),
            (false, false) => return actions,
        };
        let running = JobsModel::global(cx).read(cx).progress(kind).is_some();
        actions.push(
            MenuAction::new(icons::REFRESH, t(label), move |_, cx| start(kind, cx))
                .disabled(running),
        );
        actions
    }

    /// A phone's grid and list: two touch targets side by side.
    fn phone_view_control(&self, cx: &mut Context<Self>) -> AnyElement {
        let page = cx.entity().downgrade();
        components::phone::view_switch(
            "library-view",
            self.mode == ViewMode::Grid,
            move |grid, cx| {
                let next = match grid {
                    true => ViewMode::Grid,
                    false => ViewMode::Table,
                };
                page.update(cx, |this, cx| {
                    this.write_facet(cx, move |facet| facet.mode = next)
                })
                .ok();
            },
            cx,
        )
    }

    /// A phone's tile size: one 48px toggle between two columns across and three.
    fn phone_tile_control(&self, cx: &mut Context<Self>) -> AnyElement {
        let (next, label) = match self.phone_columns() {
            3 => (TileSize::Medium, t(tile_label_key(TileSize::Small))),
            _ => (TileSize::Small, t(tile_label_key(TileSize::Medium))),
        };
        let page = cx.entity().downgrade();
        self.quiet("library-tile", icons::EXPAND, label, cx)
            .on_click(move |_, _, cx| {
                page.update(cx, |this, cx| {
                    this.write_facet(cx, move |facet| facet.tile = next)
                })
                .ok();
            })
            .into_any_element()
    }

    /// A phone's rows have no column headers to click, so the tracks' order lives in a menu as a grid's does.
    fn track_sort_control(&self, cx: &mut Context<Self>) -> AnyElement {
        let held = self.sort().clone();
        let fields: [(&'static str, &'static str); 5] = [
            ("title", "sort_field_title"),
            ("artist", "sort_field_artist"),
            ("album", "sort_field_album"),
            ("duration", "sort_field_duration"),
            ("added", "sort_field_date_added"),
        ];
        let criteria: Vec<SortCriterion<&'static str>> = fields
            .iter()
            .find(|(id, _)| *id == held.field)
            .map(|(id, _)| {
                let direction = match held.descending {
                    true => SortDirection::Desc,
                    false => SortDirection::Asc,
                };
                vec![SortCriterion::new(*id, direction)]
            })
            .unwrap_or_default();
        let page = cx.entity().downgrade();
        let liked = self.is_liked();
        SortControl::new("library-track-sort", criteria)
            .fields(fields.into_iter().map(|(id, key)| (id, t(key))))
            .clearable(liked)
            .glyph_on_phone(true)
            .on_change(move |criteria, cx| {
                let next = match criteria.first() {
                    Some(first) => store::layout::Sort {
                        field: first.field.to_string(),
                        descending: first.direction == SortDirection::Desc,
                    },
                    None if liked => store::layout::Sort {
                        field: String::new(),
                        descending: false,
                    },
                    None => return,
                };
                page.update(cx, |this, cx| {
                    this.write_facet(cx, move |facet| facet.sort = next)
                })
                .ok();
            })
            .into_any_element()
    }

    fn quiet(&self, id: &'static str, icon: &'static str, label: SharedString, cx: &App) -> Button {
        if components::phone::is_compact(cx) {
            return components::phone::tool_button(id, icon, label, cx);
        }
        Button::new(id)
            .custom(style::raised_button(style::white(0.7, cx), cx))
            .icon(icons::icon(icon))
            .label(label)
            .h_7()
            .px_3()
            .text_xs()
    }

    fn group_control(&self, cx: &mut Context<Self>) -> AnyElement {
        let held = self.group_by().map(str::to_string);
        let label = match held.as_deref() {
            Some(field) => t(group_label_key(field)),
            None => t("library_group_none"),
        };
        let page = cx.entity().downgrade();
        self.quiet(
            "library-group",
            icons::ROWS,
            SharedString::from(format!("{}: {}", t("library_group_by"), label)),
            cx,
        )
        .dropdown_menu(move |menu, _, _| group_items(menu, &page, held.as_deref()))
        .into_any_element()
    }

    fn density_control(&self, cx: &mut Context<Self>) -> AnyElement {
        let held = self.density();
        let page = cx.entity().downgrade();
        self.quiet(
            "library-density",
            icons::ROWS,
            t(density_label_key(held)),
            cx,
        )
        .dropdown_menu(move |menu, _, _| density_items(menu, &page, held))
        .into_any_element()
    }

    /// A grid has no column headers to click, so its order lives in a menu.
    fn grid_sort_control(&self, cx: &mut Context<Self>) -> AnyElement {
        let held = self.sort().clone();
        let fields: Vec<(&'static str, &'static str)> = match self.filters().facet {
            Facet::Artists => vec![
                ("title", "sort_field_name"),
                ("tracks", "sort_field_tracks"),
                ("albums", "sort_field_albums"),
            ],
            Facet::Playlists => vec![
                ("title", "sort_field_name"),
                ("tracks", "sort_field_tracks"),
            ],
            _ => vec![
                ("title", "sort_field_title"),
                ("artist", "sort_field_artist"),
                ("year", "sort_field_year"),
                ("played", "sort_field_last_played"),
            ],
        };
        // The listing holds one criterion; the shared control edits a stack, so it is a stack of one.
        let criteria: Vec<SortCriterion<&'static str>> = fields
            .iter()
            .find(|(id, _)| *id == held.field)
            .map(|(id, _)| {
                let direction = match held.descending {
                    true => SortDirection::Desc,
                    false => SortDirection::Asc,
                };
                vec![SortCriterion::new(*id, direction)]
            })
            .unwrap_or_default();
        let page = cx.entity().downgrade();
        SortControl::new("library-grid-sort", criteria)
            .fields(fields.into_iter().map(|(id, key)| (id, t(key))))
            .clearable(false)
            .glyph_on_phone(true)
            .on_change(move |criteria, cx| {
                let Some(first) = criteria.first() else {
                    return;
                };
                let next = store::layout::Sort {
                    field: first.field.to_string(),
                    descending: first.direction == SortDirection::Desc,
                };
                page.update(cx, |this, cx| {
                    this.write_facet(cx, move |facet| facet.sort = next)
                })
                .ok();
            })
            .into_any_element()
    }

    /// The pill over the listing while anything is picked. It never says nothing is.
    pub(crate) fn selection_bar(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.selection.is_active() {
            return None;
        }
        let count = self.selection.count(self.total());
        if count == 0 {
            return None;
        }
        let target = self.pill_target();
        let run = cx.entity().downgrade();
        let cancel = cx.entity().downgrade();
        // The dots menu runs through the same callback, so `run_on_selection` guards it too.
        let pill = commands::selection_bar(
            "library-selection",
            count,
            target,
            move |command, _, window, cx| {
                run.update(cx, |this, cx| this.run_on_selection(command, window, cx))
                    .ok();
            },
            cx,
        )
        .lift(crate::PILL_LIFT)
        .on_cancel(move |_, cx| {
            cancel
                .update(cx, |this, cx| {
                    this.selection.clear();
                    cx.notify();
                })
                .ok();
        });
        Some(pill.into_any_element())
    }

    /// What the pill's labels describe; under select-all the keys are fetched when a verb is pressed.
    fn pill_target(&self) -> Target {
        if let Some(target) = self.picked_target() {
            return target;
        }
        let picked = self.selection.picked().len();
        if !self.selection.is_everything() && picked > 1 {
            let label = t_with("library_selected", &[("count", picked.into())]);
            return Target::tracks(Vec::new(), label);
        }
        Target::tracks(Vec::new(), t("library_whole_selection"))
    }

    /// The target for what was actually clicked, when the keys are already in hand.
    fn picked_target(&self) -> Option<Target> {
        if self.selection.is_everything() {
            return None;
        }
        let picked = self.selection.picked();
        if picked.is_empty() {
            return None;
        }
        if self.filters().facet == Facet::Tracks {
            let keys: Vec<SharedString> = picked
                .iter()
                .map(|key| SharedString::from(key.clone()))
                .collect();
            return Some(Target::selection(keys, self.first_title()));
        }
        if picked.len() == 1 {
            return self
                .tiles
                .iter()
                .find(|tile| tile.id.as_ref() == picked[0])
                .map(|tile| tile.target.clone());
        }
        None
    }

    /// The title of the row picked first, which names the whole selection.
    fn first_title(&self) -> String {
        self.selection
            .picked()
            .first()
            .and_then(|key| {
                self.rows
                    .iter()
                    .find(|row| &row.key == key)
                    .map(|row| row.title.clone())
            })
            .unwrap_or_default()
    }

    /// Run a verb on the selection, fetching the keys first when the selection is a filter.
    pub(crate) fn run_on_selection(
        &mut self,
        command: &'static Command,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.resolving {
            return;
        }
        if let Some(target) = self.picked_target() {
            command.perform(target, window, cx);
            self.selection.clear();
            cx.notify();
            return;
        }
        let label = t("library_whole_selection");
        let resolve = self.resolve_selection(cx);
        self.resolving = true;
        self._resolve = Some(cx.spawn_in(window, async move |this, cx| {
            let keys = match resolve.await {
                Ok(keys) => keys,
                // Said out loud, or the verb pressed would just do nothing.
                Err(error) => {
                    tracing::warn!(%error, "could not resolve the selection");
                    this.update(cx, |this, cx| {
                        this.resolving = false;
                        store::Notices::failed(&error, cx)
                    })
                    .ok();
                    return;
                }
            };
            this.update_in(cx, |this, window, cx| {
                this.resolving = false;
                if keys.is_empty() {
                    return;
                }
                command.perform(Target::tracks(keys, label.clone()), window, cx);
                this.selection.clear();
                cx.notify();
            })
            .ok();
        }));
    }

    /// The keys a filter-scoped selection stands for, read once, at the moment they are needed.
    fn resolve_selection(
        &self,
        cx: &mut Context<Self>,
    ) -> impl std::future::Future<Output = Result<Vec<SharedString>, api::ApiError>> + use<> {
        let filter = self.filters().track_filter(self.sort());
        let folder = self.filters().folder.clone();
        let picked: Vec<String> = self.selection.picked().to_vec();
        let facet = self.filters().facet;
        let playlists: Vec<(String, Vec<String>)> = match facet {
            Facet::Playlists => {
                let model = store::PlaylistsModel::global(cx).read(cx);
                let held = model.playlists();
                let folders = model.folders().iter().map(|folder| {
                    let keys = crate::playlists::folder_keys(folder, held);
                    (folder.id.clone(), keys)
                });
                held.iter()
                    .map(|playlist| (playlist.id.clone(), playlist.track_keys.clone()))
                    .chain(folders)
                    .collect()
            }
            _ => Vec::new(),
        };
        let call = Link::global(cx).call(move |api| {
            let filter = filter.clone();
            let folder = folder.clone();
            let picked = picked.clone();
            let playlists = playlists.clone();
            async move { gather(api, facet, filter, folder, picked, playlists).await }
        });
        async move {
            call.await
                .map(|keys| keys.into_iter().map(SharedString::from).collect())
        }
    }
}

/// Every key the selection stands for, whichever facet it was made on.
async fn gather(
    api: std::sync::Arc<dyn api::KopuzApi>,
    facet: Facet,
    filter: TrackFilter,
    folder: Option<String>,
    picked: Vec<String>,
    playlists: Vec<(String, Vec<String>)>,
) -> Result<Vec<String>, api::ApiError> {
    if picked.is_empty() {
        // Playlists are always held whole, so select-all there arrives as explicit ids.
        if facet == Facet::Playlists {
            return Ok(Vec::new());
        }
        // Select-all: the listing entire, read once rather than held as keys; a folder chip is the
        // listing the page draws.
        let page = match folder {
            Some(prefix) => api.folder_tracks(prefix, store::all()).await?,
            None => api.tracks(filter, store::all()).await?,
        };
        return Ok(page.items.into_iter().map(|track| track.key).collect());
    }
    let mut keys = Vec::new();
    for id in picked {
        match facet {
            Facet::Tracks => keys.push(id),
            Facet::Albums => {
                let page = api.album_tracks(id, store::all()).await?;
                keys.extend(page.items.into_iter().map(|track| track.key));
            }
            Facet::Artists => {
                let page = api.artist_tracks(id, store::all()).await?;
                keys.extend(page.items.into_iter().map(|track| track.key));
            }
            Facet::Playlists => {
                if let Some((_, held)) = playlists.iter().find(|(held, _)| held == &id) {
                    keys.extend(held.iter().cloned());
                }
            }
        }
    }
    Ok(keys)
}

pub(crate) fn stat_card(
    label: SharedString,
    icon: &'static str,
    value: impl Into<SharedString>,
    cx: &App,
) -> AnyElement {
    h_flex()
        .flex_1()
        .min_w_0()
        .gap_3()
        .p_4()
        .items_center()
        .rounded(style::radius_xl())
        .border_1()
        .border_color(style::white(style::BORDER_SOFT, cx))
        .child(
            div()
                .size_10()
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .rounded(style::radius_lg())
                .bg(style::white(style::RAISED, cx))
                .child(icons::icon(icon).text_color(style::white(style::TEXT_SECONDARY, cx))),
        )
        .child(
            v_flex()
                .min_w_0()
                .child(
                    div()
                        .text_xs()
                        .truncate()
                        .text_color(style::slate_500(cx))
                        .child(label),
                )
                .child(
                    div()
                        .text_xl()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(value.into()),
                ),
        )
        .into_any_element()
}

/// A count with narrow no-break spaces between its thousands, which reads the same in every locale.
fn grouped(value: u32) -> String {
    let digits = value.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push('\u{202F}');
        }
        out.push(digit);
    }
    out
}

/// A tab's text: its name, then the count when the library could give one.
fn facet_tab_text(label: &str, count: Option<u32>) -> String {
    match count {
        Some(count) => format!("{label} {}", grouped(count)),
        None => label.to_string(),
    }
}

/// The group-by choices, shared by the phone's pill and the desktop's view menu.
fn group_items(mut menu: PopupMenu, page: &WeakEntity<Library>, held: Option<&str>) -> PopupMenu {
    for field in [None, Some("album"), Some("artist"), Some("year")] {
        let page = page.clone();
        let name = match field {
            Some(field) => t(group_label_key(field)),
            None => t("library_group_none"),
        };
        menu = menu.item(PopupMenuItem::new(name).checked(held == field).on_click(
            move |_, _, cx| {
                page.update(cx, |this, cx| {
                    let group = field.map(str::to_string);
                    // Groups are only contiguous when the listing runs in their order.
                    let sort = group.clone().map(|field| store::layout::Sort {
                        field,
                        descending: false,
                    });
                    this.write_facet(cx, move |facet| {
                        facet.group_by = group;
                        if let Some(sort) = sort {
                            facet.sort = sort;
                        }
                    });
                })
                .ok();
            },
        ));
    }
    menu
}

/// The row-height choices, shared by the phone's pill and the desktop's view menu.
fn density_items(mut menu: PopupMenu, page: &WeakEntity<Library>, held: Density) -> PopupMenu {
    for density in [Density::Comfortable, Density::Compact] {
        let page = page.clone();
        menu = menu.item(
            PopupMenuItem::new(t(density_label_key(density)))
                .checked(density == held)
                .on_click(move |_, _, cx| {
                    page.update(cx, |this, cx| {
                        this.write_facet(cx, move |facet| facet.density = density)
                    })
                    .ok();
                }),
        );
    }
    menu
}

/// The tile-size choices of a grid.
fn tile_items(mut menu: PopupMenu, page: &WeakEntity<Library>, held: TileSize) -> PopupMenu {
    for size in [TileSize::Small, TileSize::Medium, TileSize::Large] {
        let page = page.clone();
        menu = menu.item(
            PopupMenuItem::new(t(tile_label_key(size)))
                .checked(size == held)
                .on_click(move |_, _, cx| {
                    page.update(cx, |this, cx| {
                        this.write_facet(cx, move |facet| facet.tile = size)
                    })
                    .ok();
                }),
        );
    }
    menu
}

fn chip_is_off(filters: &Filters, chip: Chip) -> bool {
    match chip {
        Chip::Genre => filters.genre.is_none(),
        Chip::Years => filters.years.is_none(),
        Chip::Folder => filters.folder.is_none(),
        Chip::Favorites => !filters.favorites,
        Chip::Downloaded => !filters.downloaded,
    }
}

fn apply_chip(filters: &mut Filters, chip: Chip, value: Option<String>) {
    match chip {
        Chip::Genre => filters.genre = value,
        Chip::Folder => filters.folder = value,
        Chip::Years => {
            filters.years = value.and_then(|value| {
                let (from, to) = value.split_once('-')?;
                Some((from.parse().ok()?, to.parse().ok()?))
            })
        }
        _ => {}
    }
}

/// The decades a library actually spans, so the menu never offers an empty one.
fn decades(span: Option<(u16, u16)>) -> Vec<(u16, u16)> {
    let Some((first, last)) = span else {
        return Vec::new();
    };
    let start = first / 10 * 10;
    let end = last / 10 * 10;
    (0..=((end.saturating_sub(start)) / 10))
        .map(|step| {
            let from = start + step * 10;
            (from, from + 9)
        })
        .collect()
}

/// The last path segment, so a chip reads "Music" rather than a whole home directory.
fn leaf_of(path: &str) -> String {
    path.trim_end_matches('/')
        .rsplit('/')
        .next()
        .filter(|leaf| !leaf.is_empty())
        .unwrap_or(path)
        .to_string()
}

/// The folders the active source scans, which is what a folder chip can narrow to.
fn scan_roots(cx: &App) -> Vec<String> {
    store::SourcesModel::global(cx)
        .read(cx)
        .active()
        .and_then(|source| api::schema::spec_value(&source.settings, "directories"))
        .map(api::schema::decode_directories)
        .unwrap_or_default()
}

fn group_label_key(field: &str) -> &'static str {
    match field {
        "album" => "album",
        "artist" => "artist",
        "year" => "sort_field_year",
        _ => "library_group_none",
    }
}

fn density_label_key(density: Density) -> &'static str {
    match density {
        Density::Compact => "library_density_compact",
        Density::Comfortable => "library_density_comfortable",
    }
}

fn tile_label_key(size: TileSize) -> &'static str {
    match size {
        TileSize::Small => "library_tile_small",
        TileSize::Medium => "library_tile_medium",
        TileSize::Large => "library_tile_large",
    }
}

fn start(kind: JobKind, cx: &mut App) {
    JobsModel::global(cx).update(cx, |jobs, cx| jobs.start(kind, cx));
}

/// What a more-menu item does when picked.
type MenuRun = Rc<dyn Fn(&mut Window, &mut App)>;

/// One item of a phone's more-menu, doing what the desktop header's button does.
pub(crate) struct MenuAction {
    icon: &'static str,
    label: SharedString,
    disabled: bool,
    run: MenuRun,
}

impl MenuAction {
    pub(crate) fn new(
        icon: &'static str,
        label: SharedString,
        run: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            icon,
            label,
            disabled: false,
            run: Rc::new(run),
        }
    }

    pub(crate) fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

/// The last control of a phone's row: one touch target opening every action too rare to stand in the row.
fn phone_more(title: &str, actions: Vec<MenuAction>, cx: &App) -> Option<AnyElement> {
    if actions.is_empty() {
        return None;
    }
    let tip = t_with("more_actions_for", &[("name", title.to_string().into())]);
    let actions = Rc::new(actions);
    let button = components::phone::tool_button("library-more", icons::MORE, tip, cx)
        .dropdown_menu_with_anchor(Anchor::TopRight, move |mut menu, _, cx| {
            menu = menu.min_w(components::menus::TOUCH_MENU_WIDTH);
            for action in actions.iter() {
                let run = action.run.clone();
                menu = menu.item(
                    components::menus::entry(
                        action.label.clone(),
                        Some(icons::icon(action.icon)),
                        false,
                        cx,
                    )
                    .disabled(action.disabled)
                    .on_click(move |_, window, cx| run(window, cx)),
                );
            }
            menu
        });
    Some(button.into_any_element())
}

/// `AnyElement` has no builder tail; this keeps `chrome` reading as one expression.
trait Tap: Sized {
    fn tap(self, _: &mut Window) -> Self {
        self
    }
}

impl Tap for AnyElement {}

#[cfg(test)]
mod tests {
    use super::{decades, facet_tab_text, grouped, leaf_of};

    #[test]
    fn counts_group_with_a_narrow_space() {
        assert_eq!(grouped(4934), "4\u{202F}934");
        assert_eq!(grouped(10), "10");
        assert_eq!(grouped(1_234_567), "1\u{202F}234\u{202F}567");
    }

    #[test]
    fn a_tab_without_a_count_stays_bare() {
        assert_eq!(facet_tab_text("Tracks", None), "Tracks");
        assert_eq!(facet_tab_text("Tracks", Some(4934)), "Tracks 4\u{202F}934");
    }

    #[test]
    fn the_year_menu_offers_only_the_decades_the_library_spans() {
        assert_eq!(
            decades(Some((1983, 2004))),
            [(1980, 1989), (1990, 1999), (2000, 2009)]
        );
        assert!(decades(None).is_empty());
    }

    #[test]
    fn a_folder_chip_reads_as_its_last_segment() {
        assert_eq!(leaf_of("/home/someone/Music/"), "Music");
        assert_eq!(leaf_of("Music"), "Music");
    }
}
