//! The custom theme editor: the saved list, thirteen color rows, a preview card, save and delete.

use std::collections::{BTreeMap, HashMap};

use components::format::{t, t_with};
use components::{
    Callout, CalloutTone, ColorChanged, ColorField, FieldProblem, Panel, ThemePreview, icons, style,
};
use config::{CustomTheme, CustomThemeOp, SettingsEdit, UiEdit};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Selectable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AppContext as _, Context, Entity, IntoElement, ParentElement as _, Pixels, Render,
    SharedString, Styled, Subscription, Window, px, rems,
};
use link::Link;
use store::{ConfigModel, Notices, PlayerModel};

/// Narrower than this the saved themes sit over the form: the 13rem list, `gap_6` and a 600px form.
const SPLIT_MIN: Pixels = px(832.);
/// The form keeps its colors in two columns down to this width.
const PAIRED_MIN: Pixels = px(600.);

/// The thirteen palette tokens, in the order the editor lists them.
pub const VAR_KEYS: &[&str] = &[
    "bg",
    "raised",
    "surface",
    "text",
    "text-muted",
    "accent",
    "accent-soft",
    "accent-alt",
    "accent-deep",
    "highlight",
    "highlight-dark",
    "progress",
    "danger",
];

const DEFAULT_VARS: &[(&str, &str)] = &[
    ("bg", "#0f0f17"),
    ("raised", "#1a1a2a"),
    ("surface", "#282838"),
    ("text", "#e2e2f0"),
    ("text-muted", "#7878a0"),
    ("accent", "#5f8aff"),
    ("accent-soft", "#8faeff"),
    ("accent-alt", "#3a5fd9"),
    ("accent-deep", "#0a0a1a"),
    ("highlight", "#c77dff"),
    ("highlight-dark", "#9d4edd"),
    ("progress", "#5f8aff"),
    ("danger", "#ff6b6b"),
];

fn default_vars() -> HashMap<String, String> {
    DEFAULT_VARS
        .iter()
        .map(|(key, value)| (key.to_string(), value.to_string()))
        .collect()
}
/// `custom-<slug>`, with `-n` appended until the id is free.
fn theme_id(name: &str, taken: &HashMap<String, CustomTheme>) -> String {
    let slug: String = name
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let base = format!("custom-{}", slug.trim_matches('-'));
    if !taken.contains_key(&base) {
        return base;
    }
    (1u32..)
        .map(|n| format!("{base}-{n}"))
        .find(|candidate| !taken.contains_key(candidate))
        .unwrap_or(base)
}

pub struct ThemeEditor {
    selected: Option<String>,
    name: Entity<InputState>,
    author: Entity<InputState>,
    description: Entity<InputState>,
    seed: Entity<ColorField>,
    seed_dark: bool,
    live_preview: bool,
    rows: Vec<(&'static str, Entity<ColorField>)>,
    vars: HashMap<String, String>,
    // What was last loaded or saved; anything else on screen is an edit nobody has kept yet.
    baseline: (String, HashMap<String, String>),
    name_problem: Option<SharedString>,
    author_problem: Option<SharedString>,
    sharing: bool,
    publishing: bool,
    _subscriptions: Vec<Subscription>,
}

impl ThemeEditor {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let vars = default_vars();
        let name = cx.new(|cx| InputState::new(window, cx).placeholder(t("my_custom_theme")));
        let author = cx
            .new(|cx| InputState::new(window, cx).placeholder(t("theme_share_author_placeholder")));
        let description = cx.new(|cx| {
            InputState::new(window, cx).placeholder(t("theme_share_description_placeholder"))
        });
        let seed_hex = vars.get("accent").cloned().unwrap_or_default();
        let seed = cx.new(|cx| ColorField::new(t("theme_seed_color"), &seed_hex, window, cx));
        let mut subscriptions = vec![
            cx.observe(&ConfigModel::global(cx), |_, _, cx| cx.notify()),
            cx.observe(&PlayerModel::global(cx), |_, _, cx| cx.notify()),
            cx.on_release(|this, cx| {
                if this.live_preview {
                    let ui = ConfigModel::global(cx).read(cx).config().ui.clone();
                    ::theme::end_preview(&ui, None, cx);
                }
            }),
            cx.subscribe(&name, |this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) && this.name_problem.take().is_some() {
                    cx.notify();
                }
            }),
            cx.subscribe(&author, |this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) && this.author_problem.take().is_some() {
                    cx.notify();
                }
            }),
        ];
        let mut rows = Vec::new();
        for key in VAR_KEYS {
            let value = vars.get(*key).cloned().unwrap_or_default();
            let field = cx.new(|cx| ColorField::new(t(key), &value, window, cx));
            subscriptions.push(cx.subscribe_in(
                &field,
                window,
                move |this, _, event: &ColorChanged, window, cx| {
                    this.set_var(key, event.0.clone(), window, cx)
                },
            ));
            rows.push((*key, field));
        }
        Self {
            selected: None,
            name,
            author,
            description,
            seed,
            seed_dark: true,
            live_preview: false,
            rows,
            baseline: (String::new(), vars.clone()),
            name_problem: None,
            author_problem: None,
            sharing: false,
            publishing: false,
            vars,
            _subscriptions: subscriptions,
        }
    }

    /// Whether the editor holds edits the saved theme does not; the dot and the prompt ask this.
    pub(crate) fn dirty(&self, cx: &Context<Self>) -> bool {
        self.name.read(cx).value().trim() != self.baseline.0 || self.vars != self.baseline.1
    }

    /// Leaving a theme mid-edit asks first; saying yes is what actually swaps it.
    fn choose(&mut self, id: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        if !self.dirty(cx) {
            self.load(id, window, cx);
            return;
        }
        let editor = cx.entity().downgrade();
        components::dialogs::confirm(
            components::dialogs::ConfirmKind::Discard,
            t("theme_unsaved_title"),
            t("theme_unsaved_body"),
            move |window, cx| {
                let id = id.clone();
                if let Some(editor) = editor.upgrade() {
                    editor.update(cx, |this, cx| this.load(id, window, cx));
                }
            },
            window,
            cx,
        );
    }

    fn set_var(&mut self, key: &str, value: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.vars.get(key).is_some_and(|held| held == &value) {
            return;
        }
        self.vars.insert(key.to_string(), value);
        self.refresh_live_preview(window, cx);
        cx.notify();
    }

    fn apply_vars(
        &mut self,
        vars: HashMap<String, String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for (key, field) in &self.rows {
            let value = vars
                .get(*key)
                .cloned()
                .or_else(|| default_vars().get(*key).cloned())
                .unwrap_or_default();
            self.vars.insert(key.to_string(), value.clone());
            field.update(cx, |field, cx| field.set(&value, window, cx));
        }
        self.refresh_live_preview(window, cx);
        cx.notify();
    }

    fn refresh_live_preview(&self, window: &mut Window, cx: &mut Context<Self>) {
        if self.live_preview {
            ::theme::begin_preview(&self.vars, Some(window), cx);
        }
    }

    fn toggle_live_preview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.live_preview = !self.live_preview;
        if self.live_preview {
            ::theme::begin_preview(&self.vars, Some(window), cx);
        } else {
            let ui = ConfigModel::global(cx).read(cx).config().ui.clone();
            ::theme::end_preview(&ui, Some(window), cx);
        }
        cx.notify();
    }

    fn apply_preset(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(palette) = ::theme::palette(id) else {
            return;
        };
        let colors = ::theme::Colors::from(palette);
        self.seed_dark = colors.dark;
        self.seed
            .update(cx, |field, cx| field.set(&colors.accent, window, cx));
        self.apply_vars(colors.to_vars(), window, cx);
    }

    fn generate_from_seed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let raw = self.seed.read(cx).value().to_string();
        let Some(seed) = components::color_field::parse_color(&raw) else {
            return;
        };
        let colors = ::theme::palette_from_seed(seed, self.seed_dark);
        self.apply_vars(colors.to_vars(), window, cx);
    }

    fn generate_from_swatches(
        &mut self,
        swatches: store::Swatches,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let colors = ::theme::system_colors(Some(swatches), self.seed_dark);
        self.seed
            .update(cx, |field, cx| field.set(&colors.accent, window, cx));
        self.apply_vars(colors.to_vars(), window, cx);
    }

    fn generate_from_image(&self, window: &mut Window, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn_in(window, async move |this, cx| {
            let Some(paths) = store::picked(picked, cx).await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let extracted = cx
                .background_executor()
                .spawn(async move {
                    let bytes = std::fs::read(&path).ok()?;
                    store::palette::extract(&bytes)
                })
                .await;
            this.update_in(cx, |this, window, cx| match extracted {
                Some(swatches) => this.generate_from_swatches(swatches, window, cx),
                None => Notices::error(t("theme_image_failed"), cx),
            })
            .ok();
        })
        .detach();
    }

    fn reset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (name, vars) = self.baseline.clone();
        self.name
            .update(cx, |state, cx| state.set_value(name, window, cx));
        self.apply_vars(vars, window, cx);
    }

    fn load(&mut self, id: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let (name, vars) = match id.as_ref() {
            Some(id) => ConfigModel::global(cx)
                .read(cx)
                .config()
                .ui
                .custom_themes
                .get(id)
                .map(|theme| (theme.name.clone(), theme.vars.clone()))
                .unwrap_or_else(|| (String::new(), default_vars())),
            None => (String::new(), default_vars()),
        };
        self.selected = id;
        let input = self.name.clone();
        input.update(cx, |state, cx| state.set_value(name, window, cx));
        for (key, field) in &self.rows {
            let value = vars
                .get(*key)
                .cloned()
                .or_else(|| default_vars().get(*key).cloned())
                .unwrap_or_default();
            self.vars.insert(key.to_string(), value.clone());
            field.update(cx, |field, cx| field.set(&value, window, cx));
        }
        self.baseline = (
            self.name.read(cx).value().trim().to_string(),
            self.vars.clone(),
        );
        self.refresh_live_preview(window, cx);
        cx.notify();
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.name.read(cx).value().trim().to_string();
        let config = ConfigModel::global(cx);
        // Saving before the daemon's config arrived would be dropped, taking the edits with it.
        if name.is_empty() {
            self.name_problem = Some(t("theme_name_required"));
            self.name.update(cx, |state, cx| state.focus(window, cx));
            cx.notify();
            return;
        }
        if !config.read(cx).is_loaded() {
            return;
        }
        let vars = self.vars.clone();
        let id = self
            .selected
            .clone()
            .unwrap_or_else(|| theme_id(&name, &config.read(cx).config().ui.custom_themes));
        let saved = id.clone();
        ConfigModel::edit(
            cx,
            SettingsEdit::Ui(UiEdit::CustomThemes(CustomThemeOp::Put {
                name: saved,
                theme: CustomTheme { name, vars },
            })),
        );
        self.load(Some(id), window, cx);
    }

    /// What the selected theme is called, for the confirmation that names what goes.
    fn editing_name(&self, cx: &Context<Self>) -> SharedString {
        let Some(id) = self.selected.as_ref() else {
            return t("delete");
        };
        ConfigModel::global(cx)
            .read(cx)
            .config()
            .ui
            .custom_themes
            .get(id)
            .map(|theme| SharedString::from(theme.name.clone()))
            .unwrap_or_else(|| SharedString::from(id.clone()))
    }

    /// Reached only from the confirmation; deleting the theme in use puts the app back on the default.
    fn delete_confirmed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.selected.clone() else {
            return;
        };
        let in_use = ConfigModel::global(cx).read(cx).config().ui.theme == id;
        ConfigModel::edit(
            cx,
            SettingsEdit::Ui(UiEdit::CustomThemes(CustomThemeOp::Delete {
                name: id.clone(),
            })),
        );
        if in_use {
            ConfigModel::edit(cx, SettingsEdit::Ui(UiEdit::Theme("default".to_string())));
        }
        self.load(None, window, cx);
    }

    fn start_new(
        &mut self,
        name: String,
        vars: HashMap<String, String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.selected = None;
        self.name
            .update(cx, |state, cx| state.set_value(name, window, cx));
        for (key, field) in &self.rows {
            let value = vars
                .get(*key)
                .cloned()
                .or_else(|| default_vars().get(*key).cloned())
                .unwrap_or_default();
            self.vars.insert(key.to_string(), value.clone());
            field.update(cx, |field, cx| field.set(&value, window, cx));
        }
        self.baseline = (String::new(), default_vars());
        self.refresh_live_preview(window, cx);
        cx.notify();
    }

    fn duplicate(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.name.read(cx).value().trim().to_string();
        let copy = match name.is_empty() {
            true => t("my_custom_theme").to_string(),
            false => {
                components::format::t_with("theme_copy_of", &[("name", name.into())]).to_string()
            }
        };
        let vars = self.vars.clone();
        self.start_new(copy, vars, window, cx);
    }

    fn export(&self, cx: &mut Context<Self>) {
        let name = self.name.read(cx).value().trim().to_string();
        let theme = CustomTheme {
            name: name.clone(),
            vars: self.vars.clone(),
        };
        let Ok(text) = serde_json::to_string_pretty(&theme) else {
            return;
        };
        let home = std::env::var_os("HOME")
            .map(std::path::PathBuf::from)
            .unwrap_or_default();
        let file = format!(
            "{}.kopuz-theme.json",
            match name.is_empty() {
                true => "theme".to_string(),
                false => name.replace(['/', '\\', ':'], "_"),
            }
        );
        let chosen = cx.prompt_for_new_path(&home, Some(&file));
        cx.spawn(async move |_, cx| {
            let Some(path) = store::picked(chosen, cx).await else {
                return;
            };
            let written = std::fs::write(&path, text);
            cx.update(|cx| match written {
                Ok(()) => store::Notices::info(t("theme_exported"), cx),
                Err(error) => store::Notices::error(error.to_string(), cx),
            });
        })
        .detach();
    }

    fn import(&self, window: &mut Window, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn_in(window, async move |this, cx| {
            let Some(paths) = store::picked(picked, cx).await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let read = std::fs::read_to_string(&path)
                .map_err(|error| error.to_string())
                .and_then(|text| {
                    serde_json::from_str::<CustomTheme>(&text).map_err(|error| error.to_string())
                });
            this.update_in(cx, |this, window, cx| match read {
                Ok(theme) => this.start_new(theme.name, theme.vars, window, cx),
                Err(error) => store::Notices::error(
                    components::format::t_with("theme_import_failed", &[("error", error.into())]),
                    cx,
                ),
            })
            .ok();
        })
        .detach();
    }

    fn publish(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.publishing {
            return;
        }
        let name = self.name.read(cx).value().trim().to_string();
        if name.is_empty() {
            self.name_problem = Some(t("theme_name_required"));
            self.name.update(cx, |state, cx| state.focus(window, cx));
            cx.notify();
            return;
        }
        let author = self.author.read(cx).value().trim().to_string();
        if author.is_empty() {
            self.author_problem = Some(t("theme_share_author_required"));
            self.author.update(cx, |state, cx| state.focus(window, cx));
            cx.notify();
            return;
        }
        let description = self.description.read(cx).value().trim().to_string();
        let vars: BTreeMap<String, String> = self
            .vars
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        let submission = api::ThemeSubmission {
            name,
            author,
            description,
            vars,
        };
        self.publishing = true;
        cx.notify();
        let call = Link::global(cx)
            .call(move |api| async move { api.submit_community_theme(submission).await });
        cx.spawn(async move |this, cx| {
            let result = call.await;
            this.update(cx, |this, cx| {
                this.publishing = false;
                match result {
                    Ok(_) => {
                        this.sharing = false;
                        Notices::info(t("theme_share_published"), cx);
                    }
                    Err(error) => {
                        tracing::warn!(%error, "publishing community theme failed");
                        Notices::failed(&error, cx);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The worst ratio across text on background, text on raised, and muted text on background when under AA.
    fn low_contrast(&self) -> Option<f32> {
        let colors = ::theme::Colors::from_vars(&self.vars)?;
        let bg = components::color_field::parse_color(&colors.bg)?;
        let raised = components::color_field::parse_color(&colors.raised)?;
        let text = components::color_field::parse_color(&colors.text)?;
        let muted = components::color_field::parse_color(&colors.text_muted)?;
        let ratio = ::theme::contrast(text, bg)
            .min(::theme::contrast(text, raised))
            .min(::theme::contrast(muted, bg));
        (ratio < ::theme::AA).then_some(ratio)
    }

    fn saved_themes(&self, cx: &Context<Self>) -> Vec<(String, String)> {
        let mut themes: Vec<(String, String)> = ConfigModel::global(cx)
            .read(cx)
            .config()
            .ui
            .custom_themes
            .iter()
            .map(|(id, theme)| (id.clone(), theme.name.clone()))
            .collect();
        themes.sort_by(|left, right| left.1.cmp(&right.1));
        themes
    }
}

impl Render for ThemeEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let saved = self.saved_themes(cx);
        let selected = self.selected.clone();
        let danger = cx.theme().danger;
        let dirty = self.dirty(cx);
        let room = components::measure::width("theme-editor-width", window, cx);
        let viewport = window.viewport_size().width;
        let phone = ::theme::mobile::is_compact(cx);
        let compact = phone || room.below_or(SPLIT_MIN, viewport < px(1100.), cx);
        let paired = !phone && !room.below_or(PAIRED_MIN, viewport < px(1100.), cx);
        let contrast_low = self.low_contrast();
        let name_problem = self.name_problem.clone();
        let cover_swatches = PlayerModel::global(cx)
            .read(cx)
            .track()
            .and_then(|track| track.artwork.clone())
            .and_then(|artwork| store::palette::of(&artwork, window, cx));
        let editor = cx.entity().downgrade();
        let seed_dark = self.seed_dark;
        let live_preview = self.live_preview;
        // The original laid the thirteen colors out in a two-column grid; GPUI has no grid.
        let columns = |parity: usize| {
            self.rows
                .iter()
                .enumerate()
                .filter(move |(index, _)| index % 2 == parity)
                .map(|(_, (_, field))| field.clone())
        };
        h_flex()
            .relative()
            .w_full()
            .gap_6()
            .items_start()
            .when(compact, |editor| editor.flex_col().items_stretch())
            .child(room.probe())
            .child(
                v_flex()
                    .w(rems(13.))
                    .flex_none()
                    .when(compact, |list| list.w_full().max_w(rems(20.)))
                    .gap_2()
                    .child(
                        Button::new("new-theme")
                            .custom(style::soft_button(cx.theme().foreground, cx))
                            .w_full()
                            .justify_start()
                            .icon(icons::icon(icons::PLUS))
                            .label(t("new_theme"))
                            .on_click(
                                cx.listener(|this, _, window, cx| this.choose(None, window, cx)),
                            ),
                    )
                    .child(v_flex().w_full().gap_1().children(saved.into_iter().map(
                        |(id, name)| {
                            let chosen = selected.as_deref() == Some(id.as_str());
                            let target = id.clone();
                            Button::new(SharedString::from(format!("theme-{id}")))
                                .custom(style::pick_button(chosen, cx))
                                .w_full()
                                .justify_start()
                                .label(SharedString::from(name))
                                .selected(chosen)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.choose(Some(target.clone()), window, cx)
                                }))
                        },
                    ))),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_5()
                    .when(compact, |form| form.flex_none().w_full())
                    .child(
                        Panel::new(t("theme_name")).dirty(dirty).child(
                            v_flex()
                                .w_full()
                                .gap_1()
                                .child(Input::new(&self.name))
                                .children(name_problem.map(FieldProblem::new)),
                        ),
                    )
                    .child(
                        Panel::new(t("theme_quick_start")).child(
                            v_flex()
                                .w_full()
                                .gap_3()
                                .child(
                                    h_flex()
                                        .flex_wrap()
                                        .gap_3()
                                        .items_center()
                                        .child(
                                            gpui_kit::div()
                                                .flex_1()
                                                .min_w(rems(14.))
                                                .child(self.seed.clone()),
                                        )
                                        .child(
                                            h_flex()
                                                .gap_1()
                                                .child(
                                                    Button::new("theme-seed-dark")
                                                        .custom(style::pick_button(seed_dark, cx))
                                                        .label(t("theme_group_dark"))
                                                        .selected(seed_dark)
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            this.seed_dark = true;
                                                            cx.notify();
                                                        })),
                                                )
                                                .child(
                                                    Button::new("theme-seed-light")
                                                        .custom(style::pick_button(!seed_dark, cx))
                                                        .label(t("theme_group_light"))
                                                        .selected(!seed_dark)
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            this.seed_dark = false;
                                                            cx.notify();
                                                        })),
                                                ),
                                        )
                                        .child(
                                            Button::new("theme-generate-seed")
                                                .custom(style::soft_button(
                                                    cx.theme().foreground,
                                                    cx,
                                                ))
                                                .label(t("theme_generate"))
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.generate_from_seed(window, cx)
                                                })),
                                        ),
                                )
                                .child(
                                    h_flex()
                                        .flex_wrap()
                                        .gap_2()
                                        .child(
                                            Button::new("theme-from-preset")
                                                .custom(style::soft_button(
                                                    cx.theme().foreground,
                                                    cx,
                                                ))
                                                .icon(icons::icon(icons::CHEVRON_DOWN))
                                                .label(t("theme_from_preset"))
                                                .dropdown_menu(move |mut menu, _, _| {
                                                    for palette in ::theme::BUILT_IN {
                                                        let id = palette.name;
                                                        let editor = editor.clone();
                                                        menu = menu.item(
                                                            PopupMenuItem::new(super::theme_label(
                                                                id,
                                                            ))
                                                            .on_click(move |_, window, cx| {
                                                                if let Some(editor) =
                                                                    editor.upgrade()
                                                                {
                                                                    editor.update(
                                                                        cx,
                                                                        |this, cx| {
                                                                            this.apply_preset(
                                                                                id, window, cx,
                                                                            )
                                                                        },
                                                                    );
                                                                }
                                                            }),
                                                        );
                                                    }
                                                    menu
                                                }),
                                        )
                                        .child(
                                            Button::new("theme-from-image")
                                                .custom(style::soft_button(
                                                    cx.theme().foreground,
                                                    cx,
                                                ))
                                                .icon(icons::icon(icons::IMPORT))
                                                .label(t("theme_from_image"))
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.generate_from_image(window, cx)
                                                })),
                                        )
                                        .child(
                                            Button::new("theme-from-cover")
                                                .custom(style::soft_button(
                                                    cx.theme().foreground,
                                                    cx,
                                                ))
                                                .icon(icons::icon(icons::DISC))
                                                .label(t("theme_from_cover"))
                                                .disabled(cover_swatches.is_none())
                                                .on_click(cx.listener(
                                                    move |this, _, window, cx| {
                                                        if let Some(swatches) = cover_swatches {
                                                            this.generate_from_swatches(
                                                                swatches, window, cx,
                                                            );
                                                        }
                                                    },
                                                )),
                                        ),
                                ),
                        ),
                    )
                    .child(Panel::new(t("colors")).dirty(dirty).child(if paired {
                        h_flex()
                            .w_full()
                            .gap_10()
                            .items_start()
                            .child(v_flex().flex_1().min_w_0().gap_3().children(columns(0)))
                            .child(v_flex().flex_1().min_w_0().gap_3().children(columns(1)))
                    } else {
                        v_flex()
                            .w_full()
                            .gap_3()
                            .children(self.rows.iter().map(|(_, field)| field.clone()))
                    }))
                    .child(
                        Panel::new(t("preview")).dirty(dirty).child(
                            v_flex()
                                .w_full()
                                .gap_2()
                                .child(ThemePreview::new(self.vars.clone()))
                                .child(
                                    h_flex().justify_end().child(
                                        Button::new("theme-live-preview")
                                            .custom(style::pick_button(live_preview, cx))
                                            .label(t("theme_live_preview"))
                                            .selected(live_preview)
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.toggle_live_preview(window, cx)
                                            })),
                                    ),
                                )
                                .children(contrast_low.map(|ratio| {
                                    Callout::new(t_with(
                                        "theme_contrast_low",
                                        &[("ratio", format!("{ratio:.1}").into())],
                                    ))
                                    .tone(CalloutTone::Warning)
                                })),
                        ),
                    )
                    .child(
                        h_flex()
                            .flex_wrap()
                            .gap_3()
                            .child(
                                Button::new("save-theme")
                                    .primary()
                                    .label(t("save_theme"))
                                    .on_click(
                                        cx.listener(|this, _, window, cx| this.save(window, cx)),
                                    ),
                            )
                            .when(dirty, |actions| {
                                actions.child(
                                    Button::new("reset-theme")
                                        .custom(style::soft_button(cx.theme().foreground, cx))
                                        .icon(icons::icon(icons::REFRESH))
                                        .label(t("theme_reset"))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.reset(window, cx)
                                        })),
                                )
                            })
                            .child(
                                Button::new("duplicate-theme")
                                    .custom(style::soft_button(cx.theme().foreground, cx))
                                    .label(t("duplicate"))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.duplicate(window, cx)
                                    })),
                            )
                            .child(
                                Button::new("export-theme")
                                    .custom(style::soft_button(cx.theme().foreground, cx))
                                    .icon(icons::icon(icons::EXPORT))
                                    .label(t("export"))
                                    .on_click(cx.listener(|this, _, _, cx| this.export(cx))),
                            )
                            .child(
                                Button::new("import-theme")
                                    .custom(style::soft_button(cx.theme().foreground, cx))
                                    .icon(icons::icon(icons::IMPORT))
                                    .label(t("import"))
                                    .on_click(
                                        cx.listener(|this, _, window, cx| this.import(window, cx)),
                                    ),
                            )
                            .child(
                                Button::new("share-theme-marketplace")
                                    .custom(style::soft_button(cx.theme().foreground, cx))
                                    .icon(icons::icon(icons::SHARE))
                                    .label(t("theme_share_marketplace"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.sharing = !this.sharing;
                                        cx.notify();
                                    })),
                            )
                            .when(self.selected.is_some(), |actions| {
                                actions.child(
                                    Button::new("delete-theme")
                                        .custom(style::tint_button(danger, cx))
                                        .icon(icons::icon(icons::TRASH))
                                        .label(t("delete"))
                                        // Deleting the theme in use also resets you to default.
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            let name = this.editing_name(cx);
                                            let in_use =
                                                this.selected.as_deref().is_some_and(|id| {
                                                    ConfigModel::global(cx)
                                                        .read(cx)
                                                        .config()
                                                        .ui
                                                        .theme
                                                        == id
                                                });
                                            let body = t_with(
                                                match in_use {
                                                    true => "theme_delete_in_use_body",
                                                    false => "theme_delete_body",
                                                },
                                                &[("name", name.to_string().into())],
                                            );
                                            let entity = cx.entity();
                                            components::dialogs::confirm(
                                                components::dialogs::ConfirmKind::Delete,
                                                t("delete"),
                                                body,
                                                move |window, cx| {
                                                    entity.update(cx, |this, cx| {
                                                        this.delete_confirmed(window, cx)
                                                    });
                                                },
                                                window,
                                                cx,
                                            );
                                        })),
                                )
                            }),
                    )
                    .when(self.sharing, |form| {
                        let author_problem = self.author_problem.clone();
                        form.child(
                            Panel::new(t("theme_share_marketplace")).child(
                                v_flex()
                                    .w_full()
                                    .gap_3()
                                    .child(
                                        v_flex()
                                            .w_full()
                                            .gap_1()
                                            .child(
                                                gpui_kit::div()
                                                    .text_xs()
                                                    .text_color(style::slate_400(cx))
                                                    .child(t("theme_share_author")),
                                            )
                                            .child(Input::new(&self.author))
                                            .children(author_problem.map(FieldProblem::new)),
                                    )
                                    .child(
                                        v_flex()
                                            .w_full()
                                            .gap_1()
                                            .child(
                                                gpui_kit::div()
                                                    .text_xs()
                                                    .text_color(style::slate_400(cx))
                                                    .child(t("theme_share_description")),
                                            )
                                            .child(Input::new(&self.description)),
                                    )
                                    .child(
                                        h_flex()
                                            .gap_2()
                                            .child(
                                                Button::new("publish-theme-submit")
                                                    .primary()
                                                    .loading(self.publishing)
                                                    .disabled(self.publishing)
                                                    .label(t("theme_share_publish"))
                                                    .on_click(cx.listener(
                                                        |this, _, window, cx| {
                                                            this.publish(window, cx)
                                                        },
                                                    )),
                                            )
                                            .child(
                                                Button::new("publish-theme-cancel")
                                                    .custom(style::soft_button(
                                                        cx.theme().foreground,
                                                        cx,
                                                    ))
                                                    .disabled(self.publishing)
                                                    .label(t("cancel"))
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.sharing = false;
                                                        cx.notify();
                                                    })),
                                            ),
                                    ),
                            ),
                        )
                    }),
            )
    }
}
