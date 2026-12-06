#![cfg(windows)]

use gpui::{
    App, AppContext as _, Bounds, ElementInputHandler, Entity, Hsla, InputHandler, Modifiers,
    PinchEvent, Pixels, Point, ScrollDelta, ScrollEvent, ScrollSource, SharedString,
    TestAppContext, TouchPhase, VisualTestContext, Window, WindowBounds, WindowOptions, div, point,
    prelude::*, px, rgb, size,
};
use tweeq_gpui::{
    CommandAction, CommandPalette, FloatingDimension, FloatingPosition, ModalRoot, NumberPalette,
    PaneFloating, PaneModal, PaneZui, StyleProfile, TitleBar, TweeqApp, ViewTransform, ZuiEvent,
};

fn open<T: 'static>(
    cx: &mut TestAppContext,
    bounds: gpui::Size<Pixels>,
    build: impl FnOnce(&mut Window, &mut App) -> (Entity<ModalRoot>, T) + 'static,
) -> (VisualTestContext, Entity<ModalRoot>, T) {
    let (handle, root, extras) = cx.update(|cx| {
        let mut extras = None;
        let build = |window: &mut Window, cx: &mut App| {
            let (root, value) = build(window, cx);
            extras = Some(value);
            root
        };
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                point(px(0.), px(0.)),
                bounds,
            ))),
            ..Default::default()
        };
        #[cfg(feature = "kit")]
        let (handle, root) = {
            gpui_kit::init(cx);
            gpui_kit::open_window(options, cx, build).unwrap()
        };
        #[cfg(not(feature = "kit"))]
        let (handle, root) = {
            let handle = cx.open_window(options, build).unwrap();
            (handle.into(), handle.entity(cx).unwrap())
        };
        (handle, root, extras.unwrap())
    });
    let mut visible = VisualTestContext::from_window(handle, cx);
    visible.update(|window, cx| {
        window.activate_window();
        window.draw(cx).clear(cx);
    });
    visible.run_until_parked();
    (visible, root, extras)
}

#[test]
fn public_app_projects_real_zui_children_and_keeps_pointer_anchored_through_zoom() {
    let cx = &mut TestAppContext::single();
    let tint = rgb(0x235b86);
    let identity = ViewTransform {
        offset: [0.; 2],
        scale: 1.,
    };
    let (mut view, _, (pane, counts, events, _subscription)) =
        open(cx, size(px(560.), px(320.)), move |window, cx| {
            let counts = cx.new(|_| [0; 3]);
            let clicks = counts.clone();
            let pane = cx.new(|cx| {
                PaneZui::new(window, cx)
                    .with_dots(true)
                    .with_content(move |layout, _, _| {
                        let click = clicks.clone();
                        div().children([[32., 28.], [182., 28.]].map(|position| {
                            let click = click.clone();
                            layout.place(
                                position,
                                div()
                                    .id(("world-child", position[0] as usize))
                                    .w(px(64.) * layout.transform.scale as f32)
                                    .h(px(24.))
                                    .bg(tint)
                                    .on_click(move |_, _, cx| {
                                        click.update(cx, |counts, _| counts[0] += 1)
                                    }),
                            )
                        }))
                    })
            });
            let events = cx.new(|_| Vec::new());
            let sub = events.update(cx, |_, cx| {
                cx.subscribe(&pane, |events, _, event, _| events.push(*event))
            });
            let navigation = pane.clone();
            let host_counts = counts.clone();
            let root = cx.new(|cx| {
                ModalRoot::new(window, cx).with_content(move |_, _| {
                    let outer = host_counts.clone();
                    let title_hit = host_counts.clone();
                    let title = TitleBar::new("Independent")
                        .with_left(
                            div()
                                .id("host-menu")
                                .size(px(22.))
                                .bg(rgb(0x964722))
                                .on_click(move |_, _, cx| {
                                    title_hit.update(cx, |counts, _| counts[1] += 1)
                                }),
                        )
                        .with_center("Workspace")
                        .with_right("Tools");
                    TweeqApp::new(
                        div()
                            .size_full()
                            .p(px(10.))
                            .id("outer-viewport")
                            .on_scroll(move |_, _, cx| outer.update(cx, |counts, _| counts[2] += 1))
                            .child(div().w(px(200.)).h(px(120.)).child(navigation.clone())),
                    )
                    .with_title(title)
                })
            });
            (root, (pane, counts, events, sub))
        });
    let title = ink(&mut view, rgb(0x964722).into()).unwrap();
    click(&mut view, title.center());
    let layout = || cx.read(|cx| pane.read(cx).layout());
    let initial = layout();
    assert_eq!(initial.visible_rect(), [[0., 0.], [200., 120.]]);
    let first = ink(&mut view, tint.into()).unwrap();
    assert_eq!(first.origin, initial.world_to_screen([32., 28.]));
    click(&mut view, first.center());
    click(&mut view, initial.world_to_screen([210., 38.]));
    assert_eq!(cx.read(|cx| *counts.read(cx)), [1, 1, 0]);

    let at = initial.world_to_screen([96., 55.]);
    let wheel = |view: &mut VisualTestContext, y, alt, touch_phase| {
        view.simulate_event(ScrollEvent {
            position: at,
            delta: ScrollDelta::Pixels(point(px(0.), px(y))),
            modifiers: Modifiers {
                alt,
                ..Modifiers::none()
            },
            touch_phase,
            source: ScrollSource::Pointer,
        });
        view.run_until_parked();
    };
    wheel(&mut view, 0., false, TouchPhase::Moved);
    assert_eq!(cx.read(|cx| *counts.read(cx)), [1, 1, 1]);
    wheel(&mut view, 14., false, TouchPhase::Moved);
    assert_eq!(layout().transform.offset, [0., -14.]);
    assert_eq!(cx.read(|cx| pane.read(cx).transform()), identity);
    wheel(&mut view, 0., false, TouchPhase::Ended);
    let before = layout();
    let fixed = before.screen_to_world(at);
    wheel(&mut view, 100., true, TouchPhase::Moved);
    assert_eq!(layout().world_to_screen(fixed), at);
    wheel(&mut view, 0., true, TouchPhase::Ended);
    let zoomed = layout();
    assert!(zoomed.transform.scale > 1.);
    assert_eq!(zoomed.world_to_screen(fixed), at);
    let box_after = ink(&mut view, tint.into()).unwrap();
    assert!((box_after.origin.x - zoomed.world_to_screen([32., 28.]).x).abs() <= px(1.));
    click(&mut view, box_after.center());
    assert_eq!(cx.read(|cx| *counts.read(cx)), [2, 1, 1]);

    let pinch = |view: &mut VisualTestContext, delta, phase| {
        view.simulate_event(PinchEvent {
            position: at,
            delta,
            phase,
            ..Default::default()
        });
        view.run_until_parked();
    };
    pinch(&mut view, 0.25, TouchPhase::Moved);
    assert!((layout().transform.scale / zoomed.transform.scale - 1.25).abs() < 1e-6);
    assert_eq!(layout().world_to_screen(fixed), at);
    pinch(&mut view, 0., TouchPhase::Cancelled);
    assert_eq!(layout(), zoomed);
    pinch(&mut view, 0.15, TouchPhase::Moved);
    pinch(&mut view, 0., TouchPhase::Ended);
    assert!(layout().transform.scale > zoomed.transform.scale);

    wheel(&mut view, 20., false, TouchPhase::Moved);
    let external = ViewTransform {
        offset: [8., 12.],
        scale: 1.5,
    };
    view.update(|window, cx| {
        assert!(pane.update(cx, |pane, cx| pane.set_transform(external, window, cx)));
    });
    view.executor()
        .advance_clock(std::time::Duration::from_millis(300));
    view.run_until_parked();
    assert_eq!(layout().transform, external);
    cx.read(|cx| {
        let trace = events.read(cx);
        assert_eq!(
            trace
                .iter()
                .filter(|event| matches!(event, ZuiEvent::Commit { .. }))
                .count(),
            3
        );
        assert_eq!(
            trace
                .iter()
                .filter(|event| matches!(event, ZuiEvent::Cancel(_)))
                .count(),
            2
        );
        assert!(matches!(trace.first(), Some(ZuiEvent::Begin(before)) if *before == identity));
    });
}

fn ink(visible: &mut VisualTestContext, tint: Hsla) -> Option<Bounds<Pixels>> {
    visible.update(|window, cx| {
        window.draw(cx).clear(cx);
        let scale = window.scale_factor();
        window
            .painted_quads()
            .iter()
            .find(|quad| quad.background == tint.into())
            .map(|quad| {
                Bounds::new(
                    point(
                        px(quad.bounds.left().as_f32() / scale),
                        px(quad.bounds.top().as_f32() / scale),
                    ),
                    size(
                        px(quad.bounds.size.width.as_f32() / scale),
                        px(quad.bounds.size.height.as_f32() / scale),
                    ),
                )
            })
    })
}

fn click(visible: &mut VisualTestContext, at: Point<Pixels>) {
    visible.simulate_mouse_move(at, None, Modifiers::none());
    visible.simulate_click(at, Modifiers::none());
    visible.run_until_parked();
}

#[test]
fn floating_child_is_interactive_only_when_visible_and_small_windows_keep_the_saved_size() {
    use FloatingDimension::{Minimized, Pixels as Extent};
    let cx = &mut TestAppContext::single();
    for width in [600., 240.] {
        let (mut view, _, (pane, focus, clicks, events, _subscription)) =
            open(cx, size(px(width), px(520.)), |window, cx| {
                let focus = cx.focus_handle().tab_stop(true);
                let clicks = cx.new(|_| 0);
                let pane = cx.new(|cx| {
                    let (child_focus, clicks) = (focus.clone(), clicks.clone());
                    let mut pane =
                        PaneFloating::new("Utility", window, cx).with_content(move |_, _| {
                            let clicks = clicks.clone();
                            div()
                                .id("real-child")
                                .track_focus(&child_focus)
                                .w(px(100.))
                                .h(px(380.))
                                .bg(rgb(0x326598))
                                .on_click(move |_, _, cx| clicks.update(cx, |count, _| *count += 1))
                                .child("Child")
                        });
                    pane.set_titlebar_inset(px(42.), window, cx);
                    pane
                });
                let events = cx.new(|_| Vec::new());
                let sub = events.update(cx, |_, cx| {
                    cx.subscribe(&pane, |trace, _, event, _| trace.push(event.0))
                });
                let content = pane.clone();
                let root = cx
                    .new(|cx| ModalRoot::new(window, cx).with_content(move |_, _| content.clone()));
                (root, (pane, focus, clicks, events, sub))
            });
        let mut profile = StyleProfile::tweeq(NumberPalette::default());
        let surface = rgb(0x667a37);
        let collapsed = rgb(0x883568);
        profile.colors.dialog = surface.into();
        profile.colors.primary = collapsed.into();
        profile.metrics.button_height = px(32.);
        view.update(|window, cx| StyleProfile::apply(window, cx, Some(profile)));
        let expected = FloatingPosition::default();
        let measured = ink(&mut view, surface.into()).expect("floating surface");
        assert_eq!(
            measured,
            Bounds::new(
                point(px((width - 400.).max(0.)), px(42.)),
                size(px(width.min(400.)), px(400.))
            )
        );
        assert_eq!(cx.read(|cx| pane.read(cx).position()), expected);
        let child = ink(&mut view, rgb(0x326598).into())
            .expect("floating child")
            .center();
        click(&mut view, child);
        assert_eq!(cx.read(|cx| *clicks.read(cx)), 1);
        let outside = point(child.x, measured.bottom() + px(2.));
        view.update(|window, cx| {
            window.draw(cx).clear(cx);
            let quad = window
                .painted_quads()
                .into_iter()
                .find(|quad| quad.background == rgb(0x326598).into())
                .expect("partially visible host child");
            let outside = outside.scale(window.scale_factor());
            assert!(quad.bounds.contains(&outside));
            assert!(!quad.content_mask.bounds.contains(&outside));
        });
        click(&mut view, outside);
        assert_eq!(cx.read(|cx| *clicks.read(cx)), 1);
        view.update(|window, cx| window.focus(&focus, cx));
        let minimized = FloatingPosition::TopRight(Minimized, Extent(px(400.)));
        view.update(|window, cx| {
            pane.update(cx, |pane, cx| pane.set_position(minimized, window, cx))
        });
        assert!(ink(&mut view, rgb(0x326598).into()).is_none());
        view.update(|window, cx| {
            assert!(!focus.is_rendered(window) && !focus.is_focused(window));
            assert_eq!(pane.read(cx).position(), minimized);
            assert!(events.read(cx).is_empty());
        });
        click(&mut view, child);
        let advance = |view: &mut VisualTestContext, millis| {
            view.executor()
                .advance_clock(std::time::Duration::from_millis(millis));
            view.update(|window, cx| {
                window.simulate_next_frame(cx);
                window.draw(cx).clear(cx);
            });
        };
        advance(&mut view, 75);
        view.update(|window, _| {
            let target: Hsla = collapsed.into();
            assert!(window.painted_quads().into_iter().any(|quad| {
                quad.bounds.size.width == px(32.).scale(window.scale_factor())
                    && quad.background.as_solid().is_some_and(|color| {
                        color.h == target.h
                            && color.s == target.s
                            && color.l == target.l
                            && color.a > 0.
                            && color.a < 1.
                    })
            }));
        });
        advance(&mut view, 75);
        let strip = ink(&mut view, collapsed.into()).expect("minimized strip");
        assert_eq!(strip.size.width, px(32.));
        click(&mut view, strip.center());
        cx.read(|cx| {
            assert_eq!(*clicks.read(cx), 1);
            assert_eq!(pane.read(cx).position(), expected);
            assert_eq!(events.read(cx).as_slice(), [expected]);
        });
        view.update(|window, cx| window.draw(cx).clear(cx));
        advance(&mut view, 150);
        assert_eq!(ink(&mut view, surface.into()), Some(measured));
    }
}

#[test]
fn command_palette_uses_host_recent_ids_and_closes_before_executing() {
    let cx = &mut TestAppContext::single();
    let (mut visible, root, (palette, trigger, calls, _subscription)) =
        open(cx, size(px(600.), px(500.)), |window, cx| {
            let palette = cx.new(|cx| {
                CommandPalette::new(window, cx).with_actions(
                    [
                        CommandAction::new("open", "Open File")
                            .with_icon("↗")
                            .with_shortcut("Ctrl+O"),
                        CommandAction::new("save", "Save Project"),
                        CommandAction::new("ja", "日本語編集"),
                    ]
                    .into_iter()
                    .chain(
                        (0..12)
                            .map(|n| CommandAction::new(format!("c{n}"), format!("Utility {n}"))),
                    ),
                )
            });
            let trigger = cx.focus_handle().tab_stop(true);
            let calls = cx.new(|_| Vec::<SharedString>::new());
            let sub = calls.update(cx, |_, cx| {
                cx.subscribe_in(&palette, window, |calls, view, event, window, cx| {
                    assert!(!view.read(cx).is_open());
                    assert!(!view.update(cx, |palette, cx| palette.open(&[], window, cx)));
                    calls.push(event.0.clone());
                })
            });
            let (content, host_focus) = (palette.clone(), trigger.clone());
            let root = cx.new(|cx| {
                ModalRoot::new(window, cx).with_content(move |_, _| {
                    div()
                        .id("host-content")
                        .size_full()
                        .track_focus(&host_focus)
                        .child(content.clone())
                })
            });
            (root, (palette, trigger, calls, sub))
        });
    visible.update(|window, cx| window.focus(&trigger, cx));
    let show = |visible: &mut VisualTestContext, recent: &[SharedString]| {
        visible.update(|window, cx| {
            assert!(palette.update(cx, |palette, cx| palette.open(recent, window, cx)));
        });
        visible.run_until_parked();
    };
    show(&mut visible, &[]);
    visible.simulate_keystrokes("enter");
    assert!(cx.read(|cx| palette.read(cx).is_open() && calls.read(cx).is_empty()));
    visible.simulate_input("opf");
    visible.simulate_input("zzz");
    visible.simulate_keystrokes("down enter");
    assert!(cx.read(|cx| palette.read(cx).is_open() && calls.read(cx).is_empty()));
    visible.simulate_keystrokes("ctrl-a");
    visible.simulate_input("opf");
    visible.update(|window, cx| {
        let mut input = ElementInputHandler::new(Bounds::default(), palette.clone());
        input.replace_and_mark_text_in_range(Some(0..3), "日本語", Some(3..3), window, cx);
    });
    visible.simulate_keystrokes("enter");
    assert!(cx.read(|cx| palette.read(cx).is_open() && calls.read(cx).is_empty()));
    let mut style = StyleProfile::tweeq(NumberPalette::default());
    let surface = rgb(0x39617d);
    let selection = rgb(0x874853);
    style.colors.popover = surface.into();
    style.colors.list_selected = selection.into();
    style.metrics.list_row = px(30.);
    style.metrics.input_height = px(32.);
    visible.update(|window, cx| StyleProfile::apply(window, cx, Some(style)));
    let bounds = ink(&mut visible, surface.into()).expect("open palette after a live theme change");
    assert_eq!(
        (bounds.left(), bounds.top(), bounds.size.width),
        (px(100.), px(100.), px(400.))
    );
    visible.update(|window, cx| {
        let mut input = ElementInputHandler::new(Bounds::default(), palette.clone());
        assert_eq!(input.marked_text_range(window, cx), Some(0..3));
        input.replace_text_in_range(None, "opf", window, cx);
    });
    visible.simulate_keystrokes("enter enter");
    assert_eq!(
        cx.read(|cx| calls.read(cx).clone()),
        [SharedString::from("open")]
    );
    visible.update(|window, _| assert!(trigger.is_focused(window)));

    let recent: Vec<SharedString> = ["unknown", "save", "save", "open"]
        .into_iter()
        .map(SharedString::from)
        .chain((0..12).map(|n| format!("c{n}").into()))
        .collect();
    show(&mut visible, &recent);
    assert_eq!(
        ink(&mut visible, selection.into()).unwrap().size.height,
        px(30.)
    );
    visible.simulate_keystrokes("up enter");
    assert_eq!(
        cx.read(|cx| calls.read(cx).last().cloned()),
        Some("c7".into())
    );
    show(&mut visible, &recent);
    let second = ink(&mut visible, selection.into()).unwrap().center() + point(px(0.), px(30.));
    visible.simulate_mouse_move(second, None, Modifiers::none());
    visible.simulate_keystrokes("enter");
    assert_eq!(
        cx.read(|cx| calls.read(cx).last().cloned()),
        Some("open".into())
    );
    show(&mut visible, &recent);
    visible.simulate_keystrokes("escape");
    visible.update(|window, cx| {
        assert!(trigger.is_focused(window));
        assert!(!palette.read(cx).is_open());
    });
    show(&mut visible, &recent);
    let (bottom, top) = visible.update(|window, cx| {
        let bottom = cx.new(|cx| PaneModal::new("Bottom", cx));
        let top = cx.new(|cx| PaneModal::new("Top", cx));
        root.update(cx, |root, cx| {
            assert!(root.open(bottom.clone(), None, window, cx));
            assert!(root.open(top.clone(), None, window, cx));
        });
        assert!(!palette.update(cx, |palette, cx| palette.open(&recent, window, cx)));
        (bottom, top)
    });
    visible.run_until_parked();
    visible.update(|window, cx| {
        assert!(!palette.read(cx).is_open());
        assert!(!palette.update(cx, |palette, cx| palette.open(&recent, window, cx)));
        assert_eq!(calls.read(cx).len(), 3);
    });
    visible.simulate_keystrokes("ctrl-p escape");
    visible.run_until_parked();
    cx.read(|cx| {
        assert!(!top.read(cx).is_open() && bottom.read(cx).is_open());
        assert!(!palette.read(cx).is_open());
        assert_eq!(calls.read(cx).len(), 3);
    });
}
