#![cfg(windows)]

#[path = "../src/capture_check.rs"]
mod capture_check;
#[path = "../src/model.rs"]
mod model;

#[allow(dead_code)]
mod windows {
    include!("../src/windows.rs");

    mod selection_ui {
        use super::*;
        use gpui::{Hsla, Modifiers, Point, Quad, TestAppContext, VisualTestContext, point};

        const A: &str = "A";
        const ENABLED: &str = "Enabled";
        const C: &str = "C";
        const OTHER: &str = "Other flag";
        const COLOR_A: &str = "Color A · S 25%";
        const COLOR_B: &str = "Color B · S 50%";

        fn open_gallery_at_height(
            cx: &mut TestAppContext,
            height: Pixels,
            labels: &[&str],
        ) -> (Entity<Panel>, VisualTestContext, Vec<Point<Pixels>>) {
            let (handle, panel) = cx.update(|cx| {
                let options = WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                        point(px(0.), px(0.)),
                        size(px(480.), height),
                    ))),
                    ..Default::default()
                };
                #[cfg(feature = "kit")]
                {
                    gpui_kit::init(cx);
                    gpui_kit::open_window(options, cx, |window, cx| {
                        cx.new(|cx| Panel::new(window, false, cx))
                    })
                    .unwrap()
                }
                #[cfg(not(feature = "kit"))]
                {
                    let window = cx
                        .open_window(options, |window, cx| {
                            cx.new(|cx| Panel::new(window, false, cx))
                        })
                        .unwrap();
                    (window.into(), window.root(cx).unwrap())
                }
            });
            let mut window = VisualTestContext::from_window(handle, cx);
            let tints =
                [0x126f82, 0x924d2b, 0x927025, 0x297c45].map(|rgb24| Hsla::from(rgb(rgb24)));
            panel.update(&mut window, |panel, cx| {
                // Locate the real rendered fields without fixed coordinates or text metrics.
                for (&label, tint) in labels.iter().zip(tints) {
                    example(panel, label).view.set_palette(
                        NumberPalette {
                            background: tint,
                            focus: tint,
                            ..panel.palette()
                        },
                        cx,
                    );
                }
            });
            window.run_until_parked();
            let section = match labels[0] {
                "Timecode · 24 fps" => "Time and easing",
                "Vec" => "Coordinates and dimensions",
                "Dropdown" => "Dropdown",
                _ => "Multiple selection",
            };
            let top = window.debug_bounds(section).unwrap().top();
            let viewport = window.debug_bounds("gallery-scroll").unwrap();
            window.update(|window, cx| {
                panel
                    .read(cx)
                    .scroll
                    .set_offset(point(px(0.), viewport.top() + px(16.) - top));
                window.refresh();
            });
            window.run_until_parked();
            let points = window.update(|window, _| {
                let quads = window.painted_quads();
                labels
                    .iter()
                    .zip(tints)
                    .map(|(label, tint)| {
                        let field = quads
                            .iter()
                            .filter(|quad| quad.background == tint.into())
                            // For compound controls, start at the leftmost matching field.
                            .min_by(|a, b| {
                                a.bounds
                                    .origin
                                    .x
                                    .as_f32()
                                    .total_cmp(&b.bounds.origin.x.as_f32())
                            })
                            .unwrap_or_else(|| panic!("missing painted field: {label}"));
                        let center = field.bounds.center();
                        let scale = window.scale_factor();
                        point(px(center.x.as_f32() / scale), px(center.y.as_f32() / scale))
                    })
                    .collect()
            });
            (panel, window, points)
        }

        fn open_gallery(
            cx: &mut TestAppContext,
            labels: &[&str],
        ) -> (Entity<Panel>, VisualTestContext, Vec<Point<Pixels>>) {
            open_gallery_at_height(cx, px(570.), labels)
        }

        fn example<'a>(panel: &'a Panel, label: &str) -> &'a Example {
            panel
                .examples
                .iter()
                .find(|example| example.label == label)
                .unwrap()
        }

        fn click(window: &mut VisualTestContext, point: Point<Pixels>, modifiers: Modifiers) {
            window.simulate_mouse_move(point, None, modifiers);
            window.simulate_click(point, modifiers);
        }

        fn selected(panel: &Entity<Panel>, cx: &TestAppContext, labels: &[&'static str]) {
            cx.read(|cx| {
                let selection = panel.read(cx).selection.read(cx);
                assert_eq!(
                    selection.selected(),
                    labels
                        .iter()
                        .copied()
                        .map(ParamId::from_static)
                        .collect::<Vec<_>>()
                );
            });
        }

        fn outline_at(
            quads: &[Quad],
            point: Point<Pixels>,
            color: Hsla,
            scale: f32,
        ) -> Option<f32> {
            quads
                .iter()
                .find(|quad| {
                    quad.border_color == color && quad.bounds.contains(&point.scale(scale))
                })
                .map(|quad| quad.border_widths.top.as_f32() / scale)
        }

        fn ctrl() -> Modifiers {
            Modifiers {
                control: true,
                ..Modifiers::none()
            }
        }

        #[test]
        fn ctrl_and_shift_click_change_the_painted_anchor() {
            let cx = &mut TestAppContext::single();
            let (panel, mut window, points) = open_gallery(cx, &[A, ENABLED, OTHER, C]);
            let [a, enabled, other, c] = points[..] else {
                unreachable!()
            };
            assert!(a.x < c.x && a.y < c.y && a.y == enabled.y && other.y == c.y);
            let focus = cx.read(|cx| panel.read(cx).palette().focus);

            click(&mut window, a, ctrl());
            selected(&panel, &window, &[A]);
            click(
                &mut window,
                c,
                Modifiers {
                    shift: true,
                    ..Modifiers::none()
                },
            );
            selected(&panel, &window, &[A, OTHER, ENABLED, C]);
            window.update(|window, cx| {
                assert!(panel.read(cx).focus.is_focused(window));
                let quads = window.painted_quads();
                let scale = window.scale_factor();
                for point in [a, enabled, other] {
                    assert_eq!(
                        outline_at(&quads, point, focus.opacity(0.56), scale),
                        Some(1.)
                    );
                }
                assert_eq!(outline_at(&quads, c, focus, scale), Some(2.));
            });

            click(&mut window, c, ctrl());
            selected(&panel, &window, &[A, OTHER, ENABLED]);
            window.update(|window, _| {
                let quads = window.painted_quads();
                let scale = window.scale_factor();
                assert_eq!(outline_at(&quads, enabled, focus, scale), Some(2.));
                assert_eq!(outline_at(&quads, c, focus, scale), None);
                assert_eq!(outline_at(&quads, c, focus.opacity(0.56), scale), None);
            });
        }

        #[test]
        fn mixed_expression_preview_cancel_commit_undo_redo() {
            let cx = &mut TestAppContext::single();
            let (panel, mut window, points) = open_gallery(cx, &[A, ENABLED, C]);
            let values = || {
                cx.read(|cx| {
                    let panel = panel.read(cx);
                    (
                        example(panel, A).model.read(cx).number(),
                        example(panel, ENABLED).model.read(cx).boolean(),
                        example(panel, C).model.read(cx).number(),
                    )
                })
            };
            for &point in &points {
                click(&mut window, point, ctrl());
            }
            selected(&panel, &window, &[A, ENABLED, C]);
            click(&mut window, points[0], Modifiers::none());
            window
                .update(|window, cx| assert!(example(panel.read(cx), A).view.focused(window, cx)));
            assert_eq!(values(), (10., false, 20.));

            window.simulate_keystrokes("enter end ctrl-a");
            window.simulate_input("x*2+i");
            assert_eq!(values(), (20., false, 42.));
            window.update(|window, cx| {
                let mut profile = StyleProfile::tweeq(panel.read(cx).palette());
                profile.metrics.input_height = px(32.);
                StyleProfile::apply(window, cx, Some(profile));
            });
            window.run_until_parked();
            assert_eq!(values(), (20., false, 42.));
            selected(&panel, &window, &[A, ENABLED, C]);
            window.simulate_keystrokes("escape");
            assert_eq!(values(), (10., false, 20.));
            selected(&panel, &window, &[A, ENABLED, C]);
            panel.update(&mut window, |panel, _| {
                assert!(panel.history.undo().is_none())
            });

            window.simulate_keystrokes("enter");
            window.simulate_input("x*2+i");
            assert_eq!(values(), (20., false, 42.));
            window.simulate_keystrokes("enter");
            cx.read(|cx| {
                let panel = panel.read(cx);
                assert_eq!(example(panel, ENABLED).model.read(cx).status, "Ready");
                for label in [A, C] {
                    assert_eq!(example(panel, label).model.read(cx).status, "Commit");
                }
            });
            window.simulate_keystrokes("ctrl-z");
            assert_eq!(values(), (10., false, 20.));
            panel.update(&mut window, |panel, _| {
                assert!(panel.history.undo().is_none())
            });
            window.simulate_keystrokes("ctrl-shift-z");
            assert_eq!(values(), (20., false, 42.));
        }

        #[test]
        fn selected_colors_restore_both_values_on_escape_from_hex() {
            let cx = &mut TestAppContext::single();
            // shortcut: TestWindow has no HWND for swatch capture; use HEX until drag can be simulated.
            let (panel, mut window, points) = open_gallery(cx, &[COLOR_A, COLOR_B]);
            let colors = || {
                cx.read(|cx| {
                    let panel = panel.read(cx);
                    [COLOR_A, COLOR_B].map(|label| example(panel, label).model.read(cx).color())
                })
            };
            let initial = colors();
            assert_ne!(initial[0], initial[1]);
            for &point in &points {
                click(&mut window, point, ctrl());
            }
            selected(&panel, &window, &[COLOR_A, COLOR_B]);
            click(&mut window, points[0], Modifiers::none());
            window.simulate_input("00ff00");
            assert_eq!(colors(), [[0., 1., 0., 1.]; 2]);
            window.simulate_keystrokes("escape");
            assert_eq!(colors(), initial);
            panel.update(&mut window, |panel, _| {
                assert!(panel.history.undo().is_none())
            });
        }

        #[test]
        fn timecode_text_reaches_preview_and_host_commit() {
            const FILM: &str = "Timecode · 24 fps";
            const VIDEO: &str = "Timecode · 30 fps";
            let cx = &mut TestAppContext::single();
            let (panel, mut window, points) = open_gallery_at_height(cx, px(1400.), &[FILM]);
            let state = |label| {
                cx.read(|cx| {
                    let model = example(panel.read(cx), label).model.read(cx);
                    (model.number(), model.status, model.undo.last().cloned())
                })
            };
            assert_eq!(state(FILM), (1476., "Ready", None));
            click(&mut window, points[0], Modifiers::none());
            window.update(|window, cx| {
                assert!(example(panel.read(cx), FILM).view.focused(window, cx));
                #[cfg(feature = "kit")]
                let mut profile = kit_style::kit_profile(cx.theme(), window.rem_size());
                #[cfg(not(feature = "kit"))]
                let mut profile = {
                    let mut style = StyleProfile::tweeq(panel.read(cx).palette());
                    style.font = Some("Segoe UI".into());
                    style.text_size = px(16.);
                    style.line_height = px(22.);
                    style.metrics.input_height = px(32.);
                    style
                };
                profile.colors.ring = rgb(0x813c72).into();
                let label = profile.measure_text(FILM, window);
                assert!(label > px(95.));
                let ring = profile.colors.ring;
                let gap = profile.metrics.gap;
                StyleProfile::apply(window, cx, Some(profile));
                window.draw(cx).clear(cx);
                let field = window
                    .painted_quads()
                    .into_iter()
                    .find(|quad| quad.border_color == ring)
                    .expect("the focused Timecode outline");
                let left = px(field.bounds.left().as_f32() / window.scale_factor());
                let original_left = points[0].x - px(112.);
                assert!(
                    left >= original_left + label - px(97.) + gap - px(9.),
                    "Timecode outline {left:?}, Tweeq left {original_left:?}, measured label {label:?}"
                );
            });
            window.simulate_keystrokes("enter");
            assert_eq!(state(FILM), (1476., "Begin", None));
            window.simulate_input("1.5s");
            assert_eq!(state(FILM), (36., "Preview", None));
            window.simulate_keystrokes("enter");
            assert_eq!(
                state(FILM),
                (36., "Commit", Some(ParamValue::Number(1476.)))
            );

            window.simulate_keystrokes("tab");
            window.update(|window, cx| {
                assert!(example(panel.read(cx), VIDEO).view.focused(window, cx))
            });
            // The gallery starts this example at 30, so step away before testing the round trip.
            window.simulate_keystrokes("alt-down enter");
            assert_eq!(state(VIDEO), (29., "Begin", Some(ParamValue::Number(30.))));
            window.simulate_input("1:00");
            assert_eq!(
                state(VIDEO),
                (30., "Preview", Some(ParamValue::Number(30.)))
            );
            window.simulate_keystrokes("enter");
            assert_eq!(state(VIDEO), (30., "Commit", Some(ParamValue::Number(29.))));
        }

        #[test]
        fn vector_text_commits_only_the_tabbed_component() {
            let cx = &mut TestAppContext::single();
            let (panel, mut window, points) = open_gallery_at_height(cx, px(1400.), &["Vec"]);
            let model = cx.read(|cx| example(panel.read(cx), "Vec").model.clone());
            let initial = cx.read(|cx| model.read(cx).vector());
            assert_eq!(initial.as_slice(), [1., 2., 3.]);
            click(&mut window, points[0], Modifiers::none());
            window.simulate_keystrokes("tab enter");
            cx.read(|cx| assert_eq!(model.read(cx).status, "Begin"));
            window.simulate_input("2.5");
            cx.read(|cx| {
                assert_eq!(model.read(cx).status, "Preview");
                assert_eq!(model.read(cx).vector().as_slice(), [1., 2.5, 3.]);
            });
            window.update(|window, cx| {
                let mut profile = StyleProfile::tweeq(panel.read(cx).palette());
                profile.metrics.input_height = px(32.);
                profile.metrics.grouped_gap = px(4.);
                StyleProfile::apply(window, cx, Some(profile));
            });
            window.run_until_parked();
            window.simulate_keystrokes("enter");
            cx.read(|cx| {
                let model = model.read(cx);
                assert_eq!(model.status, "Commit");
                assert_eq!(model.vector().as_slice(), [1., 2.5, 3.]);
                assert_eq!(model.undo, [initial.into()]);
            });
        }

        #[test]
        fn shift_tab_to_dropdown_help_paints_and_blur_hides_tooltip() {
            let cx = &mut TestAppContext::single();
            let (panel, mut window, points) = open_gallery_at_height(cx, px(2200.), &["Dropdown"]);
            let border = Hsla::from(rgb(0xc02384));
            window.update(|window, cx| {
                window.activate_window();
                let panel = panel.read(cx);
                let palette = NumberPalette {
                    border,
                    ..panel.palette()
                };
                let tooltips = panel.tooltips.clone();
                tooltips.update(cx, |layer, cx| layer.set_palette(palette, cx));
            });
            let painted = |window: &mut VisualTestContext| {
                window.update(|window, cx| {
                    window.draw(cx).clear(cx);
                    window
                        .painted_quads()
                        .iter()
                        .any(|quad| quad.border_color == border)
                })
            };
            click(&mut window, points[0], Modifiers::none());
            window.update(|window, cx| {
                assert!(example(panel.read(cx), "Dropdown").view.focused(window, cx))
            });
            window.simulate_mouse_move(point(px(0.), px(0.)), None, Modifiers::none());
            window.simulate_keystrokes("shift-tab");
            window.update(|window, cx| assert!(panel.read(cx).help_focus.is_focused(window)));
            assert!(
                !painted(&mut window),
                "tooltip appeared before the focus delay"
            );
            window.run_until_parked();
            window
                .executor()
                .advance_clock(std::time::Duration::from_millis(200));
            window.run_until_parked();
            // The entrance starts when the tooltip is first drawn.
            window.update(|window, cx| window.draw(cx).clear(cx));
            window
                .executor()
                .advance_clock(std::time::Duration::from_millis(64));
            window.run_until_parked();
            assert!(painted(&mut window), "focused Keys tooltip was not painted");
            window.update(|window, cx| {
                window.blur(cx);
                // The first frame delivers focus-out; the next paints its effect.
                window.draw(cx).clear(cx);
                assert!(!panel.read(cx).help_focus.is_focused(window));
            });
            assert!(!painted(&mut window), "tooltip remained after focus left");

            let help = window.debug_bounds("dropdown-help-trigger").unwrap();
            click(&mut window, help.center(), Modifiers::none());
            window.run_until_parked();
            let popup = window.debug_bounds("dropdown-help-popup").unwrap();
            assert!(popup.intersects(&window.debug_bounds("picker Dropdown").unwrap()));
            let close = window.debug_bounds("dropdown-help-close").unwrap();
            click(&mut window, close.center(), Modifiers::none());
            window.run_until_parked();
            assert!(window.debug_bounds("dropdown-help-popup").is_none());
            let focus = cx.read(|cx| panel.read(cx).help_focus.clone());
            window.update(|window, cx| window.focus(&focus, cx));
            click(&mut window, help.center(), Modifiers::none());
            window.run_until_parked();
            assert!(window.debug_bounds("dropdown-help-popup").is_some());
            window.simulate_keystrokes("escape");
            window.run_until_parked();
            assert!(window.debug_bounds("dropdown-help-popup").is_none());
        }
    }
}
