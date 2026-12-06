use std::{cell::RefCell, rc::Rc};

use gpui::{
    AppContext as _, Context, Div, Entity, FocusHandle, Render, Stateful, Subscription, WeakEntity,
    Window, div, prelude::*, px,
};
use tweeq_gpui::{
    Button, ChoiceOption, Code, ComplexField, ComplexInput, Dropdown, ModalEdit, ModalForm,
    ModalRoot, ModalTab, ModalValues, NumberPalette, PaneModal, PaneModalComplex, PaneModalTabs,
    ParamId, ParamValue, StyleProfile, TabItem,
};

use super::gallery_section;

const NAME: ParamId = ParamId::from_static("modal-name");
const SOURCE: ParamId = ParamId::from_static("modal-source");

pub(crate) struct ModalExamples {
    root: WeakEntity<ModalRoot>,
    palette: NumberPalette,
    triggers: [FocusHandle; 3],
    values: ModalValues,
    history: Vec<ModalValues>,
    host_clicks: usize,
    choice: Rc<RefCell<String>>,
    code: Rc<RefCell<String>>,
    complex: Option<Entity<PaneModalComplex>>,
    tabs: Option<Entity<PaneModalTabs>>,
    _session: Vec<Subscription>,
}

impl ModalExamples {
    pub(crate) fn new(
        root: WeakEntity<ModalRoot>,
        palette: NumberPalette,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            root,
            palette,
            triggers: std::array::from_fn(|_| cx.focus_handle().tab_stop(true)),
            values: ModalValues::from([
                (NAME, ParamValue::String("Draft".into())),
                (SOURCE, ParamValue::String("let n = 10;".into())),
            ]),
            history: Vec::new(),
            host_clicks: 0,
            choice: Rc::new(RefCell::new("red".into())),
            code: Rc::new(RefCell::new("let n = 10;".into())),
            complex: None,
            tabs: None,
            _session: Vec::new(),
        }
    }

    pub(crate) fn set_palette(&mut self, palette: NumberPalette, cx: &mut Context<Self>) {
        self.palette = palette;
        cx.notify();
    }

    fn model_event(&mut self, event: &ModalEdit<ModalValues>, cx: &mut Context<Self>) {
        match event {
            ModalEdit::Preview(value) => self.values.clone_from(value),
            ModalEdit::Saved { before, after } => {
                if before != after {
                    self.history.push(before.clone());
                }
                self.values.clone_from(after);
            }
            ModalEdit::Cancelled { before, .. } => self.values.clone_from(before),
        }
        cx.notify();
    }

    fn form(&self) -> ModalForm {
        ModalForm::new(
            [
                ComplexField::new(NAME, "Project name", ComplexInput::String),
                ComplexField::new(
                    SOURCE,
                    "Form code",
                    ComplexInput::Code {
                        language: "Rust".into(),
                        read_only: false,
                    },
                ),
            ],
            self.values.clone(),
        )
    }

    fn open(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(root) = self.root.upgrade() else {
            return;
        };
        self._session.clear();
        self.complex = None;
        self.tabs = None;
        let pane = match index {
            0 => self.plain(window, cx),
            1 => {
                let form =
                    cx.new(|cx| PaneModalComplex::new("Project settings", self.form(), window, cx));
                form.update(cx, |form, cx| form.set_palette(self.palette, cx));
                self._session
                    .push(cx.subscribe(&form, |this, _, event, cx| this.model_event(event, cx)));
                let pane = form.read(cx).pane();
                self.complex = Some(form);
                pane
            }
            _ => {
                let palette = self.palette;
                let weak = cx.weak_entity();
                let tabs = cx.new(|cx| {
                    PaneModalTabs::new(
                        "Workspace settings",
                        [
                            ModalTab::form(TabItem::new("Project"), self.form()),
                            ModalTab::content(TabItem::new("Host"), move |_, cx| {
                                let weak = weak.clone();
                                weak.upgrade()
                                    .map(|host| {
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(px(8.))
                                            .child(format!(
                                                "Host clicks: {}",
                                                host.read(cx).host_clicks
                                            ))
                                            .child(host_action(weak, palette))
                                    })
                                    .unwrap_or_else(div)
                            }),
                        ],
                        Some("project"),
                        window,
                        cx,
                    )
                });
                tabs.update(cx, |tabs, cx| tabs.set_palette(palette, cx));
                self._session
                    .push(cx.subscribe(&tabs, |this, _, event, cx| {
                        let form = match event {
                            ModalEdit::Preview(tabs) => ModalEdit::Preview(tabs["project"].clone()),
                            ModalEdit::Saved { before, after } => ModalEdit::Saved {
                                before: before["project"].clone(),
                                after: after["project"].clone(),
                            },
                            ModalEdit::Cancelled { before, reason } => ModalEdit::Cancelled {
                                before: before["project"].clone(),
                                reason: *reason,
                            },
                        };
                        this.model_event(&form, cx);
                    }));
                let pane = tabs.read(cx).pane();
                self.tabs = Some(tabs);
                pane
            }
        };
        root.update(cx, |root, cx| {
            root.open(pane, Some(&self.triggers[index]), window, cx)
        });
    }

    fn plain(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<PaneModal> {
        let palette = self.palette;
        let host = cx.weak_entity();
        let root = self.root.clone();
        let focus = cx.focus_handle().tab_stop(true);
        let choice = self.choice.clone();
        let dropdown = cx.new(|cx| {
            Dropdown::new(
                ParamId::from_static("dialog-color"),
                "Dialog color",
                ["red", "blue", "green"]
                    .map(|color| ChoiceOption::new(color, color))
                    .into(),
                move |_| choice.borrow().clone(),
                window,
                cx,
            )
        });
        let source = self.code.clone();
        let code = cx.new(|cx| {
            Code::new(
                SOURCE,
                "Dialog code",
                move |_| source.borrow().clone(),
                window,
                cx,
            )
            .with_language("Rust")
        });
        dropdown.update(cx, |view, cx| view.set_palette(palette, cx));
        code.update(cx, |view, cx| view.set_palette(palette, cx));
        self._session
            .push(cx.subscribe(&dropdown, |this, _, event, _| {
                if let tweeq_gpui::EditEvent::Update {
                    operation: tweeq_gpui::EditOperation::SetString(value),
                    ..
                } = event
                {
                    this.choice.borrow_mut().clone_from(value);
                }
            }));
        self._session.push(cx.subscribe(&code, |this, _, event, _| {
            if let tweeq_gpui::EditEvent::Update {
                operation: tweeq_gpui::EditOperation::SetString(value),
                ..
            } = event
            {
                this.code.borrow_mut().clone_from(value);
            }
        }));
        let nested = cx.new(|cx| {
            PaneModal::new("Nested dialog", cx)
                .with_actions("Done")
                .with_content(|_, _| div().child("Only this dialog receives input."))
        });
        nested.update(cx, |modal, cx| modal.set_palette(palette, cx));
        let pane = cx.new(|cx| {
            PaneModal::new("Host controls", cx)
                .with_actions("Done")
                .with_content(move |_, _| {
                    let root = root.clone();
                    let nested = nested.clone();
                    let trigger = focus.clone();
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .child(dropdown.clone())
                        .child(code.clone())
                        .child(host_action(host.clone(), palette))
                        .child(
                            Button::new("show-nested", "Open nested dialog")
                                .with_subtle(true)
                                .render(palette, move |_, window, cx| {
                                    let _ = root.update(cx, |root, cx| {
                                        root.open(nested.clone(), Some(&trigger), window, cx)
                                    });
                                })
                                .track_focus(&focus),
                        )
                })
        });
        pane.update(cx, |modal, cx| modal.set_palette(palette, cx));
        pane
    }
}

fn host_action(host: WeakEntity<ModalExamples>, palette: NumberPalette) -> Stateful<Div> {
    Button::new("modal-host-action", "Host action")
        .with_subtle(true)
        .render(palette, move |_, _, cx| {
            let _ = host.update(cx, |host, cx| {
                host.host_clicks += 1;
                cx.notify();
            });
        })
}

impl Render for ModalExamples {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = StyleProfile::active(window, cx)
            .cloned()
            .unwrap_or_else(|| StyleProfile::tweeq(self.palette));
        let ParamValue::String(name) = &self.values[&NAME] else {
            unreachable!()
        };
        gallery_section(
            "Modal panes",
            div()
                .flex()
                .flex_col()
                .gap(px(9.))
                .child(format!(
                    "Project: {name}  •  Undo: {}  •  Host clicks: {}",
                    self.history.len(),
                    self.host_clicks
                ))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(9.))
                        .children(
                            ["Host dialog", "Schema form", "Tabbed dialog"]
                                .into_iter()
                                .enumerate()
                                .map(|(index, label)| {
                                    Button::new(("open-modal", index), label)
                                        .with_subtle(true)
                                        .render_with_style(
                                            &style,
                                            cx.listener(move |this, _, window, cx| {
                                                this.open(index, window, cx)
                                            }),
                                        )
                                        .track_focus(&self.triggers[index])
                                        .debug_selector(move || label.into())
                                }),
                        )
                        .child(
                            Button::new("undo-modal", "Undo form")
                                .with_subtle(true)
                                .with_disabled(self.history.is_empty())
                                .render_with_style(
                                    &style,
                                    cx.listener(|this, _, _, cx| {
                                        if let Some(before) = this.history.pop() {
                                            this.values = before;
                                            cx.notify();
                                        }
                                    }),
                                ),
                        ),
                ),
        )
    }
}
