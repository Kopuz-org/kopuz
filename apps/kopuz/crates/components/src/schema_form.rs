//! Renders the daemon's own `FieldSpec` forms: source options, integrations, artwork providers, the downloader.

use std::collections::HashMap;
use std::rc::Rc;

use api::schema::{FieldKind, FieldSpec, FieldValue, Problem};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Sizable as _, v_flex};
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, EventEmitter, Focusable as _, IntoElement,
    ParentElement as _, Render, SharedString, Styled, Subscription, Window, div,
};

use crate::fields::{ComboChoice, FieldFrame, PathField, RadioGroup, SecretInput};
use crate::folders::{FolderList, pick_folders};
use crate::format::{t, text};
use crate::settings::{Choice, SettingRow, Toggle};
use crate::states::FieldProblem;
use crate::style;

/// One field was answered; the owner sends it to whichever `set_*_settings` call it belongs to.
#[derive(Debug, Clone)]
pub struct FieldChanged(pub FieldValue);

/// A box was typed in, ahead of the answer it gives once left; what was said about its old text no longer holds.
#[derive(Debug, Clone)]
pub struct FieldTyped;

/// A form over daemon-supplied fields; a text box answers when it blurs or Enter is pressed, never per keystroke.
pub struct SchemaForm {
    specs: Vec<FieldSpec>,
    values: HashMap<String, String>,
    inputs: HashMap<String, Held>,
    // Kept boxes whose daemon value moved; they take it at the next render unless focused.
    moved: Vec<String>,
    problems: Vec<Problem>,
    locked: Vec<String>,
    // Secret keys the daemon already holds a value for, since a secret never comes back to prefill.
    saved: Vec<String>,
    // What the fields sit under in Settings, whose search then reaches them; none anywhere else.
    headings: Vec<SharedString>,
}

/// A text box and what it was built for, so a respec that leaves its field alone keeps the box, its caret and its typing.
struct Held {
    state: Entity<InputState>,
    kind: FieldKind,
    placeholder: Option<api::schema::Text>,
    _subscription: Subscription,
}

impl Held {
    fn fits(&self, spec: &FieldSpec) -> bool {
        self.kind == spec.kind && self.placeholder == spec.placeholder
    }
}

impl EventEmitter<FieldChanged> for SchemaForm {}

impl EventEmitter<FieldTyped> for SchemaForm {}

/// Whether a field is typed into, which is what gets a box.
fn typed(spec: &FieldSpec) -> bool {
    matches!(
        spec.kind,
        FieldKind::Text
            | FieldKind::Secret
            | FieldKind::Url
            | FieldKind::Directory
            | FieldKind::Choice { custom: true, .. }
    )
}

impl SchemaForm {
    /// A form with no fields yet, for specs that arrive later through [`SchemaForm::set_specs`].
    pub fn empty() -> Self {
        Self {
            specs: Vec::new(),
            values: HashMap::new(),
            inputs: HashMap::new(),
            moved: Vec::new(),
            problems: Vec::new(),
            locked: Vec::new(),
            saved: Vec::new(),
            headings: Vec::new(),
        }
    }

    pub fn new(specs: Vec<FieldSpec>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut form = Self::empty();
        form.set_specs(specs, cx);
        form.build_inputs(window, cx);
        form
    }

    /// The fields as the daemon last described them.
    pub fn specs(&self) -> &[FieldSpec] {
        &self.specs
    }

    /// Take the daemon's fields and values; a box whose field kept its shape survives with its focus and typing.
    pub fn set_specs(&mut self, specs: Vec<FieldSpec>, cx: &mut Context<Self>) {
        self.values = specs
            .iter()
            .map(|spec| (spec.key.clone(), spec.value.clone().unwrap_or_default()))
            .collect();
        self.inputs.retain(|key, held| {
            specs
                .iter()
                .any(|spec| spec.key == *key && typed(spec) && held.fits(spec))
        });
        self.moved = specs
            .iter()
            .filter(|spec| !matches!(spec.kind, FieldKind::Secret))
            .filter(|spec| {
                self.inputs.get(&spec.key).is_some_and(|held| {
                    held.state.read(cx).value().as_ref()
                        != spec.value.as_deref().unwrap_or_default()
                })
            })
            .map(|spec| spec.key.clone())
            .collect();
        self.specs = specs;
        cx.notify();
    }

    /// Make the boxes the fields need, which takes a window; render calls it, so a windowless respec is enough.
    fn build_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for key in std::mem::take(&mut self.moved) {
            let (Some(held), Some(value)) = (self.inputs.get(&key), self.values.get(&key)) else {
                continue;
            };
            let state = held.state.clone();
            if !state.read(cx).focus_handle(cx).is_focused(window) {
                let value = value.clone();
                state.update(cx, |state, cx| state.set_value(value, window, cx));
            }
        }
        for spec in &self.specs {
            if !typed(spec) || self.inputs.contains_key(&spec.key) {
                continue;
            }
            let key = spec.key.clone();
            let initial = spec.value.clone().unwrap_or_default();
            let placeholder = spec.placeholder.as_ref().map(text).unwrap_or_default();
            let secret = matches!(spec.kind, FieldKind::Secret);
            let state = cx.new(|cx| {
                let state = InputState::new(window, cx)
                    .placeholder(placeholder)
                    .masked(secret);
                // A secret is write-only, so its stored value never comes back to prefill.
                match secret {
                    true => state,
                    false => state.default_value(initial),
                }
            });
            let subscription =
                cx.subscribe(
                    &state,
                    move |this, state, event: &InputEvent, cx| match event {
                        InputEvent::Change => this.typed(&key, cx),
                        InputEvent::Blur | InputEvent::PressEnter { .. } => {
                            let value = state.read(cx).value().to_string();
                            this.answer(&key, value, cx);
                        }
                        InputEvent::Focus => {}
                    },
                );
            self.inputs.insert(
                spec.key.clone(),
                Held {
                    state,
                    kind: spec.kind.clone(),
                    placeholder: spec.placeholder.clone(),
                    _subscription: subscription,
                },
            );
        }
    }

    /// Bring the form up to what the daemon last said: rebuilt only when its fields change, so a refetch never swaps an input out from under the caret.
    pub fn sync(
        &mut self,
        specs: Vec<FieldSpec>,
        locked: Vec<String>,
        secrets_held: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A secret never comes back, so the caller says whether any is stored.
        let saved = match secrets_held {
            true => specs
                .iter()
                .filter(|field| matches!(field.kind, FieldKind::Secret))
                .map(|field| field.key.clone())
                .collect(),
            false => Vec::new(),
        };
        if self.specs != specs {
            self.set_specs(specs, cx);
            self.build_inputs(window, cx);
        }
        self.set_locked(locked, cx);
        self.set_saved(saved, cx);
    }

    pub fn set_problems(&mut self, problems: Vec<Problem>, cx: &mut Context<Self>) {
        self.problems = problems;
        cx.notify();
    }

    /// Secret keys the daemon already holds, so a blank box reads as "kept" rather than "unset".
    pub fn set_saved(&mut self, saved: Vec<String>, cx: &mut Context<Self>) {
        if self.saved == saved {
            return;
        }
        self.saved = saved;
        cx.notify();
    }

    /// Keys a managed settings file pins; their controls render disabled.
    pub fn set_locked(&mut self, locked: Vec<String>, cx: &mut Context<Self>) {
        self.locked = locked;
        cx.notify();
    }

    pub fn values(&self) -> Vec<FieldValue> {
        self.values
            .iter()
            .map(|(key, value)| FieldValue::new(key.clone(), value.clone()))
            .collect()
    }

    /// Take what is typed in every box as answered, as leaving it would; a button press does not blur it.
    pub fn commit_typed(&mut self, cx: &mut Context<Self>) {
        let typed: Vec<(String, String)> = self
            .inputs
            .iter()
            .map(|(key, held)| (key.clone(), held.state.read(cx).value().to_string()))
            .collect();
        self.values.extend(typed);
    }

    pub fn value(&self, key: &str) -> Option<&str> {
        self.values.get(key).map(String::as_str)
    }

    /// Clear a secret input once `submitted` is saved, so plaintext does not linger; anything typed since stays.
    pub fn clear_secret(
        &mut self,
        key: &str,
        submitted: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(input) = self.inputs.get(key) else {
            return;
        };
        if !matches!(input.kind, FieldKind::Secret) {
            return;
        }
        if input.state.read(cx).value().as_ref() == submitted {
            input
                .state
                .update(cx, |state, cx| state.set_value(String::new(), window, cx));
            self.values.insert(key.to_string(), String::new());
        }
        if !self.saved.iter().any(|saved| saved == key) {
            self.saved.push(key.to_string());
        }
        cx.notify();
    }

    /// The daemon refused the answer to `key`: show what it last said it holds again.
    pub fn revert(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(spec) = self.specs.iter().find(|spec| spec.key == key) else {
            return;
        };
        let held = spec.value.clone().unwrap_or_default();
        if let Some(input) = self.inputs.get(key) {
            input
                .state
                .update(cx, |state, cx| state.set_value(held.clone(), window, cx));
        }
        self.values.insert(key.to_string(), held);
        cx.notify();
    }

    fn typed(&mut self, key: &str, cx: &mut Context<Self>) {
        self.problems
            .retain(|problem| problem.field.as_deref() != Some(key));
        cx.notify();
        cx.emit(FieldTyped);
    }

    fn answer(&mut self, key: &str, value: String, cx: &mut Context<Self>) {
        if self.values.get(key).is_some_and(|held| held == &value) {
            return;
        }
        self.values.insert(key.to_string(), value.clone());
        cx.notify();
        cx.emit(FieldChanged(FieldValue::new(key.to_string(), value)));
    }

    fn is_locked(&self, spec: &FieldSpec) -> bool {
        spec.config_key
            .as_ref()
            .is_some_and(|key| self.locked.iter().any(|locked| locked == key))
    }

    /// `show_when` hides a field until another field holds the value it names.
    fn is_visible(&self, spec: &FieldSpec) -> bool {
        spec.show_when.as_ref().is_none_or(|condition| {
            self.values
                .get(&condition.key)
                .is_some_and(|value| value == &condition.value)
        })
    }

    /// Follow the Settings search, which finds every field by one of `headings` and each by its own text.
    pub fn follow_search(&mut self, headings: Vec<SharedString>) {
        self.headings = headings;
    }

    /// Whether the search leaves any field to draw.
    pub fn is_found(&self, cx: &App) -> bool {
        self.specs
            .iter()
            .any(|spec| self.is_visible(spec) && self.finds(spec, cx))
    }

    fn finds(&self, spec: &FieldSpec, cx: &App) -> bool {
        if self.headings.is_empty() {
            return true;
        }
        let mut lines = self.headings.clone();
        lines.push(text(&spec.label));
        lines.extend(spec.section.iter().chain(&spec.help).map(text));
        crate::settings::finds(&lines, cx)
    }

    fn problem_for(&self, key: &str) -> Option<SharedString> {
        self.problems
            .iter()
            .find(|problem| problem.field.as_deref() == Some(key))
            .map(|problem| text(&problem.label))
    }

    /// The control for one field, wired to answer through the form.
    fn control(
        &self,
        spec: &FieldSpec,
        value: &str,
        locked: bool,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let key = spec.key.clone();
        let form = cx.entity().downgrade();
        let answer = {
            let (form, key) = (form.clone(), key.clone());
            Rc::new(move |value: String, cx: &mut App| {
                form.update(cx, |form, cx| form.answer(&key, value, cx))
                    .ok();
            })
        };
        Some(match &spec.kind {
            FieldKind::Note => return None,
            FieldKind::Toggle => return None,
            FieldKind::Directory => {
                let field = PathField::new(format!("browse-{key}"), value.to_string())
                    .locked(locked)
                    .on_change(move |path, cx| answer(path, cx));
                match self.inputs.get(&key) {
                    Some(held) => field.input(&held.state),
                    None => field,
                }
                .into_any_element()
            }
            FieldKind::Directories => self.folders(&key, value, locked, cx),
            FieldKind::Radio { options } => options
                .iter()
                .fold(RadioGroup::new(key.clone(), value), |group, option| {
                    group.option(option.value.clone(), text(&option.label))
                })
                .locked(locked)
                .on_change(move |value, _, cx| answer(value.to_string(), cx))
                .into_any_element(),
            FieldKind::Choice { options, custom } => {
                let combo = options
                    .iter()
                    .fold(ComboChoice::new(key.clone(), value), |combo, option| {
                        combo.option(option.value.clone(), text(&option.label))
                    })
                    .locked(locked)
                    .on_pick({
                        let answer = answer.clone();
                        move |value, _, cx| answer(value.to_string(), cx)
                    });
                match self.inputs.get(&key).filter(|_| *custom) {
                    Some(held) => combo.custom(held.state.clone()).on_custom({
                        let input = held.state.clone();
                        move |window, cx| {
                            input.update(cx, |state, cx| state.set_value("", window, cx));
                            input.update(cx, |state, cx| state.focus(window, cx));
                            answer(String::new(), cx);
                        }
                    }),
                    None => combo,
                }
                .into_any_element()
            }
            FieldKind::Text | FieldKind::Url => match self.inputs.get(&key) {
                Some(held) => Input::new(&held.state).disabled(locked).into_any_element(),
                None => div().into_any_element(),
            },
            FieldKind::Secret => match self.inputs.get(&key) {
                Some(held) => SecretInput::new(&held.state)
                    .saved(self.saved.iter().any(|saved| saved == &key))
                    .locked(locked)
                    .into_any_element(),
                None => div().into_any_element(),
            },
        })
    }

    fn field(&self, spec: &FieldSpec, cx: &mut Context<Self>) -> AnyElement {
        let locked = self.is_locked(spec);
        let value = self.values.get(&spec.key).cloned().unwrap_or_default();
        let cause = spec
            .config_key
            .as_deref()
            .filter(|_| locked)
            .and_then(|key| crate::settings::lock_cause(key, cx));
        if matches!(spec.kind, FieldKind::Toggle) {
            return self.toggle_row(spec, &value, locked, cause, cx);
        }
        // A fixed list sits beside its label, as every enumerated setting does.
        if let FieldKind::Choice {
            options,
            custom: false,
        } = &spec.kind
        {
            return self.choice_row(spec, options, &value, locked, cause, cx);
        }
        let control = self.control(spec, &value, locked, cx);
        let mut help = spec.help.as_ref().map(text);
        let link = help
            .as_ref()
            .and_then(|value| value.rsplit_once(' '))
            .and_then(|(description, url)| {
                matches!(
                    url,
                    "https://developer.spotify.com/dashboard"
                        | "https://developer.spotify.com/dashboard/soloist"
                )
                .then(|| (SharedString::from(description.to_owned()), url.to_owned()))
            })
            .map(|(description, url)| {
                help = Some(description);
                Button::new(SharedString::from(format!("help-{}", spec.key)))
                    .ghost()
                    .small()
                    .label(url.trim_start_matches("https://").to_owned())
                    .on_click(move |_, _, cx| cx.open_url(&url))
            });
        FieldFrame::new(spec.key.clone(), text(&spec.label))
            .help(help)
            .locked(locked)
            .lock_cause(cause)
            .note(control.is_none())
            .problem(self.problem_for(&spec.key))
            .children(control)
            .children(link)
            .into_any_element()
    }

    fn toggle_row(
        &self,
        spec: &FieldSpec,
        value: &str,
        locked: bool,
        cause: Option<SharedString>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let form = cx.entity().downgrade();
        let key = spec.key.clone();
        let toggle = Toggle::new(format!("toggle-{key}"))
            .enabled(value == "true")
            .on_change(move |enabled: &bool, _, cx| {
                form.update(cx, |form, cx| form.answer(&key, enabled.to_string(), cx))
                    .ok();
            });
        let row = SettingRow::new(text(&spec.label))
            .locked(locked)
            .lock_cause(cause)
            .setting(toggle);
        match spec.help.as_ref().map(text).filter(|help| !help.is_empty()) {
            Some(help) => row.description(help),
            None => row,
        }
        .into_any_element()
    }

    fn choice_row(
        &self,
        spec: &FieldSpec,
        options: &[api::schema::ChoiceOption],
        value: &str,
        locked: bool,
        cause: Option<SharedString>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let form = cx.entity().downgrade();
        let key = spec.key.clone();
        let listed = options
            .iter()
            .map(|option| (option.value.clone(), text(&option.label)))
            .collect();
        let choice = Choice::new(format!("choice-{key}"), value.to_string(), listed).on_change(
            move |picked: String, cx| {
                form.update(cx, |form, cx| form.answer(&key, picked, cx))
                    .ok();
            },
        );
        let row = SettingRow::new(text(&spec.label))
            .locked(locked)
            .lock_cause(cause)
            .setting(choice);
        match spec.help.as_ref().map(text).filter(|help| !help.is_empty()) {
            Some(help) => row.description(help),
            None => row,
        }
        .into_any_element()
    }

    /// The folders list, answering with the whole encoded list each time one is added or dropped.
    fn folders(&self, key: &str, value: &str, locked: bool, cx: &mut Context<Self>) -> AnyElement {
        let form = cx.entity().downgrade();
        FolderList::new(
            SharedString::from(format!("folders-{key}")),
            api::schema::decode_directories(value),
        )
        .locked(locked)
        .empty(t("no_music_folders"))
        .on_remove({
            let (form, key) = (form.clone(), key.to_string());
            move |path, _, cx| {
                form.update(cx, |form, cx| {
                    let held = form.values.get(&key).cloned().unwrap_or_default();
                    let mut paths = api::schema::decode_directories(&held);
                    paths.retain(|kept| kept != path);
                    form.answer(&key, api::schema::encode_directories(&paths), cx);
                })
                .ok();
            }
        })
        .on_add({
            let key = key.to_string();
            move |_, _, cx| {
                let (form, key) = (form.clone(), key.clone());
                pick_folders(true, cx, move |picked, cx| {
                    form.update(cx, |form, cx| {
                        let held = form.values.get(&key).cloned().unwrap_or_default();
                        let mut paths = api::schema::decode_directories(&held);
                        for path in picked {
                            if !paths.contains(&path) {
                                paths.push(path);
                            }
                        }
                        form.answer(&key, api::schema::encode_directories(&paths), cx);
                    })
                    .ok();
                });
            }
        })
        .into_any_element()
    }
}

impl Render for SchemaForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.build_inputs(window, cx);
        let mut section: Option<SharedString> = None;
        let mut rows = Vec::new();
        for spec in self.specs.clone() {
            if !self.is_visible(&spec) || !self.finds(&spec, cx) {
                continue;
            }
            let heading = spec.section.as_ref().map(text);
            if heading.is_some() && heading != section {
                section = heading.clone();
                // `uppercase` is a CSS transform GPUI has no equivalent for.
                let title = heading.clone().unwrap_or_default().to_uppercase();
                rows.push(
                    div()
                        .px_5()
                        .pt_4()
                        .pb_1()
                        .text_xs()
                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                        .text_color(style::white(style::TEXT_MUTED, cx))
                        .child(SharedString::from(title))
                        .into_any_element(),
                );
            }
            rows.push(self.field(&spec, cx).into_any_element());
        }
        let form_problems: Vec<SharedString> = self
            .problems
            .iter()
            .filter(|problem| problem.field.is_none())
            .map(|problem| text(&problem.label))
            .collect();
        v_flex().w_full().children(rows).children(
            form_problems
                .into_iter()
                .map(|problem| div().px_5().py_1().child(FieldProblem::new(problem))),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use api::schema::{Text, encode_directories};

    fn folders(held: &[&str]) -> FieldSpec {
        let held: Vec<String> = held.iter().map(|path| path.to_string()).collect();
        FieldSpec {
            key: "directories".into(),
            label: Text::literal("Folders"),
            help: None,
            placeholder: None,
            section: None,
            kind: FieldKind::Directories,
            required: false,
            value: Some(encode_directories(&held)),
            config_key: Some("music_folders".into()),
            show_when: None,
        }
    }

    fn init(cx: &mut gpui_kit::TestAppContext) {
        // The link talks to its tokio runtime from another thread, which the test scheduler refuses by default.
        cx.executor().allow_parking();
        cx.update(|cx| {
            gpui_kit::init(cx);
            let nowhere = link::Address::Socket("/nonexistent/kopuz.sock".into());
            link::init(nowhere, false, cx).expect("an unconnected link");
            store::init(cx);
            theme::apply_named("default", None, cx);
        });
    }

    #[gpui_kit::test]
    fn a_settings_search_reaches_a_field_by_its_text_or_its_heading(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        init(cx);
        let (form, cx) =
            cx.add_window_view(|window, cx| SchemaForm::new(vec![folders(&[])], window, cx));
        let found = |query: &str, cx: &mut gpui_kit::VisualTestContext| {
            cx.update(|_, cx| crate::settings::set_query(query, cx));
            form.read_with(cx, |form, cx| form.is_found(cx))
        };
        assert!(found("badge", cx), "a form elsewhere ignores the search");
        form.update(cx, |form, _| form.follow_search(vec!["Discord".into()]));
        assert!(!found("badge", cx));
        assert!(found("folder", cx));
        assert!(found("discord", cx));
    }

    #[gpui_kit::test]
    fn typing_in_a_field_drops_what_was_wrong_with_it(cx: &mut gpui_kit::TestAppContext) {
        let secret = |key: &str| FieldSpec {
            key: key.into(),
            kind: FieldKind::Secret,
            ..folders(&[])
        };
        let problem = |field: &str| Problem {
            field: Some(field.into()),
            label: Text::literal("Needed"),
        };
        init(cx);
        let (form, cx) = cx.add_window_view(|window, cx| {
            let mut form = SchemaForm::new(vec![secret("token"), secret("key")], window, cx);
            form.set_problems(vec![problem("token"), problem("key")], cx);
            form
        });
        let token = form.read_with(cx, |form, _| form.inputs["token"].state.clone());
        cx.update(|window, cx| token.update(cx, |state, cx| state.focus(window, cx)));
        cx.simulate_input("abc");
        form.read_with(cx, |form, _| {
            assert!(form.problem_for("token").is_none());
            assert!(form.problem_for("key").is_some());
        });
    }

    #[gpui_kit::test]
    fn a_refused_answer_shows_what_the_daemon_holds_again(cx: &mut gpui_kit::TestAppContext) {
        let spec = folders(&["/music", "/more"]);
        let held = spec.value.clone();
        let view = cx.add_window(|_, _| gpui_kit::Empty);
        cx.update_window(view.into(), |_, window, cx| {
            let form = cx.new(|cx| SchemaForm::new(vec![spec], window, cx));
            form.update(cx, |form, cx| {
                form.answer("directories", encode_directories(&["/more".into()]), cx);
                assert_ne!(form.value("directories"), held.as_deref());
                form.revert("directories", window, cx);
                assert_eq!(form.value("directories"), held.as_deref());
            });
        })
        .unwrap();
    }
}
