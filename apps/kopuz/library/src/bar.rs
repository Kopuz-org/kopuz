//! The chrome over the listing: the facet switch, the filter bar and the selection pill.

use std::rc::Rc;

use api::{AlbumPresentation, FavoritesSyncMode, JobKind, SourceCapabilities, TrackFilter};
use commands::Command;
use components::format::{t, t_with};
use components::{
    FilterBar, FilterChip, FilterEntry, IconButton, PageHeader, ProgressBar, Segment, Segmented,
    SortControl, SyncStatus, icons, style,
};
use config::{SortCriterion, SortDirection};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Anchor, AnyElement, App, Context, FontWeight, IntoElement, ParentElement as _, SharedString,
    Styled as _, Window, div,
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
        // Favorites is one facet, so there is nothing to switch between.
        let switch = (!self.standalone()).then(|| self.facet_switch(cx));
        let filter_bar = self.filter_bar(cx);
        let capabilities = SourcesModel::global(cx).read(cx).capabilities();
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
            return self.phone_chrome(count, &capabilities, status, switch, filter_bar, cx);
        }
        let controls = self.controls(cx);
        let stats = self.stat_cards(cx);
        let mut header = PageHeader::new(self.title())
            .count(self.count_label(count, cx))
            .flush()
            .when(self.is_activity(), |header| {
                header.subtitle(t("most_played_tracks"))
            })
            .action(controls);
        for button in self.header_buttons(&capabilities, cx) {
            header = header.action(button);
        }
        v_flex()
            .w_full()
            .flex_shrink_0()
            .gap_4()
            .pb_4()
            .child(header)
            .children(self.listening.clone())
            .children(stats)
            .children(sync)
            .children(playlist_sync)
            .children(refreshing)
            .children(switch)
            .child(filter_bar)
            .into_any_element()
            .tap(window)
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

    /// Tracks, Albums, Artists, Playlists: the same listing, presented four ways.
    fn facet_switch(&self, cx: &mut Context<Self>) -> AnyElement {
        let active = self.filters().facet;
        let page = cx.entity().downgrade();
        let compact = components::phone::is_compact(cx);
        let glyphs = !compact;
        div()
            .flex()
            .map(|row| match compact {
                true => row.w_full(),
                false => row.self_start(),
            })
            .child(
                Segmented::new("library-facet")
                    .fill(compact)
                    .segments(Facet::ALL.iter().map(move |facet| {
                        let segment = Segment::new(facet.name());
                        let segment = match glyphs {
                            true => segment.icon(facet.icon()),
                            false => segment,
                        };
                        segment.label(t(facet.label_key()))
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
        for chip in Chip::ALL
            .iter()
            .copied()
            .filter(|chip| filters.applies(*chip))
            .filter(|chip| !(liked && *chip == Chip::Favorites))
        {
            bar = bar.chip(self.chip(chip, &filters, cx));
        }
        bar.into_any_element()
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

    /// The facet's own knobs: how it is drawn, how it is ordered, and what it groups by.
    fn controls(&self, cx: &mut Context<Self>) -> AnyElement {
        let facet = self.filters().facet;
        h_flex()
            .gap_2()
            .items_center()
            .flex_wrap()
            .when(facet == Facet::Tracks, |row| {
                row.child(self.group_control(cx))
                    .child(self.density_control(cx))
                    .child(self.columns_control(cx))
            })
            .when(facet != Facet::Tracks, |row| {
                row.child(self.view_control(cx))
                    .child(self.tile_control(cx))
                    .child(self.grid_sort_control(cx))
            })
            .into_any_element()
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

    /// Tracks, albums, artists and playlists held, the four cards over the Dioxus library.
    fn stat_cards(&self, cx: &App) -> Option<AnyElement> {
        if self.standalone() {
            return None;
        }
        let counts = self.counts.read(cx).value().copied()?;
        let playlists = store::PlaylistsModel::global(cx).read(cx);
        let playlists = playlists
            .is_loaded()
            .then(|| playlists.playlists().len() as u32);
        let cards = [
            ("tracks", icons::MUSIC, counts.tracks),
            ("albums", icons::DISC, counts.albums),
            ("artists", icons::MIC, counts.artists),
            ("playlists", icons::LIST, playlists),
        ];
        let cards = cards
            .into_iter()
            .filter_map(|(key, icon, value)| value.map(|value| stat_card(key, icon, value, cx)));
        Some(h_flex().w_full().gap_3().children(cards).into_any_element())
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
            .when(self.is_activity(), |header| {
                header.subtitle(t("most_played_tracks"))
            })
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
    fn phone_actions(&self, capabilities: &SourceCapabilities, cx: &App) -> Vec<MenuAction> {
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
        SortControl::new("library-track-sort", criteria)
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
        .dropdown_menu(move |mut menu, _, _| {
            for field in [None, Some("album"), Some("artist"), Some("year")] {
                let page = page.clone();
                let checked = held.as_deref() == field;
                let name = match field {
                    Some(field) => t(group_label_key(field)),
                    None => t("library_group_none"),
                };
                menu = menu.item(PopupMenuItem::new(name).checked(checked).on_click(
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
        })
        .into_any_element()
    }

    fn density_control(&self, cx: &mut Context<Self>) -> AnyElement {
        let held = self.density();
        let page = cx.entity().downgrade();
        self.quiet(
            "library-density",
            icons::GRID,
            t(density_label_key(held)),
            cx,
        )
        .dropdown_menu(move |mut menu, _, _| {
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
        })
        .into_any_element()
    }

    /// Which columns the table draws; the same menu the header's right-click opens.
    fn columns_control(&self, cx: &mut Context<Self>) -> AnyElement {
        let page = cx.entity().downgrade();
        let held = self.columns().to_vec();
        self.quiet("library-columns", icons::LIST, t("library_columns"), cx)
            .dropdown_menu(move |menu, window, cx| {
                crate::tracks::columns_menu(page.clone(), &held, menu, window, cx)
            })
            .into_any_element()
    }

    fn view_control(&self, cx: &mut Context<Self>) -> AnyElement {
        let page = cx.entity().downgrade();
        components::view_toggle(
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
        )
        .into_any_element()
    }

    fn tile_control(&self, cx: &mut Context<Self>) -> AnyElement {
        let held = self.tile;
        let page = cx.entity().downgrade();
        self.quiet("library-tile", icons::EXPAND, t(tile_label_key(held)), cx)
            .dropdown_menu(move |mut menu, _, _| {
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
            })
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
        Some(
            commands::selection_bar(
                "library-selection",
                count,
                target,
                move |command, _, window, cx| {
                    run.update(cx, |this, cx| this.run_on_selection(command, window, cx))
                        .ok();
                },
                cx,
            )
            .on_cancel(move |_, cx| {
                cancel
                    .update(cx, |this, cx| {
                        this.selection.clear();
                        cx.notify();
                    })
                    .ok();
            })
            .into_any_element(),
        )
    }

    /// What the pill's labels describe; under select-all the keys are fetched when a verb is pressed.
    fn pill_target(&self) -> Target {
        if let Some(target) = self.picked_target() {
            return target;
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
        if let Some(target) = self.picked_target() {
            command.perform(target, window, cx);
            self.selection.clear();
            cx.notify();
            return;
        }
        let label = t("library_whole_selection");
        let resolve = self.resolve_selection(cx);
        self._resolve = Some(cx.spawn_in(window, async move |this, cx| {
            let keys = match resolve.await {
                Ok(keys) => keys,
                // Said out loud, or the verb pressed would just do nothing.
                Err(error) => {
                    tracing::warn!(%error, "could not resolve the selection");
                    this.update(cx, |_, cx| store::Notices::failed(&error, cx))
                        .ok();
                    return;
                }
            };
            if keys.is_empty() {
                return;
            }
            this.update_in(cx, |this, window, cx| {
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

fn stat_card(key: &'static str, icon: &'static str, value: u32, cx: &App) -> AnyElement {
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
                        .child(t(key)),
                )
                .child(
                    div()
                        .text_xl()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(value.to_string()),
                ),
        )
        .into_any_element()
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
    use super::{decades, leaf_of};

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
