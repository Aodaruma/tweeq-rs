#![cfg(windows)]

use std::{cell::Cell, rc::Rc, time::Duration};

use gpui::{
    App, AppContext as _, Bounds, Context, ElementInputHandler, Entity, FocusHandle, Hsla,
    InputHandler, KeyBinding, Modifiers, Pixels, Point, Render, ScrollDelta, ScrollEvent,
    ScrollSource, TestAppContext, TouchPhase, VisualTestContext, Window, WindowBounds,
    WindowOptions, div, point, prelude::*, px, rgb, size,
};
use tweeq_gpui::{
    ChoiceOption, Code, ComplexField, ComplexInput, Dropdown, EditEvent, EditOperation, ModalClose,
    ModalEdit, ModalForm, ModalRoot, ModalTab, ModalTabValues, ModalValues, Number,
    NumberConstraints, NumberPalette, PaneExpandable, PaneModal, PaneModalClosed, PaneModalComplex,
    PaneModalTabs, ParamId, ParamValue, StyleProfile, TabItem,
};

#[cfg(not(feature = "kit"))]
extern crate gpui as gpui_kit;
gpui::actions!(modal_test, [HostShortcut]);

const FIELD: ParamId = ParamId::from_static("field");
const CHILD: u32 = 0x0e6d58;
const BACK: u32 = 0x783923;
const BOTTOM: u32 = 0x546782;

fn open<T: 'static>(
    cx: &mut TestAppContext,
    build: impl FnOnce(&mut Window, &mut App) -> (Entity<ModalRoot>, T) + 'static,
) -> (VisualTestContext, Entity<ModalRoot>, T) {
    let (window, root, host) = cx.update(|cx| {
        let mut host = None;
        let build = |window: &mut Window, cx: &mut App| {
            let (root, value) = build(window, cx);
            host = Some(value);
            root
        };
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                point(px(0.), px(0.)),
                size(px(500.), px(300.)),
            ))),
            ..Default::default()
        };
        #[cfg(feature = "kit")]
        let (window, root) = {
            gpui_kit::init(cx);
            gpui_kit::open_window(options, cx, build).unwrap()
        };
        #[cfg(not(feature = "kit"))]
        let (window, root) = {
            let window = cx.open_window(options, build).unwrap();
            (window.into(), window.entity(cx).unwrap())
        };
        (window, root, host.unwrap())
    });
    let mut visual = VisualTestContext::from_window(window, cx);
    visual.update(|window, _| window.activate_window());
    visual.run_until_parked();
    (visual, root, host)
}

fn ink(visual: &mut VisualTestContext, color: Hsla) -> Option<Point<Pixels>> {
    visual.update(|window, cx| {
        window.draw(cx).clear(cx);
        let scale = window.scale_factor();
        window
            .painted_quads()
            .iter()
            .find(|quad| quad.background == color.into() && quad.bounds.size.width.as_f32() > 16.)
            .map(|quad| {
                let point = quad.bounds.center();
                gpui::point(px(point.x.as_f32() / scale), px(point.y.as_f32() / scale))
            })
    })
}

fn click(visual: &mut VisualTestContext, at: Point<Pixels>) {
    visual.simulate_mouse_move(at, None, Modifiers::none());
    visual.simulate_click(at, Modifiers::none());
    visual.run_until_parked();
}

fn keys(visual: &mut VisualTestContext, keys: &str) {
    visual.simulate_keystrokes(keys);
    visual.run_until_parked();
}

fn show(
    visual: &mut VisualTestContext,
    root: &Entity<ModalRoot>,
    pane: &Entity<PaneModal>,
    trigger: Option<&FocusHandle>,
) {
    visual.update(|window, cx| {
        assert!(root.update(cx, |root, cx| root.open(pane.clone(), trigger, window, cx)));
    });
    visual.run_until_parked();
}

fn focus(visual: &mut VisualTestContext, control: &impl FocusableEntity) {
    visual.update(|window, cx| window.focus(&control.focus(cx), cx));
    visual.run_until_parked();
}

trait FocusableEntity {
    fn focus(&self, cx: &App) -> FocusHandle;
}
impl<T: gpui::Focusable + 'static> FocusableEntity for Entity<T> {
    fn focus(&self, cx: &App) -> FocusHandle {
        self.read(cx).focus_handle(cx)
    }
}

struct Background {
    trigger: FocusHandle,
    hidden: bool,
    keys: usize,
    clicks: usize,
}

impl Render for Background {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .bg(rgb(BACK))
            .on_key_down(cx.listener(|this, _, _, _| this.keys += 1))
            .when(!self.hidden, |el| {
                el.child(
                    div()
                        .id("opener")
                        .track_focus(&self.trigger)
                        .size(px(28.))
                        .on_click(cx.listener(|this, _, _, _| this.clicks += 1)),
                )
            })
    }
}

fn background(cx: &mut App) -> Entity<Background> {
    cx.new(|cx| Background {
        trigger: cx.focus_handle().tab_stop(true),
        hidden: false,
        keys: 0,
        clicks: 0,
    })
}

#[derive(Default)]
struct Trace {
    closed: Vec<ModalClose>,
    code: String,
    child: usize,
    dropped: usize,
}

#[test]
fn nested_dropdown_code_ime_and_tab_loop_stay_in_the_dialog() {
    let cx = &mut TestAppContext::single();
    let global = Rc::new(Cell::new(0));
    cx.update(|cx| {
        let global = global.clone();
        cx.bind_keys(
            ["f6", "escape", "enter", "tab", "shift-tab"]
                .map(|key| KeyBinding::new(key, HostShortcut, None)),
        );
        cx.on_action(move |_: &HostShortcut, _| global.set(global.get() + 1));
    });
    let (mut visual, root, (back, pane, drop, code, button, trace, _subscriptions)) =
        open(cx, |window, cx| {
            let back = background(cx);
            let trace = cx.new(|_| Trace::default());
            let source = trace.clone();
            let code = cx.new(|cx| {
                Code::new(
                    FIELD,
                    "Host code",
                    move |cx| source.read(cx).code.clone(),
                    window,
                    cx,
                )
            });
            let drop = cx.new(|cx| {
                Dropdown::new(
                    FIELD,
                    "Host color",
                    vec![
                        ChoiceOption::new("Red", "red"),
                        ChoiceOption::new("Blue", "blue"),
                    ],
                    |_| "red".into(),
                    window,
                    cx,
                )
            });
            let button = cx.focus_handle().tab_stop(true);
            let (drop_body, code_body, child, action) =
                (drop.clone(), code.clone(), button.clone(), trace.clone());
            let pane = cx.new(|cx| {
                PaneModal::new("Host dialog", cx)
                    .with_actions("Save")
                    .with_content(move |_, _| {
                        let trace = action.clone();
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(5.))
                            .child(drop_body.clone())
                            .child(
                                div()
                                    .id("host-action")
                                    .track_focus(&child)
                                    .key_context("CustomHostControl")
                                    .bg(rgb(CHILD))
                                    .h(px(24.))
                                    .on_click(move |_, _, cx| {
                                        trace.update(cx, |trace, _| trace.child += 1)
                                    }),
                            )
                            .child(code_body.clone())
                            .child(div().h(px(280.)).flex_none())
                            .child(div().h(px(22.)).flex_none().bg(rgb(BOTTOM)))
                    })
            });
            let subscriptions = trace.update(cx, |_, cx| {
                [
                    cx.subscribe(&pane, |trace, _, event: &PaneModalClosed, _| {
                        trace.closed.push(event.0)
                    }),
                    cx.subscribe(&code, |trace, _, event, _| {
                        if let EditEvent::Update {
                            operation: EditOperation::SetString(value),
                            ..
                        } = event
                        {
                            trace.code.clone_from(value);
                        }
                    }),
                    cx.subscribe(&drop, |trace, _, event, _| {
                        if matches!(event, EditEvent::Cancel { .. }) {
                            trace.dropped += 1;
                        }
                    }),
                ]
            });
            let body = back.clone();
            let root =
                cx.new(|cx| ModalRoot::new(window, cx).with_content(move |_, _| body.clone()));
            (root, (back, pane, drop, code, button, trace, subscriptions))
        });
    let trigger = visual.update(|window, cx| {
        let trigger = back.read(cx).trigger.clone();
        window.focus(&trigger, cx);
        trigger
    });
    show(&mut visual, &root, &pane, None);
    let outside = point(px(4.), px(4.));
    click(&mut visual, outside);
    visual.update(|window, cx| {
        window.draw(cx).clear(cx);
        assert!(window.painted_quads().iter().any(|quad| {
            quad.bounds.size.width.as_f32() > 290.
                && quad.border_color == NumberPalette::default().focus
        }));
    });
    keys(&mut visual, "f6 f7 tab");
    visual.update(|window, cx| {
        assert!(drop.focus(cx).is_focused(window));
        assert_eq!(
            (back.read(cx).keys, back.read(cx).clicks, global.get()),
            (0, 0, 0)
        );
    });
    keys(&mut visual, "down escape");
    visual.update(|_, cx| {
        assert!(pane.read(cx).is_open());
        assert_eq!(trace.read(cx).dropped, 1);
    });
    let at = ink(&mut visual, rgb(CHILD).into()).unwrap();
    click(&mut visual, at);
    visual.update(|_, cx| assert_eq!(trace.read(cx).child, 1));
    keys(&mut visual, "shift-tab");
    visual.update(|window, cx| assert!(drop.focus(cx).is_focused(window)));
    keys(&mut visual, "shift-tab tab");
    visual.update(|window, cx| assert!(drop.focus(cx).is_focused(window)));

    focus(&mut visual, &code);
    visual.simulate_input("a");
    keys(&mut visual, "enter");
    visual.update(|window, cx| {
        let mut input = ElementInputHandler::new(Bounds::default(), code.clone());
        input.replace_and_mark_text_in_range(None, "にほん", Some(3..3), window, cx);
    });
    keys(&mut visual, "enter");
    visual.update(|window, cx| {
        assert!(pane.read(cx).is_open());
        assert!(trace.read(cx).code.is_empty());
        let mut input = ElementInputHandler::new(Bounds::default(), code.clone());
        input.replace_text_in_range(None, "日本", window, cx);
    });
    keys(&mut visual, "ctrl-enter");
    visual.update(|_, cx| assert_eq!(trace.read(cx).code, "a\n日本"));
    keys(&mut visual, "enter escape");
    visual.update(|_, cx| assert!(pane.read(cx).is_open()));
    keys(&mut visual, "escape");
    visual.update(|window, cx| {
        assert_eq!(trace.read(cx).closed, [ModalClose::Cancelled]);
        assert!(trigger.is_focused(window));
        assert!(!button.is_rendered(window));
    });
    keys(&mut visual, "f6");
    assert_eq!(global.get(), 1);
}

#[test]
fn a_light_popover_inside_the_modal_keeps_its_local_dismissal() {
    let cx = &mut TestAppContext::single();
    let (mut visual, root, (pane, expandable)) = open(cx, |window, cx| {
        let expandable = cx.new(|cx| {
            PaneExpandable::new("Details", "+", window, cx)
                .with_content(|_, _| div().child("Local popup"))
        });
        let body = expandable.clone();
        let pane =
            cx.new(|cx| PaneModal::new("Popover host", cx).with_content(move |_, _| body.clone()));
        let root = cx.new(|cx| ModalRoot::new(window, cx).with_content(|_, _| div()));
        (root, (pane, expandable))
    });
    show(&mut visual, &root, &pane, None);
    visual.update(|window, cx| expandable.update(cx, |pane, cx| pane.set_open(true, window, cx)));
    click(&mut visual, point(px(4.), px(4.)));
    visual.update(|_, cx| {
        assert!(!expandable.read(cx).is_open());
        assert!(pane.read(cx).is_open());
    });
    visual.update(|window, cx| expandable.update(cx, |pane, cx| pane.set_open(true, window, cx)));
    let popover = rgb(0x426a91);
    visual.update(|window, cx| {
        let mut profile = StyleProfile::tweeq(NumberPalette::default());
        profile.colors.popover = popover.into();
        StyleProfile::apply(window, cx, Some(profile));
    });
    visual.update(|window, cx| window.draw(cx).clear(cx));
    visual
        .executor()
        .advance_clock(std::time::Duration::from_millis(64));
    visual.update(|window, cx| {
        window.simulate_next_frame(cx);
    });
    assert!(ink(&mut visual, popover.into()).is_some());
    keys(&mut visual, "escape");
    visual.update(|_, cx| {
        assert!(!expandable.read(cx).is_open());
        assert!(pane.read(cx).is_open());
    });
    keys(&mut visual, "escape");
    visual.update(|_, cx| assert!(!pane.read(cx).is_open()));
}

#[derive(Default)]
struct Model {
    value: String,
    undo: Vec<String>,
    terminals: usize,
}

fn form(value: &str) -> ModalForm {
    ModalForm::new(
        [ComplexField::new(
            FIELD,
            "Schema text",
            ComplexInput::String,
        )],
        ModalValues::from([(FIELD, ParamValue::String(value.into()))]),
    )
}

fn text(values: &ModalValues) -> &str {
    let ParamValue::String(value) = &values[&FIELD] else {
        panic!("expected text")
    };
    value
}

fn change(model: &mut Model, event: &ModalEdit<ModalValues>) {
    match event {
        ModalEdit::Preview(value) => model.value = text(value).into(),
        ModalEdit::Saved { before, after } => {
            model.terminals += 1;
            if before != after {
                model.undo.push(text(before).into());
            }
            model.value = text(after).into();
        }
        ModalEdit::Cancelled { before, .. } => {
            model.terminals += 1;
            model.value = text(before).into();
        }
    }
}

#[test]
fn schema_preview_field_undo_cancel_and_save_are_separate() {
    let cx = &mut TestAppContext::single();
    let (mut visual, root, model) = open(cx, |window, cx| {
        let model = cx.new(|_| Model {
            value: "before".into(),
            ..Model::default()
        });
        (
            cx.new(|cx| ModalRoot::new(window, cx).with_content(|_, _| div())),
            model,
        )
    });
    for accept in [false, true] {
        let (session, pane, _sub) = visual.update(|window, cx| {
            let session = cx.new(|cx| PaneModalComplex::new("Form", form("before"), window, cx));
            let pane = session.read(cx).pane();
            let sub = model.update(cx, |_, cx| {
                cx.subscribe(&session, |model, _, event, _| change(model, event))
            });
            (session, pane, sub)
        });
        show(&mut visual, &root, &pane, None);
        keys(&mut visual, "tab");
        visual.update(|window, cx| {
            assert_eq!(
                session.read(cx).editor().read(cx).focused_field(window, cx),
                Some(FIELD)
            );
        });
        visual.simulate_input("first");
        keys(&mut visual, "enter");
        visual.update(|_, cx| {
            assert!(pane.read(cx).is_open());
            assert_eq!(model.read(cx).value, "first");
            assert!(model.read(cx).undo.is_empty());
        });
        visual
            .update(|window, cx| session.update(cx, |form, cx| form.undo_field(FIELD, window, cx)));
        visual.update(|_, cx| assert_eq!(model.read(cx).value, "before"));
        keys(&mut visual, "enter");
        visual.simulate_input("final");
        keys(&mut visual, "enter");
        if accept {
            let save = ink(&mut visual, NumberPalette::default().focus).unwrap();
            click(&mut visual, save);
        } else {
            keys(&mut visual, "escape");
            visual.update(|_, cx| assert!(pane.read(cx).is_open()));
            keys(&mut visual, "escape");
        }
        visual.update(|_, cx| {
            assert!(!pane.read(cx).is_open());
            let model = model.read(cx);
            assert_eq!(model.value, if accept { "final" } else { "before" });
            assert_eq!(model.undo.len(), usize::from(accept));
            assert_eq!(model.terminals, if accept { 2 } else { 1 });
        });
    }
    visual.update(|_, cx| {
        model.update(cx, |model, _| {
            model.value = model.undo.pop().unwrap();
            assert_eq!(model.value, "before");
            assert!(model.undo.is_empty());
        })
    });
}

#[test]
fn mixed_tab_content_scrolls_in_a_small_viewport_and_commits_only_schemas() {
    let cx = &mut TestAppContext::single();
    let host = Rc::new(Cell::new(0));
    let child = host.clone();
    let (mut visual, root, (tabs, pane, events, _sub)) = open(cx, move |window, cx| {
        let tabs = cx.new(|cx| {
            PaneModalTabs::new(
                "Mixed tabs",
                [
                    ModalTab::form(TabItem::new("Schema").with_id("tab-list"), form("before")),
                    ModalTab::content(TabItem::new("Custom"), move |_, _| {
                        let click = child.clone();
                        div()
                            .flex()
                            .flex_col()
                            .child(div().h(px(190.)).flex_none())
                            .child(
                                div()
                                    .id("custom-tab")
                                    .h(px(22.))
                                    .bg(rgb(BOTTOM))
                                    .on_click(move |_, _, _| click.set(click.get() + 1)),
                            )
                    }),
                ],
                None,
                window,
                cx,
            )
        });
        let pane = tabs.read(cx).pane();
        let events = cx.new(|_| Vec::<ModalEdit<ModalTabValues>>::new());
        let sub = events.update(cx, |_, cx| {
            cx.subscribe(&tabs, |events, _, event, _| events.push(event.clone()))
        });
        let root = cx.new(|cx| ModalRoot::new(window, cx).with_content(|_, _| div()));
        (root, (tabs, pane, events, sub))
    });
    visual.simulate_resize(size(px(320.), px(162.)));
    show(&mut visual, &root, &pane, None);
    keys(&mut visual, "tab tab");
    visual.simulate_input("draft");
    keys(&mut visual, "enter shift-tab down");
    let at = point(px(160.), px(72.));
    visual.simulate_event(ScrollEvent {
        position: at,
        delta: ScrollDelta::Pixels(point(px(0.), px(-300.))),
        modifiers: Modifiers::none(),
        touch_phase: TouchPhase::Moved,
        source: ScrollSource::Pointer,
    });
    let target = ink(&mut visual, rgb(BOTTOM).into()).expect("the scrolled host child");
    click(&mut visual, target);
    assert_eq!(host.get(), 1);
    visual.update(|window, cx| {
        assert_eq!(tabs.read(cx).tabs().read(cx).active_id(), Some("custom"));
        window.focus(&pane.focus(cx), cx);
    });
    keys(&mut visual, "enter");
    visual.update(|_, cx| {
        let events = events.read(cx);
        assert!(matches!(events.last(), Some(ModalEdit::Saved { before, after })
            if before.len() == 1 && text(&before["tab-list"]) == "before" && text(&after["tab-list"]) == "draft"));
    });
}

#[test]
fn stack_only_closes_at_the_top_and_ignores_a_removed_trigger() {
    let cx = &mut TestAppContext::single();
    let (mut visual, root, (back, parent, child, trace, _subscriptions)) =
        open(cx, |window, cx| {
            let back = background(cx);
            let child = cx.new(|cx| PaneModal::new("Nested", cx).with_actions("Done"));
            let parent = cx.new(|cx| PaneModal::new("Parent", cx).with_actions("Done"));
            let trace = cx.new(|_| Vec::<(u8, ModalClose)>::new());
            let subscriptions = trace.update(cx, |_, cx| {
                [
                    cx.subscribe(&parent, |trace, _, event: &PaneModalClosed, _| {
                        trace.push((0, event.0))
                    }),
                    cx.subscribe(&child, |trace, _, event: &PaneModalClosed, _| {
                        trace.push((1, event.0))
                    }),
                ]
            });
            let body = back.clone();
            let root =
                cx.new(|cx| ModalRoot::new(window, cx).with_content(move |_, _| body.clone()));
            (root, (back, parent, child, trace, subscriptions))
        });
    let trigger = visual.update(|_, cx| back.read(cx).trigger.clone());
    show(&mut visual, &root, &parent, Some(&trigger));
    show(&mut visual, &root, &child, None);
    visual
        .update(|window, cx| parent.update(cx, |modal, cx| modal.request_close(true, window, cx)));
    keys(&mut visual, "escape");
    visual.update(|window, cx| {
        assert!(parent.focus(cx).is_focused(window));
        assert_eq!(*trace.read(cx), [(1, ModalClose::Cancelled)]);
        back.update(cx, |back, cx| {
            back.hidden = true;
            cx.notify();
        });
    });
    keys(&mut visual, "escape");
    visual.update(|window, cx| {
        assert!(!trigger.is_focused(window));
        assert_eq!(
            *trace.read(cx),
            [(1, ModalClose::Cancelled), (0, ModalClose::Cancelled)]
        );
    });
    show(&mut visual, &root, &parent, None);
    show(&mut visual, &root, &child, None);
    visual.update(|window, cx| {
        assert!(root.update(cx, |root, cx| root.close(&parent, window, cx)));
        assert!(!root.update(cx, |root, cx| root.close(&parent, window, cx)));
    });
    show(&mut visual, &root, &parent, None);
    visual.update(|window, _| window.remove_window());
    visual.run_until_parked();
    cx.read(|cx| {
        assert_eq!(
            &trace.read(cx)[2..],
            [
                (1, ModalClose::ParentClosed),
                (0, ModalClose::External),
                (0, ModalClose::WindowClosed),
            ]
        )
    });
}

#[test]
fn profile_changes_keep_the_open_modal_and_wait_for_pointer_capture() {
    let cx = &mut TestAppContext::single();
    let (mut visual, root, (pane, code, number)) = open(cx, |window, cx| {
        let code = cx.new(|cx| Code::new(FIELD, "Code", |_| "base".into(), window, cx));
        let number = cx.new(|cx| {
            Number::new(
                ParamId::from_static("profile-number"),
                "Number",
                NumberConstraints::default(),
                |_| 0.,
                window,
                cx,
            )
        });
        let (editor, input) = (code.clone(), number.clone());
        let pane = cx.new(|cx| {
            PaneModal::new("Style dialog", cx)
                .with_actions("Save")
                .with_content(move |_, _| div().child(input.clone()).child(editor.clone()))
        });
        (
            cx.new(|cx| ModalRoot::new(window, cx).with_content(|_, _| div())),
            (pane, code, number),
        )
    });
    show(&mut visual, &root, &pane, None);
    focus(&mut visual, &code);
    keys(&mut visual, "end");
    visual.simulate_input("x");
    keys(&mut visual, "ctrl-a");
    let border = rgb(0x7154c8);
    let input_ink = rgb(0x385960);
    let mut profile = StyleProfile::tweeq(NumberPalette::default());
    profile.colors.dialog = border.into();
    profile.colors.input = input_ink.into();
    profile.metrics.input_height = px(40.);
    profile.metrics.button_height = px(32.);
    profile.mono_line_height = px(22.);
    let executor = cx.executor();
    visual.update(|window, cx| {
        window.capture_pointer(gpui::HitboxId::placeholder());
        StyleProfile::apply(window, cx, Some(profile.clone()));
        assert!(StyleProfile::active(window, cx).is_none());
    });
    visual.run_until_parked();
    visual.update(|window, _| window.release_pointer());
    executor.advance_clock(Duration::from_millis(16));
    visual.run_until_parked();
    assert!(ink(&mut visual, border.into()).is_some());
    visual.update(|window, cx| {
        assert_eq!(StyleProfile::active(window, cx), Some(&profile));
        assert!(pane.read(cx).is_open());
        assert!(code.focus(cx).is_focused(window));
        let mut input = ElementInputHandler::new(Bounds::default(), code.clone());
        assert_eq!(
            input.selected_text_range(false, window, cx).unwrap().range,
            0..5
        );
    });
    let draft = |visual: &mut VisualTestContext| {
        visual.update(|window, cx| {
            ElementInputHandler::new(Bounds::default(), code.clone())
                .text_for_range(0..5, &mut None, window, cx)
                .unwrap()
        })
    };
    assert_eq!(draft(&mut visual), "basex");
    keys(&mut visual, "ctrl-z");
    assert_eq!(draft(&mut visual), "base");
    keys(&mut visual, "ctrl-y");
    assert_eq!(draft(&mut visual), "basex");

    let rim = visual.update(|window, cx| {
        window.draw(cx).clear(cx);
        let scale = window.scale_factor();
        let quad = window
            .painted_quads()
            .into_iter()
            .find(|quad| {
                quad.background == input_ink.into()
                    && quad.bounds.size.height == profile.metrics.input_height.scale(scale)
            })
            .expect("the taller Number field");
        point(
            px(quad.bounds.center().x.as_f32() / scale),
            px(quad.bounds.bottom().as_f32() / scale - 2.),
        )
    });
    click(&mut visual, rim);
    click(&mut visual, rim);
    visual.update(|window, cx| {
        assert!(number.focus(cx).is_focused(window));
        let mut input = ElementInputHandler::new(Bounds::default(), number.clone());
        assert_eq!(
            input.selected_text_range(false, window, cx).unwrap().range,
            0..1
        );
    });
    cx.add_empty_window().update(|window, cx| {
        assert!(StyleProfile::active(window, cx).is_none());
    });
}
