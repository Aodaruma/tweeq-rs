use std::{cell::RefCell, collections::BTreeMap, rc::Rc};

use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, EventEmitter, SharedString, Subscription,
    Window, div, prelude::*, px,
};

use crate::{
    Complex, ComplexEditEvent, ComplexField, EditSessionId, ExactEditEvent, GroupAxis, ModalClose,
    NumberPalette, PaneModal, PaneModalClosed, ParamId, ParamValue, TabItem, Tabs,
};

pub type ModalValues = BTreeMap<ParamId, ParamValue>;
pub type ModalTabValues = BTreeMap<SharedString, ModalValues>;

/// Whole-form previews and a single terminal event. The host applies previews
/// directly, records one history item for a changed Save, and reapplies `before`
/// on cancellation. A field's Undo is another preview, never a form history item.
#[derive(Clone, Debug, PartialEq)]
pub enum ModalEdit<T> {
    Preview(T),
    Saved { before: T, after: T },
    Cancelled { before: T, reason: ModalClose },
}

pub struct ModalForm {
    fields: Vec<ComplexField>,
    initial: ModalValues,
}

impl ModalForm {
    pub fn new(fields: impl IntoIterator<Item = ComplexField>, initial: ModalValues) -> Self {
        Self {
            fields: fields.into_iter().collect(),
            initial,
        }
    }
}

struct Form {
    initial: ModalValues,
    current: Rc<RefCell<ModalValues>>,
    active: BTreeMap<ParamId, (EditSessionId, ParamValue)>,
    history: BTreeMap<ParamId, Vec<ParamValue>>,
    editor: Entity<Complex>,
}

impl Form {
    fn new(spec: ModalForm, window: &mut Window, cx: &mut App) -> Self {
        let current = Rc::new(RefCell::new(spec.initial.clone()));
        let read = current.clone();
        let editor = cx.new(|cx| {
            Complex::new(
                spec.fields,
                move |id, _| read.borrow().get(&id).cloned(),
                window,
                cx,
            )
            .with_widths(px(82.), px(248.))
        });
        Self {
            initial: spec.initial,
            current,
            active: BTreeMap::new(),
            history: BTreeMap::new(),
            editor,
        }
    }

    fn edit(&mut self, edit: &ComplexEditEvent) -> bool {
        let field = edit.field;
        match &edit.event {
            ExactEditEvent::Begin {
                session, before, ..
            } => {
                self.active.insert(field, (*session, before.clone()));
            }
            ExactEditEvent::Preview { session, value }
                if self
                    .active
                    .get(&field)
                    .is_some_and(|active| active.0 == *session) =>
            {
                return self.write(field, value.clone());
            }
            ExactEditEvent::Cancel { session } | ExactEditEvent::Commit { session }
                if self
                    .active
                    .get(&field)
                    .is_some_and(|active| active.0 == *session) =>
            {
                let (_, before) = self.active.remove(&field).unwrap();
                if matches!(edit.event, ExactEditEvent::Cancel { .. }) {
                    return self.write(field, before);
                }
                if self.current.borrow().get(&field) != Some(&before) {
                    self.history.entry(field).or_default().push(before);
                }
            }
            _ => {}
        }
        false
    }

    fn undo(&mut self, id: ParamId, window: &mut Window, cx: &mut App) -> bool {
        let before = self
            .active
            .remove(&id)
            .map(|(_, value)| value)
            .or_else(|| self.history.get_mut(&id)?.pop());
        if let Some(before) = before {
            self.editor
                .update(cx, |editor, cx| editor.cancel_field(id, window, cx));
            return self.write(id, before);
        }
        false
    }

    fn write(&mut self, field: ParamId, value: ParamValue) -> bool {
        let mut current = self.current.borrow_mut();
        if current.get(&field) == Some(&value) {
            return false;
        }
        current.insert(field, value);
        true
    }

    fn values(&self) -> ModalValues {
        self.current.borrow().clone()
    }
}

fn terminal<T>(before: T, after: impl FnOnce() -> T, reason: ModalClose) -> ModalEdit<T> {
    if reason == ModalClose::Accepted {
        ModalEdit::Saved {
            before,
            after: after(),
        }
    } else {
        ModalEdit::Cancelled { before, reason }
    }
}

/// One schema dialog session. Make a new session from the host's current model
/// each time it is opened. Use `pane()` to push it onto a `ModalRoot`.
pub struct PaneModalComplex {
    pane: Entity<PaneModal>,
    form: Form,
    _subscriptions: [Subscription; 2],
}

impl EventEmitter<ModalEdit<ModalValues>> for PaneModalComplex {}

impl PaneModalComplex {
    pub fn new(
        title: impl Into<SharedString>,
        spec: ModalForm,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let form = Form::new(spec, window, cx);
        let content = form.editor.clone();
        let focused = content.clone();
        let pane = cx.new(|cx| {
            PaneModal::new(title, cx)
                .with_actions("Save")
                .with_content(move |_, _| content.clone())
                .with_before_accept(move |window, cx| {
                    focused.update(cx, |editor, cx| editor.finish_focused(window, cx));
                })
        });
        let edit = cx.subscribe(&form.editor, |this, _, event, cx| {
            if this.pane.read(cx).is_open() && this.form.edit(event) {
                cx.emit(ModalEdit::Preview(this.form.values()));
                this.form
                    .editor
                    .update(cx, |editor, cx| editor.refresh_field(event.field, cx));
            }
        });
        let closed = cx.subscribe(&pane, |this, _, closed: &PaneModalClosed, cx| {
            cx.emit(terminal(
                this.form.initial.clone(),
                || this.form.values(),
                closed.0,
            ));
        });
        Self {
            pane,
            form,
            _subscriptions: [edit, closed],
        }
    }

    pub fn pane(&self) -> Entity<PaneModal> {
        self.pane.clone()
    }

    pub fn editor(&self) -> Entity<Complex> {
        self.form.editor.clone()
    }

    pub fn undo_field(&mut self, id: ParamId, window: &mut Window, cx: &mut Context<Self>) {
        if self.pane.read(cx).is_open() && self.form.undo(id, window, cx) {
            self.form
                .editor
                .update(cx, |editor, cx| editor.refresh_field(id, cx));
            cx.emit(ModalEdit::Preview(self.form.values()));
        }
    }

    pub fn set_palette(&mut self, palette: NumberPalette, cx: &mut Context<Self>) {
        self.pane
            .update(cx, |pane, cx| pane.set_palette(palette, cx));
        self.form
            .editor
            .update(cx, |editor, cx| editor.set_palette(palette, cx));
    }
}

type TabContent = dyn Fn(&mut Window, &mut App) -> AnyElement;

pub struct ModalTab {
    item: TabItem,
    body: TabBody,
}

enum TabBody {
    Form(ModalForm),
    Content(Rc<TabContent>),
}

impl ModalTab {
    pub fn form(item: TabItem, form: ModalForm) -> Self {
        Self {
            item,
            body: TabBody::Form(form),
        }
    }

    pub fn content<E: IntoElement>(
        item: TabItem,
        content: impl Fn(&mut Window, &mut App) -> E + 'static,
    ) -> Self {
        Self {
            item,
            body: TabBody::Content(Rc::new(move |window, cx| {
                content(window, cx).into_any_element()
            })),
        }
    }
}

/// One tabbed dialog session. Form tabs take part in the same transaction;
/// custom tab content and its state belong to the host.
pub struct PaneModalTabs {
    pane: Entity<PaneModal>,
    tabs: Entity<Tabs>,
    forms: BTreeMap<SharedString, Form>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<ModalEdit<ModalTabValues>> for PaneModalTabs {}

impl PaneModalTabs {
    pub fn new(
        title: impl Into<SharedString>,
        tabs: impl IntoIterator<Item = ModalTab>,
        default: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut items = Vec::new();
        let mut bodies = BTreeMap::<SharedString, Rc<TabContent>>::new();
        let mut forms = BTreeMap::new();
        let mut subscriptions = Vec::new();
        for ModalTab { item, body } in tabs {
            let id = item.id().clone();
            if id.is_empty() || bodies.contains_key(&id) {
                continue;
            }
            let body = match body {
                TabBody::Form(spec) => {
                    let form = Form::new(spec, window, cx);
                    let view = form.editor.clone();
                    let key = id.clone();
                    subscriptions.push(cx.subscribe(&view, move |this, view, event, cx| {
                        if this.pane.read(cx).is_open()
                            && this.forms.get_mut(&key).unwrap().edit(event)
                        {
                            view.update(cx, |editor, cx| editor.refresh_field(event.field, cx));
                            cx.emit(ModalEdit::Preview(this.values(false)));
                        }
                    }));
                    forms.insert(id.clone(), form);
                    Rc::new(move |_: &mut Window, _: &mut App| view.clone().into_any_element())
                }
                TabBody::Content(render) => render,
            };
            bodies.insert(id, body);
            items.push(item);
        }
        let tabs = cx.new(|cx| {
            Tabs::new(GroupAxis::Vertical, items, default, cx).with_content(
                move |id, window, cx| {
                    div()
                        .min_w_0()
                        .children(bodies.get(id).map(|body| body(window, cx)))
                },
            )
        });
        let content = tabs.clone();
        let editors = forms
            .values()
            .map(|form| form.editor.clone())
            .collect::<Vec<_>>();
        let pane = cx.new(|cx| {
            PaneModal::new(title, cx)
                .with_width(px(704.))
                .with_actions("Done")
                .with_content(move |_, _| content.clone())
                .with_before_accept(move |window, cx| {
                    for editor in &editors {
                        editor.update(cx, |editor, cx| editor.finish_focused(window, cx));
                    }
                })
        });
        subscriptions.push(
            cx.subscribe(&pane, |this, _, closed: &PaneModalClosed, cx| {
                cx.emit(terminal(this.values(true), || this.values(false), closed.0));
            }),
        );
        Self {
            pane,
            tabs,
            forms,
            _subscriptions: subscriptions,
        }
    }

    pub fn pane(&self) -> Entity<PaneModal> {
        self.pane.clone()
    }

    pub fn tabs(&self) -> Entity<Tabs> {
        self.tabs.clone()
    }

    pub fn editor(&self, id: &str) -> Option<Entity<Complex>> {
        Some(self.forms.get(id)?.editor.clone())
    }

    pub fn undo_field(
        &mut self,
        tab: &str,
        id: ParamId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.pane.read(cx).is_open()
            && let Some(form) = self.forms.get_mut(tab)
            && form.undo(id, window, cx)
        {
            form.editor
                .update(cx, |editor, cx| editor.refresh_field(id, cx));
            cx.emit(ModalEdit::Preview(self.values(false)));
        }
    }

    pub fn set_palette(&mut self, palette: NumberPalette, cx: &mut Context<Self>) {
        self.pane
            .update(cx, |pane, cx| pane.set_palette(palette, cx));
        self.tabs
            .update(cx, |tabs, cx| tabs.set_palette(palette, cx));
        for form in self.forms.values() {
            form.editor
                .update(cx, |editor, cx| editor.set_palette(palette, cx));
        }
    }

    fn values(&self, initial: bool) -> ModalTabValues {
        self.forms
            .iter()
            .map(|(id, form)| {
                (
                    id.clone(),
                    if initial {
                        form.initial.clone()
                    } else {
                        form.values()
                    },
                )
            })
            .collect()
    }
}
