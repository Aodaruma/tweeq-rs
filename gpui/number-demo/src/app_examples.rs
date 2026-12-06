use std::time::{Duration, Instant};

use gpui::{
    App, AppContext as _, Bounds, Context, Entity, Focusable as _, Hsla, KeyDownEvent, Pixels,
    Point, Render, SharedString, Subscription, Window, canvas, div, fill, point, prelude::*, px,
    rgb, size,
};
use tweeq_gpui::{
    Button, CommandAction, CommandPalette, FloatingPosition, NumberPalette, PaneFloating, PaneZui,
    Popover, PopoverPlacement, Ruler, StyleProfile, TitleBar, TweeqApp, ViewTransform,
};

use super::Panel;

const TOOLBAR: Pixels = px(42.);
const VIEW_MENU_ENTRANCE: Duration = Duration::from_millis(64);

fn view_menu_ease_out(progress: f32) -> f32 {
    if progress == 0. || progress == 1. {
        return progress;
    }
    // CSS ease-out: find the parameter of cubic-bezier(0, 0, .58, 1) at this time.
    let (mut low, mut high) = (0., 1.);
    for _ in 0..12 {
        let t = (low + high) * 0.5;
        if t * t * (1.74 - 0.74 * t) < progress {
            low = t;
        } else {
            high = t;
        }
    }
    let t = (low + high) * 0.5;
    t * t * (3. - 2. * t)
}

fn zui_hint_color(window: &Window, cx: &App, palette: NumberPalette) -> Hsla {
    StyleProfile::active(window, cx).map_or_else(|| palette.muted(), |style| style.colors.muted)
}

pub(super) struct AppExamples {
    panel: Entity<Panel>,
    commands: Entity<CommandPalette>,
    floating: Entity<PaneFloating>,
    zui: Entity<PaneZui>,
    show_floating: bool,
    show_zui: bool,
    menu: Option<(Point<Pixels>, Instant)>,
    position: FloatingPosition,
    recent: Vec<SharedString>,
    runs: usize,
    palette: NumberPalette,
    _subscriptions: [Subscription; 3],
}

impl AppExamples {
    pub(super) fn new(panel: Entity<Panel>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let palette = panel.read(cx).palette();
        let ruler = cx.new(|cx| Ruler::new(0. ..=100., window, cx).expect("fixed demo range"));
        let floating = cx.new(|cx| {
            let ruler = ruler.clone();
            let mut pane =
                PaneFloating::new("Floating workspace", window, cx).with_content(move |_, _| {
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(9.))
                        .child(ruler.clone())
                        .child(
                            canvas(
                                |_, _, _| (),
                                |bounds, (), window, _| {
                                    let guide = rgb(0x5a7a9a);
                                    window.paint_quad(fill(
                                        Bounds::new(
                                            point(bounds.left(), bounds.center().y),
                                            size(bounds.size.width, px(1.)),
                                        ),
                                        guide,
                                    ));
                                    window.paint_quad(fill(
                                        Bounds::new(
                                            point(bounds.center().x, bounds.top()),
                                            size(px(1.), bounds.size.height),
                                        ),
                                        guide,
                                    ));
                                },
                            )
                            .w_full()
                            .h(px(110.)),
                        )
                        .child("Resize an edge or corner. Shrink to the arrow to collapse.")
                });
            pane.set_titlebar_inset(TOOLBAR, window, cx);
            pane
        });
        let commands = cx.new(|cx| {
            CommandPalette::new(window, cx).with_actions([
                CommandAction::new("open-file", "Open File")
                    .with_icon("↗")
                    .with_shortcut("Ctrl+O"),
                CommandAction::new("save-project", "Save Project")
                    .with_icon("◇")
                    .with_shortcut("Ctrl+S"),
            ])
        });
        let clicks = cx.new(|_| 0);
        let zui = cx.new(|cx| {
            let panel = panel.clone();
            PaneZui::new(window, cx)
                .with_dots(true)
                .with_content(move |layout, window, cx| {
                    let style = StyleProfile::active(window, cx)
                        .cloned()
                        .unwrap_or_else(|| StyleProfile::tweeq(NumberPalette::default()));
                    let count = *clicks.read(cx);
                    let counter = clicks.clone();
                    div()
                        .size_full()
                        .child(
                            layout.place(
                                [40., 38.],
                                Button::new("zui-marker", format!("World marker · {count}"))
                                    .render_with_style(&style, move |_, window, cx| {
                                        counter.update(cx, |count, _| *count += 1);
                                        window.refresh();
                                    }),
                            ),
                        )
                        .child(
                            div()
                                .absolute()
                                .right(px(8.))
                                .bottom(px(8.))
                                .text_color(zui_hint_color(window, cx, panel.read(cx).palette()))
                                .child(format!(
                                    "{:.2}× · Middle / wheel to pan · Alt+wheel to zoom",
                                    layout.transform.scale
                                )),
                        )
                })
        });
        let invoked = cx.subscribe(&commands, |this, _, event, cx| {
            this.runs += 1;
            this.recent.retain(|id| id != &event.0);
            this.recent.insert(0, event.0.clone());
            this.recent.truncate(10);
            cx.notify();
        });
        let moved = cx.subscribe(&floating, |this, _, event, cx| {
            this.position = event.0;
            cx.notify();
        });
        let palette_changed = cx.observe(&panel, move |this, panel, cx| {
            let palette = panel.read(cx).palette();
            if this.palette != palette {
                this.palette = palette;
                this.commands
                    .update(cx, |view, cx| view.set_palette(palette, cx));
                this.floating
                    .update(cx, |view, cx| view.set_palette(palette, cx));
                this.zui
                    .update(cx, |view, cx| view.set_palette(palette, cx));
                ruler.update(cx, |view, cx| view.set_palette(palette, cx));
                cx.notify();
            }
        });
        Self {
            panel,
            commands,
            floating,
            zui,
            show_floating: false,
            show_zui: false,
            menu: None,
            position: FloatingPosition::default(),
            recent: Vec::new(),
            runs: 0,
            palette,
            _subscriptions: [invoked, moved, palette_changed],
        }
    }

    fn toggle_commands(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let code = &self.panel.read(cx).advanced.read(cx).code;
        if code.focus_handle(cx).contains_focused(window, cx) {
            return false;
        }
        self.commands.update(cx, |view, cx| {
            if view.is_open() {
                view.close(window, cx);
                true
            } else {
                view.open(&self.recent, window, cx)
            }
        })
    }
}

impl Render for AppExamples {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = StyleProfile::active(window, cx)
            .cloned()
            .unwrap_or_else(|| StyleProfile::tweeq(self.palette));
        let last = match self.recent.first().map(SharedString::as_ref) {
            Some("open-file") => "Open File",
            Some("save-project") => "Save Project",
            _ => "None",
        };
        let width = window.viewport_size().width;
        let floating_button = |id| {
            Button::new(
                id,
                if self.show_floating {
                    "Hide Floating"
                } else {
                    "Floating"
                },
            )
            .with_subtle(!self.show_floating)
            .render_with_style(
                &style,
                cx.listener(|this, _, window, cx| {
                    this.menu = None;
                    this.show_floating = !this.show_floating;
                    this.floating.update(cx, |pane, cx| {
                        if this.show_floating {
                            pane.set_position(this.position, window, cx);
                        } else {
                            pane.cancel_resize(window, cx);
                        }
                    });
                    cx.notify();
                }),
            )
        };
        let mut title = TitleBar::new("Tweeq")
            .with_palette(self.palette)
            .with_height(TOOLBAR)
            .with_icon(
                Button::new("view-menu", "◇")
                    .with_subtle(true)
                    .render_with_style(
                        &style,
                        cx.listener(|this, event: &gpui::ClickEvent, _, cx| {
                            this.menu = if this.menu.is_some() {
                                None
                            } else {
                                Some((event.position(), cx.background_executor().now()))
                            };
                            cx.notify();
                        }),
                    )
                    .aria_label("View menu")
                    .debug_selector(|| "gallery-view-menu".into()),
            )
            .with_right(
                Button::new("open-commands", "Commands")
                    .with_subtle(true)
                    .render_with_style(
                        &style,
                        cx.listener(|this, _, window, cx| {
                            this.menu = None;
                            this.toggle_commands(window, cx);
                            cx.notify();
                        }),
                    ),
            );
        if width >= px(400.) {
            title = title.with_left(floating_button("toggle-floating"));
        }
        if width >= px(600.) {
            title = title.with_center(
                div()
                    .truncate()
                    .child(format!("{last} · {} runs", self.runs)),
            );
        }
        let title_height = title.height_for(&style);
        let dismiss = cx.weak_entity();
        let expanded = self.panel.read(cx).expanded_example.is_some();
        let menu = self.menu.filter(|_| !expanded).map(|(at, opened)| {
            let anchor = Bounds::new(point(px(0.), px(0.)), size(px(45.), title_height));
            let elapsed = cx
                .background_executor()
                .now()
                .saturating_duration_since(opened);
            let opacity = if cx.reduce_motion() || elapsed >= VIEW_MENU_ENTRANCE {
                1.
            } else {
                window.request_animation_frame();
                view_menu_ease_out(elapsed.as_secs_f32() / VIEW_MENU_ENTRANCE.as_secs_f32())
            };
            Popover::new(anchor, PopoverPlacement::At(point(at.x, title_height)))
                .with_priority(3)
                .with_opacity(opacity)
                .light(
                    "view-menu-popover",
                    div()
                        .debug_selector(|| "gallery-view-menu-popup".into())
                        .p(px(6.))
                        .rounded(style.metrics.popover_radius)
                        .bg(style.colors.popover)
                        .border_1()
                        .border_color(style.colors.border)
                        .flex()
                        .flex_col()
                        .gap(style.metrics.grouped_gap)
                        .children((width < px(400.)).then(|| floating_button("menu-floating")))
                        .child(
                            Button::new(
                                "toggle-zui",
                                if self.show_zui {
                                    "Hide ZUI"
                                } else {
                                    "Show ZUI"
                                },
                            )
                            .with_subtle(true)
                            .render_with_style(
                                &style,
                                cx.listener(|this, _, window, cx| {
                                    this.zui
                                        .update(cx, |pane, cx| pane.cancel_navigation(window, cx));
                                    this.show_zui = !this.show_zui;
                                    this.menu = None;
                                    cx.notify();
                                }),
                            )
                            .debug_selector(|| "gallery-toggle-zui".into()),
                        )
                        .child(
                            Button::new("reset-zui", "Reset ZUI view")
                                .with_subtle(true)
                                .render_with_style(
                                    &style,
                                    cx.listener(|this, _, window, cx| {
                                        this.zui.update(cx, |pane, cx| {
                                            pane.set_transform(
                                                ViewTransform {
                                                    offset: [0.; 2],
                                                    scale: 1.,
                                                },
                                                window,
                                                cx,
                                            )
                                        });
                                        this.menu = None;
                                        cx.notify();
                                    }),
                                ),
                        ),
                    move |_, _, cx| {
                        let _ = dismiss.update(cx, |this, cx| {
                            this.menu = None;
                            cx.notify();
                        });
                    },
                )
        });
        let body = div()
            .size_full()
            .flex()
            .flex_col()
            .children((self.show_zui && !expanded).then(|| {
                div()
                    .w_full()
                    .h(px(146.))
                    .flex_none()
                    .child(self.zui.clone())
            }))
            .child(div().flex_1().min_h_0().child(self.panel.clone()));
        let overlay = div()
            .absolute()
            .top_0()
            .left_0()
            .children(menu)
            .children((self.show_floating && !expanded).then(|| self.floating.clone()))
            .child(self.commands.clone());
        let mut app = TweeqApp::new(body)
            .with_overlay(overlay)
            .with_palette(self.palette);
        if !expanded {
            app = app.with_title(title);
        }
        div()
            .id("app-examples")
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                let key = &event.keystroke;
                if key.key == "p" && (key.modifiers.control || key.modifiers.platform) {
                    if !event.is_held && this.toggle_commands(window, cx) {
                        this.menu = None;
                        cx.notify();
                        window.prevent_default();
                        cx.stop_propagation();
                    }
                } else if key.key == "escape" && this.menu.take().is_some() {
                    cx.notify();
                    cx.stop_propagation();
                } else if key.key == "f2" {
                    this.panel.update(cx, |panel, cx| panel.toggle_theme(cx));
                    cx.stop_propagation();
                }
            }))
            .child(app)
    }
}

#[cfg(test)]
mod tests {
    use super::super::GalleryPage;
    use super::*;
    use gpui::{
        Modifiers, Rgba, ScrollDelta, ScrollSource, TestAppContext, TouchPhase, VisualTestContext,
        WindowBounds, WindowOptions,
    };
    use tweeq_gpui::{ModalRoot, PaneModal};

    fn open_demo(cx: &mut TestAppContext) -> (VisualTestContext, Entity<AppExamples>) {
        let (view, host, _) = open_demo_at(cx, 480., 2400., GalleryPage::Components);
        (view, host)
    }

    fn open_demo_at(
        cx: &mut TestAppContext,
        width: f32,
        height: f32,
        page: GalleryPage,
    ) -> (VisualTestContext, Entity<AppExamples>, Entity<ModalRoot>) {
        let (handle, host, root) = cx.update(|cx| {
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    point(px(0.), px(0.)),
                    size(px(width), px(height)),
                ))),
                ..Default::default()
            };
            let mut host = None;
            let build = |window: &mut Window, cx: &mut App| {
                let (root, gallery) =
                    super::super::gallery(window, false, page == GalleryPage::Components, cx);
                host = Some(gallery);
                root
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
            (handle, host.unwrap(), root)
        });
        let mut view = VisualTestContext::from_window(handle, cx);
        view.update(|window, _| window.activate_window());
        view.run_until_parked();
        (view, host, root)
    }

    fn click(view: &mut VisualTestContext, at: Point<Pixels>) {
        view.simulate_mouse_move(at, None, Modifiers::none());
        view.simulate_click(at, Modifiers::none());
        view.run_until_parked();
    }

    #[test]
    fn title_menu_eases_in_and_accepts_input_on_every_open() {
        let cx = &mut TestAppContext::single();
        let (mut view, host, _) = open_demo_at(cx, 338., 650., GalleryPage::Components);
        view.update(|_, cx| cx.set_reduce_motion(false));
        let trigger = view.debug_bounds("gallery-view-menu").unwrap();
        click(&mut view, trigger.center());
        let popup = view.debug_bounds("gallery-view-menu-popup").unwrap();
        assert!(popup.top() >= trigger.bottom() && popup.right() <= px(338.));

        let alpha = |view: &mut VisualTestContext| {
            view.update(|window, cx| {
                window.draw(cx).clear(cx);
                let bounds = popup.scale(window.scale_factor());
                window
                    .painted_quads()
                    .into_iter()
                    .filter(|quad| quad.bounds == bounds)
                    .find_map(|quad| quad.background.as_solid().map(|fill| fill.a))
                    .unwrap_or(0.)
            })
        };
        assert_eq!(alpha(&mut view), 0.);
        view.executor().advance_clock(Duration::from_millis(32));
        let midpoint = alpha(&mut view);
        assert!((midpoint - 0.685).abs() < 0.01, "32 ms opacity: {midpoint}");
        assert_eq!(view.debug_bounds("gallery-view-menu-popup"), Some(popup));
        view.executor().advance_clock(Duration::from_millis(32));
        assert_eq!(alpha(&mut view), 1.);
        assert_eq!(view.debug_bounds("gallery-view-menu-popup"), Some(popup));

        view.simulate_keystrokes("escape");
        view.run_until_parked();
        assert!(view.debug_bounds("gallery-view-menu-popup").is_none());
        click(&mut view, trigger.center());
        assert_eq!(alpha(&mut view), 0.);
        let show = view.debug_bounds("gallery-toggle-zui").unwrap();
        click(&mut view, show.center());
        assert!(cx.read(|cx| host.read(cx).show_zui));
        assert!(view.debug_bounds("gallery-view-menu-popup").is_none());

        view.update(|_, cx| cx.set_reduce_motion(true));
        click(&mut view, trigger.center());
        assert_eq!(alpha(&mut view), 1.);
    }

    #[test]
    fn components_and_workspace_keep_spaced_articles_and_isolate_topics() {
        let cx = &mut TestAppContext::single();
        let (mut view, host, root) = open_demo_at(cx, 1440., 760., GalleryPage::Components);
        for (width, article_width, stacked) in [
            (1440., 740., false),
            (900., 740., false),
            (588., 540., false),
            (587., 539., true),
            (338., 290., true),
        ] {
            view.simulate_resize(size(px(width), px(760.)));
            view.run_until_parked();
            let article = view.debug_bounds("gallery-article").unwrap();
            let section = view.debug_bounds("Input Drum").unwrap();
            let drum = view.debug_bounds("gallery-drum").unwrap();
            let aside = view.debug_bounds("Input Drum aside").unwrap();
            assert_eq!(article.size.width, px(article_width));
            assert_eq!(article.center().x, px(width / 2.));
            assert_eq!(drum.left(), article.left());
            assert_eq!(drum.size, size(px(240.), px(24.)));
            assert_eq!(drum.top() - section.top(), px(27. + 56.));
            assert_eq!(
                section.bottom() - drum.bottom().max(aside.bottom()),
                px(32.)
            );
            if stacked {
                assert_eq!(aside.left(), article.left());
                assert_eq!(aside.size.width, article.size.width);
                assert_eq!(aside.top() - drum.bottom(), px(16.));
            } else {
                assert_eq!(aside.left() - drum.right(), px(32.));
                assert_eq!(aside.top(), drum.top());
                assert_eq!(aside.right(), article.right());
            }
            for (preview_name, aside_name) in [
                ("Number preview", "Number aside"),
                ("Angle preview", "Angle aside"),
                ("Color preview", "Color aside"),
                ("Checkbox preview", "Checkbox aside"),
                ("Radio preview", "Radio aside"),
            ] {
                let preview = view.debug_bounds(preview_name).unwrap();
                let variants = view.debug_bounds(aside_name).unwrap();
                assert_eq!(preview.left(), article.left(), "{preview_name}");
                assert_eq!(preview.size.width, px(240.), "{preview_name}");
                assert_eq!(variants.right(), article.right(), "{aside_name}");
                if stacked {
                    assert_eq!(variants.top() - preview.bottom(), px(16.), "{aside_name}");
                    assert_eq!(variants.left(), article.left(), "{aside_name}");
                } else {
                    assert_eq!(variants.top(), preview.top(), "{aside_name}");
                    assert_eq!(variants.left() - preview.right(), px(32.), "{aside_name}");
                }
            }
            println!("Components {width}px article={article:?} drum={drum:?} aside={aside:?}");
        }

        let menu = view.debug_bounds("gallery-view-menu").unwrap();
        click(&mut view, menu.center());
        let popup = view.debug_bounds("gallery-view-menu-popup").unwrap();
        assert!(popup.top() >= menu.bottom() && popup.right() <= px(338.));
        view.simulate_keystrokes("escape");
        view.run_until_parked();
        assert!(view.debug_bounds("gallery-view-menu-popup").is_none());

        let workspace = view.debug_bounds("Workspace").unwrap();
        click(&mut view, workspace.center());
        assert!(view.debug_bounds("Ruler").is_some());
        assert!(view.debug_bounds("Timeline").is_some());
        let track = view.debug_bounds("timeline-track").unwrap();
        let summary = view.debug_bounds("timeline-summary").unwrap();
        assert_eq!(summary.top() - track.bottom(), px(9.));
        assert_eq!(summary.left(), track.left());
        assert!(view.debug_bounds("PaneSplit").is_none());
        let panes = view.debug_bounds("Panes").unwrap();
        click(&mut view, panes.center());
        assert!(cx.read(|cx| host.read(cx).panel.read(cx).workspace_topic
            == super::super::WorkspaceTopic::Panes));
        assert!(view.debug_bounds("Timeline").is_none());
        assert!(view.debug_bounds("PaneSplit").is_some());
        assert!(view.debug_bounds("Tabs").is_some());
        assert!(view.debug_bounds("PaneExpandable").is_some());
        let dialogs = view.debug_bounds("Dialogs").unwrap();
        click(&mut view, dialogs.center());
        assert!(view.debug_bounds("Modal panes").is_some());
        assert!(view.debug_bounds("PaneSplit").is_none());
        assert_eq!(
            view.debug_bounds("gallery-article").unwrap().left(),
            px(24.)
        );
        let dialog = view.debug_bounds("Host dialog").unwrap();
        click(&mut view, dialog.center());
        assert!(cx.read(|cx| root.read(cx).is_modal_open()));
        assert!(view.debug_bounds("gallery-article").is_none());
        view.simulate_keystrokes("escape");
        view.run_until_parked();
        assert!(!cx.read(|cx| root.read(cx).is_modal_open()));
        assert!(view.debug_bounds("Modal panes").is_some());

        #[cfg(feature = "kit")]
        {
            let components = view.debug_bounds("Components").unwrap();
            click(&mut view, components.center());
            let kit = view.debug_bounds("Kit").unwrap();
            click(&mut view, kit.center());
            let section = view.debug_bounds("Buttons and switches").unwrap();
            let viewport = view.debug_bounds("gallery-scroll").unwrap();
            view.update(|window, cx| {
                host.read(cx)
                    .panel
                    .read(cx)
                    .scroll
                    .set_offset(point(px(0.), viewport.top() - section.top()));
                window.refresh();
            });
            view.run_until_parked();
            let checkbox = view.debug_bounds("Checkbox preview").unwrap();
            assert_eq!(checkbox.size.height, px(32.));
            view.update(|window, cx| {
                let style = StyleProfile::active(window, cx).unwrap();
                let bounds = checkbox.scale(window.scale_factor());
                let track_size = style.metrics.checkbox.scale(window.scale_factor());
                assert!(window.painted_quads().iter().any(|quad| {
                    quad.bounds.size.width == track_size
                        && quad.bounds.size.height == track_size
                        && bounds.contains(&quad.bounds.center())
                        && (quad.bounds.center().y - bounds.center().y).as_f32().abs() <= 1.
                }));
            });
        }
    }

    #[test]
    fn public_examples_are_spaced_and_components_drums_stay_interactive() {
        let cx = &mut TestAppContext::single();
        let (mut view, host, _) = open_demo_at(cx, 1024., 650., GalleryPage::Examples);
        for width in [1440., 338., 300.] {
            view.simulate_resize(size(px(width), px(650.)));
            view.run_until_parked();
            let slides = view.debug_bounds("Many Sliders").unwrap();
            let colors = view.debug_bounds("Color Palettes").unwrap();
            let first = view.debug_bounds("Number 1").unwrap();
            let second = view.debug_bounds("Number 2").unwrap();
            assert!(colors.top() - slides.bottom() >= px(16.));
            assert_eq!(first.size.height, px(24.));
            assert_eq!(second.top() - first.bottom(), px(9.));
            assert_eq!(first.size.width, px(293.).min(px(width - 51.)));
            assert!((first.center().x - px(width / 2.)).abs() <= px(2.));
            assert!(view.debug_bounds("gallery-drum").is_none());
            println!("Examples {width:.0}px: section={slides:?}; first row={first:?}");
        }

        let fullscreen = view.debug_bounds("Many Sliders Full Screen").unwrap();
        click(&mut view, fullscreen.center());
        assert!(view.debug_bounds("Components").is_none());
        assert!(view.debug_bounds("Color Palettes").is_none());
        let first = view.debug_bounds("Number 1").unwrap();
        let last = view.debug_bounds("Number 5").unwrap();
        assert!(((first.top() + last.bottom()) / 2. - px(325.)).abs() <= px(14.));
        view.simulate_keystrokes("escape");
        view.run_until_parked();
        let panel = cx.read(|cx| host.read(cx).panel.clone());
        view.update(|window, cx| assert!(panel.read(cx).fullscreen_actions[0].is_focused(window)));
        let slider_value = |view: &mut VisualTestContext| {
            view.update(|_, cx| {
                let panel = panel.read(cx);
                panel.examples[panel.selection_examples.end]
                    .model
                    .read(cx)
                    .number()
            })
        };
        view.update(|window, cx| {
            let panel = panel.read(cx);
            window.focus(
                &panel.examples[panel.selection_examples.end]
                    .view
                    .focus_handle(cx),
                cx,
            );
        });
        view.simulate_keystrokes("enter end ctrl-a");
        view.simulate_input("15");
        view.simulate_keystrokes("enter");
        assert_eq!(slider_value(&mut view), 15.);

        #[cfg(feature = "kit")]
        {
            let kit = view.debug_bounds("Kit").unwrap();
            click(&mut view, kit.center());
            let first = view.debug_bounds("Number 1").unwrap();
            assert_eq!(first.size.height, px(32.));
            assert!((first.center().x - px(150.)).abs() <= px(2.));
            println!("Examples Kit at 300px: first row={first:?}");
            let tweeq = view.debug_bounds("Tweeq").unwrap();
            click(&mut view, tweeq.center());
            assert_eq!(view.debug_bounds("Number 1").unwrap().size.height, px(24.));
        }
        let components = view.debug_bounds("Components").unwrap();
        click(&mut view, components.center());
        assert!(view.debug_bounds("Many Sliders").is_none());
        let drum_bounds = view.debug_bounds("gallery-drum").unwrap();
        assert_eq!(drum_bounds.size, size(px(240.), px(24.)));
        let drum = drum_bounds.center();
        let value = |view: &mut VisualTestContext| {
            view.update(|_, cx| {
                panel
                    .read(cx)
                    .examples
                    .iter()
                    .find(|example| example.label == "Input Drum")
                    .unwrap()
                    .model
                    .read(cx)
                    .string()
            })
        };
        assert_eq!(value(&mut view), "apple");
        view.simulate_mouse_move(drum, None, Modifiers::none());
        view.simulate_event(gpui::ScrollEvent {
            position: drum,
            delta: ScrollDelta::Pixels(point(px(0.), px(-24.))),
            modifiers: Modifiers::none(),
            touch_phase: TouchPhase::Moved,
            source: ScrollSource::Pointer,
        });
        assert_eq!(value(&mut view), "banana");
        view.simulate_keystrokes("right");
        assert_eq!(value(&mut view), "cherry");
        view.simulate_keystrokes("ctrl-z");
        view.run_until_parked();
        assert_eq!(value(&mut view), "banana");
        view.simulate_keystrokes("ctrl-y");
        view.run_until_parked();
        assert_eq!(value(&mut view), "cherry");
        view.simulate_keystrokes("f2");
        assert!(cx.read(|cx| panel.read(cx).dark));
        assert_eq!(value(&mut view), "cherry");

        let workspace = view.debug_bounds("Workspace").unwrap();
        click(&mut view, workspace.center());
        assert!(view.debug_bounds("gallery-drum").is_none());
        let examples = view.debug_bounds("Examples").unwrap();
        click(&mut view, examples.center());
        assert_eq!(slider_value(&mut view), 15.);
        view.simulate_keystrokes("ctrl-z");
        view.run_until_parked();
        assert_eq!(slider_value(&mut view), 10.);
        view.simulate_keystrokes("ctrl-y");
        view.run_until_parked();
        assert_eq!(slider_value(&mut view), 15.);
    }

    #[test]
    fn example_picker_paints_and_handles_clicks_over_rows_and_yields_to_modal() {
        check_example_picker(900., false);
        check_example_picker(338., cfg!(feature = "kit"));
    }

    fn check_example_picker(width: f32, kit: bool) {
        let cx = &mut TestAppContext::single();
        let (mut view, host, root) = open_demo_at(cx, width, 700., GalleryPage::Examples);
        if kit {
            let kit_button = view.debug_bounds("Kit").unwrap();
            click(&mut view, kit_button.center());
        }
        let panel = cx.read(|cx| host.read(cx).panel.clone());
        view.update(|window, cx| {
            let panel = panel.read(cx);
            panel.example_scroll.set_offset(point(px(0.), px(-350.)));
            let color = &panel.examples[panel.selection_examples.end + 5].view;
            window.focus(&color.focus_handle(cx), cx);
            window.refresh();
        });
        view.run_until_parked();
        view.simulate_keystrokes("tab enter");
        view.run_until_parked();
        let second = view.debug_bounds("Color 2").unwrap();
        let popup = view
            .debug_bounds("color-popup")
            .expect("painted color picker");
        assert!(popup.intersects(&second));
        let mode = view.debug_bounds("color-space").unwrap().center();
        click(&mut view, mode);
        assert!(view.debug_bounds("color-space-options").is_some());
        view.simulate_keystrokes("escape");
        view.run_until_parked();
        assert!(view.debug_bounds("color-space-options").is_none());
        assert!(view.debug_bounds("color-popup").is_some());
        view.update(|window, cx| {
            panel
                .read(cx)
                .example_scroll
                .set_offset(point(px(0.), px(-375.)));
            window.refresh();
        });
        view.run_until_parked();
        assert_eq!(
            view.debug_bounds("color-popup").unwrap().top(),
            popup.top() - px(25.)
        );
        view.simulate_keystrokes("ctrl-p");
        view.run_until_parked();
        assert!(view.debug_bounds("command-palette").is_some());
        view.simulate_keystrokes("escape");
        view.run_until_parked();
        assert!(view.debug_bounds("command-palette").is_none());
        view.simulate_keystrokes("ctrl-p");
        view.run_until_parked();
        assert!(view.debug_bounds("command-palette").is_some());

        view.update(|window, cx| {
            let modal = cx.new(|cx| PaneModal::new("Example test modal", cx));
            root.update(cx, |root, cx| assert!(root.open(modal, None, window, cx)));
        });
        view.run_until_parked();
        assert!(view.debug_bounds("Color 1").is_none());
        assert!(view.debug_bounds("color-popup").is_none());
        assert!(view.debug_bounds("command-palette").is_none());
        view.simulate_keystrokes("ctrl-p");
        assert!(!cx.read(|cx| host.read(cx).commands.read(cx).is_open()));
        view.simulate_keystrokes("escape");
        view.run_until_parked();
        assert!(!cx.read(|cx| root.read(cx).is_modal_open()));
        assert!(view.debug_bounds("Color 1").is_some());

        if view.debug_bounds("color-popup").is_none() {
            view.update(|window, cx| {
                let panel = panel.read(cx);
                window.focus(
                    &panel.examples[panel.selection_examples.end + 5]
                        .view
                        .focus_handle(cx),
                    cx,
                );
            });
            view.simulate_keystrokes("tab enter");
            view.run_until_parked();
        }
        assert!(view.debug_bounds("color-popup").is_some());
        view.update(|window, cx| {
            panel
                .read(cx)
                .example_scroll
                .set_offset(point(px(0.), px(-660.)));
            window.refresh();
        });
        view.run_until_parked();
        let scroll = view.debug_bounds("gallery-scroll").unwrap();
        assert!(view.debug_bounds("Color 1").unwrap().bottom() <= scroll.top());
        assert!(
            view.debug_bounds("color-popup").is_none(),
            "a clipped anchor must not leave a detached popup"
        );
        view.update(|window, cx| {
            panel
                .read(cx)
                .example_scroll
                .set_offset(point(px(0.), px(-375.)));
            window.refresh();
        });
        view.run_until_parked();
        assert!(view.debug_bounds("color-popup").is_none());
    }

    #[test]
    fn gallery_zui_hint_tracks_the_surface_palette_and_respects_the_host_role() {
        let cx = &mut TestAppContext::single();
        let (mut view, host) = open_demo(cx);
        view.update(|window, cx| {
            window.activate_window();
            host.update(cx, |host, cx| {
                host.show_zui = true;
                cx.notify();
            });
        });
        let colors = |view: &mut VisualTestContext| {
            view.run_until_parked();
            view.update(|window, cx| {
                window.draw(cx).clear(cx);
                let host = host.read(cx);
                let panel = host.panel.read(cx);
                let palette = panel.palette();
                let viewport = host
                    .zui
                    .read(cx)
                    .layout()
                    .viewport
                    .scale(window.scale_factor());
                assert!(window.painted_quads().iter().any(|quad| {
                    quad.bounds == viewport && quad.background == palette.background.into()
                }));
                (zui_hint_color(window, cx, palette), palette.background)
            })
        };
        let (light_hint, light_face) = colors(&mut view);
        assert_eq!(light_hint, rgb(0x60646c).into());
        view.update(|_, cx| {
            let panel = host.read(cx).panel.clone();
            panel.update(cx, |panel, cx| panel.toggle_theme(cx));
        });
        let (dark_hint, dark_face) = colors(&mut view);
        assert_eq!(dark_hint, rgb(0xb0b4ba).into());
        assert_eq!(dark_face, rgb(0x212225).into());

        let contrast = |hint: Hsla, face: Hsla| {
            let luminance = |color: Rgba| {
                let linear = |channel: f32| {
                    let channel = f64::from(channel);
                    if channel <= 0.04045 {
                        channel / 12.92
                    } else {
                        ((channel + 0.055) / 1.055).powf(2.4)
                    }
                };
                0.2126 * linear(color.r) + 0.7152 * linear(color.g) + 0.0722 * linear(color.b)
            };
            let face = Rgba::from(face);
            let a = luminance(face.blend(hint.into()));
            let b = luminance(face);
            (a.max(b) + 0.05) / (a.min(b) + 0.05)
        };
        let light = contrast(light_hint, light_face);
        let previous_dark = contrast(light_hint, dark_face);
        let dark = contrast(dark_hint, dark_face);
        println!(
            "ZUI hint contrast: Tweeq Light {light:.2}:1, Tweeq Dark {previous_dark:.2}:1 -> {dark:.2}:1"
        );
        assert!(light >= 4.5 && previous_dark < 4.5 && dark >= 4.5);

        #[cfg(feature = "kit")]
        {
            use gpui_kit::component::Theme;
            let requested = rgb(0xb080aa).into();
            view.update(|window, cx| {
                let panel = host.read(cx).panel.clone();
                panel.update(cx, |panel, cx| {
                    panel.use_kit_style = true;
                    panel.apply_style(window, cx);
                });
                Theme::update(cx, |theme| theme.muted_foreground = requested);
            });
            view.run_until_parked();
            view.update(|window, cx| {
                let palette = host.read(cx).panel.read(cx).palette();
                assert_eq!(zui_hint_color(window, cx, palette), requested);
            });
        }
    }

    #[test]
    fn gallery_shortcut_preserves_code_focus_and_dispatches_one_host_command() {
        let cx = &mut TestAppContext::single();
        let (mut view, host) = open_demo(cx);
        let (panel_focus, code_focus, commands) = view.update(|window, cx| {
            window.activate_window();
            let host = host.read(cx);
            let panel = host.panel.read(cx);
            let code = &panel.advanced.read(cx).code;
            (
                panel.focus.clone(),
                code.focus_handle(cx),
                host.commands.clone(),
            )
        });
        view.run_until_parked();
        let code = view.debug_bounds("Code").unwrap();
        let scroll = view.debug_bounds("gallery-scroll").unwrap();
        view.update(|window, cx| {
            host.read(cx)
                .panel
                .read(cx)
                .scroll
                .set_offset(point(px(0.), scroll.top() - code.top()));
            window.refresh();
        });
        view.run_until_parked();
        view.update(|window, cx| window.focus(&code_focus, cx));
        view.simulate_input("x");
        view.simulate_keystrokes("ctrl-p");
        view.update(|window, cx| {
            assert!(code_focus.is_focused(window) && !commands.read(cx).is_open());
            window.focus(&panel_focus, cx);
        });
        view.simulate_keystrokes("ctrl-p");
        assert!(cx.read(|cx| commands.read(cx).is_open()));
        view.simulate_input("sveprjct");
        view.simulate_keystrokes("enter enter");
        view.update(|window, cx| {
            assert!(panel_focus.is_focused(window));
            let host = host.read(cx);
            assert_eq!(host.runs, 1);
            assert_eq!(host.recent, [SharedString::from("save-project")]);
        });
    }
}
