#![cfg(windows)]

use gpui::{
    App, AppContext as _, Bounds, Context, Entity, Modifiers, Pixels, Point, Render, ScrollDelta,
    ScrollEvent, ScrollSource, Subscription, TestAppContext, TouchPhase, VisualTestContext, Window,
    WindowBounds, WindowOptions, div, point, prelude::*, px, rgb, size,
};
use tweeq_gpui::{Button, NumberPalette, Ruler, RulerTick, StyleProfile, Timeline, TimelineEvent};

#[derive(Default)]
struct Trace {
    clip_clicks: usize,
    ruler_clicks: usize,
    parent_scrolls: usize,
    zoom: Vec<TimelineEvent>,
}

struct Host {
    ruler: Entity<Ruler>,
    timeline: Entity<Timeline>,
    trace: Entity<Trace>,
    _zoom: Subscription,
}

fn ruler_color() -> gpui::Hsla {
    rgb(0x1a5a79).into()
}

fn timeline_color() -> gpui::Hsla {
    rgb(0x524321).into()
}

fn clip_color() -> gpui::Hsla {
    rgb(0x87265c).into()
}

impl Host {
    fn new(window: &Window, cx: &mut Context<Self>) -> Self {
        let trace = cx.new(|_| Trace::default());
        let ruler = cx.new(|cx| {
            let state = trace.clone();
            let mut ruler = Ruler::new(10. ..=30., window, cx)
                .unwrap()
                .with_ticks([RulerTick {
                    value: 17.5,
                    label: Some("A custom tick".into()),
                    opacity: 0.4,
                }])
                .with_content(move |layout, _, _| {
                    let x = layout.position(20.).unwrap();
                    assert_eq!(
                        (layout.width(), x, layout.value_at(x)),
                        (px(200.), px(100.), Some(20.))
                    );
                    div().absolute().left(x).top(px(0.)).child(
                        Button::new("ruler-child", "Note").render(NumberPalette::default(), {
                            let state = state.clone();
                            move |_, _, cx| state.update(cx, |state, _| state.ruler_clicks += 1)
                        }),
                    )
                });
            ruler.set_palette(
                NumberPalette {
                    background: ruler_color(),
                    ..Default::default()
                },
                cx,
            );
            ruler
        });
        let timeline = cx.new(|cx| {
            let state = trace.clone();
            let mut timeline =
                Timeline::new(0. ..120., window, cx)
                    .unwrap()
                    .with_content(move |layout, _, _| {
                        div().children(
                            layout.place_interval(
                                1. ..3.,
                                Button::new("clip", "Host clip")
                                    .render(
                                        NumberPalette {
                                            focus: clip_color(),
                                            ..Default::default()
                                        },
                                        {
                                            let state = state.clone();
                                            move |_, _, cx| {
                                                state.update(cx, |state, _| state.clip_clicks += 1)
                                            }
                                        },
                                    )
                                    .w_full(),
                            ),
                        )
                    });
            timeline.set_palette(
                NumberPalette {
                    background: timeline_color(),
                    ..Default::default()
                },
                cx,
            );
            timeline
        });
        let zoom = trace.update(cx, |_, cx| {
            cx.subscribe(&timeline, |trace, _, event, _| trace.zoom.push(*event))
        });
        Self {
            ruler,
            timeline,
            trace,
            _zoom: zoom,
        }
    }
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("parent-scroll")
            .size_full()
            .px(px(24.))
            .py(px(12.))
            .flex()
            .flex_col()
            .gap(px(12.))
            .on_scroll(cx.listener(|this, _: &ScrollEvent, _, cx| {
                this.trace.update(cx, |trace, _| trace.parent_scrolls += 1);
            }))
            .child(div().w(px(200.)).child(self.ruler.clone()))
            .child(div().w(px(480.)).child(self.timeline.clone()))
    }
}

fn open(
    cx: &mut TestAppContext,
) -> (
    VisualTestContext,
    Entity<Host>,
    Entity<Timeline>,
    Entity<Trace>,
) {
    let (window, host) = cx.update(|cx| {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                point(px(0.), px(0.)),
                size(px(560.), px(250.)),
            ))),
            ..Default::default()
        };
        #[cfg(feature = "kit")]
        {
            gpui_kit::init(cx);
            gpui_kit::open_window(options, cx, |window, cx| cx.new(|cx| Host::new(window, cx)))
                .unwrap()
        }
        #[cfg(not(feature = "kit"))]
        {
            let handle = cx
                .open_window(options, |window, cx| cx.new(|cx| Host::new(window, cx)))
                .unwrap();
            (handle.into(), handle.entity(cx).unwrap())
        }
    });
    let (timeline, trace) = cx.read(|cx| {
        let host = host.read(cx);
        (host.timeline.clone(), host.trace.clone())
    });
    let mut visual = VisualTestContext::from_window(window, cx);
    visual.update(|window, cx| window.draw(cx).clear(cx));
    (visual, host, timeline, trace)
}

fn locate(window: &mut VisualTestContext, color: gpui::Hsla) -> Point<Pixels> {
    window.update(|window, _| {
        let origin = window
            .painted_quads()
            .iter()
            .find(|quad| quad.background == color.into())
            .unwrap()
            .bounds
            .origin;
        let scale = window.scale_factor();
        point(px(origin.x.as_f32() / scale), px(origin.y.as_f32() / scale))
    })
}

fn wheel(window: &mut VisualTestContext, position: Point<Pixels>, x: f32, y: f32, alt: bool) {
    window.simulate_event(ScrollEvent {
        position,
        delta: ScrollDelta::Pixels(point(px(x), px(y))),
        modifiers: Modifiers {
            alt,
            ..Modifiers::none()
        },
        touch_phase: TouchPhase::Moved,
        source: ScrollSource::Pointer,
    });
    window.run_until_parked();
}

fn advance(window: &mut VisualTestContext, ms: u64) {
    window
        .executor()
        .advance_clock(std::time::Duration::from_millis(ms));
    window.run_until_parked();
}

#[test]
fn public_slots_are_positioned_clipped_and_clickable_after_pan_and_zoom() {
    let cx = &mut TestAppContext::single();
    let (mut window, _, timeline, trace) = open(cx);
    let ruler = locate(&mut window, ruler_color());
    let body = locate(&mut window, timeline_color());
    window.simulate_click(ruler + point(px(112.), px(12.)), Modifiers::none());
    window.simulate_click(body + point(px(130.), px(12.)), Modifiers::none());
    cx.read(|cx: &App| {
        assert_eq!(trace.read(cx).ruler_clicks, 1);
        assert_eq!(trace.read(cx).clip_clicks, 1);
        let view = timeline.read(cx).view();
        assert_eq!(view.visible_frame_range(), 0. ..8.);
        assert_eq!(view.frame_to_x(2.), 120.);
        assert_eq!(view.interval_width(1. ..3.), Some(120.));
    });

    let anchor = body + point(px(180.), px(42.));
    wheel(&mut window, anchor, -120., 0., false);
    assert_eq!(
        cx.read(|cx| timeline.read(cx).view().view_range()),
        2. ..10.
    );
    window.update(|window, cx| {
        let gradient = gpui::linear_gradient(
            90.,
            gpui::linear_color_stop(ruler_color(), 0.),
            gpui::linear_color_stop(timeline_color(), 1.),
        );
        let mut profile = StyleProfile::tweeq(NumberPalette::default());
        profile.colors.input = gradient;
        profile.metrics.input_height = px(32.);
        StyleProfile::apply(window, cx, Some(profile));
        window.draw(cx).clear(cx);
        let scale = window.scale_factor();
        let quads = window.painted_quads();
        for width in [px(200.), px(480.)] {
            assert!(quads.iter().any(|quad| {
                quad.background == gradient && quad.bounds.size.width == width.scale(scale)
            }));
        }
        let clip = quads
            .iter()
            .find(|quad| quad.background == clip_color().into())
            .expect("the visible half of the host clip is painted");
        let left = body.x.scale(window.scale_factor());
        assert!(clip.bounds.left() < left && left < clip.bounds.right());
        assert_eq!(clip.content_mask.bounds.left(), left);
    });
    window.simulate_click(body + point(px(-10.), px(12.)), Modifiers::none());
    assert_eq!(cx.read(|cx| trace.read(cx).clip_clicks), 1);
    window.simulate_click(body + point(px(30.), px(12.)), Modifiers::none());
    window.simulate_click(body + point(px(130.), px(12.)), Modifiers::none());
    assert_eq!(cx.read(|cx| trace.read(cx).clip_clicks), 2);

    wheel(&mut window, anchor, 0., -30., false);
    assert_eq!(cx.read(|cx| trace.read(cx).parent_scrolls), 1);
    assert_eq!(
        cx.read(|cx| timeline.read(cx).view().view_range()),
        2. ..10.
    );
    let zoom_delta = ((1.5_f64).ln() / (1.003_f64).ln()) as f32;
    wheel(&mut window, anchor, 0., zoom_delta, true);
    cx.read(|cx| {
        let view = timeline.read(cx).view();
        assert!((view.pixels_per_frame() - 90.).abs() < 1e-4);
        assert!((view.view_range().start - 3.).abs() < 1e-5);
        assert!((view.frame_to_x(5.) - 180.).abs() < 1e-5);
    });
    window.simulate_click(body + point(px(30.), px(12.)), Modifiers::none());
    assert_eq!(cx.read(|cx| trace.read(cx).clip_clicks), 2);
    advance(&mut window, 300);
    timeline.update(cx, |timeline, cx| timeline.show_range(10. ..24., cx));
    cx.read(|cx| {
        let view = timeline.read(cx).view();
        assert!((view.view_range().start - 10.).abs() < 1e-6);
        assert!((view.view_range().end - 24.).abs() < 1e-6);
    });
    timeline.update(cx, |timeline, cx| timeline.center_frame(20., cx));
    assert!((cx.read(|cx| timeline.read(cx).view().frame_to_x(20.)) - 240.).abs() < 1e-5);
}

#[test]
fn wheel_zoom_settles_once_and_is_invalidated_by_host_changes_or_close() {
    let cx = &mut TestAppContext::single();
    let (mut window, _host, timeline, trace) = open(cx);
    let body = locate(&mut window, timeline_color());
    let anchor = body + point(px(180.), px(42.));
    wheel(&mut window, anchor, 0., 30., true);
    advance(&mut window, 200);
    wheel(&mut window, anchor, 0., 30., true);
    advance(&mut window, 299);
    cx.read(|cx| {
        assert!(matches!(
            trace.read(cx).zoom.as_slice(),
            [
                TimelineEvent::ZoomChanged { .. },
                TimelineEvent::ZoomChanged { .. },
            ]
        ))
    });
    advance(&mut window, 1);
    advance(&mut window, 500);
    cx.read(|cx| {
        assert!(matches!(
            trace.read(cx).zoom.as_slice(),
            [
                TimelineEvent::ZoomChanged { .. },
                TimelineEvent::ZoomChanged { .. },
                TimelineEvent::ZoomFinished { .. },
            ]
        ))
    });

    timeline.update(cx, |timeline, cx| timeline.zoom_at(px(180.), 100., cx));
    wheel(&mut window, anchor, 0., 300., true);
    advance(&mut window, 400);
    assert_eq!(cx.read(|cx| trace.read(cx).zoom.len()), 3);

    wheel(&mut window, anchor, 0., -30., true);
    timeline.update(cx, |timeline, cx| {
        timeline.set_frame_range(0. ..100., cx).unwrap()
    });
    advance(&mut window, 400);
    cx.read(|cx| {
        assert!(matches!(
            &trace.read(cx).zoom[3..],
            [
                TimelineEvent::ZoomChanged { .. },
                TimelineEvent::ZoomCancelled,
            ]
        ))
    });

    wheel(&mut window, anchor, 0., -30., true);
    window.update(|window, _| window.remove_window());
    advance(&mut window, 400);
    cx.read(|cx| {
        assert!(matches!(
            &trace.read(cx).zoom[5..],
            [
                TimelineEvent::ZoomChanged { .. },
                TimelineEvent::ZoomCancelled,
            ]
        ))
    });
}
