use std::{collections::BTreeMap, ops::Range};

use gpui::{
    AnyElement, App, AppContext as _, Bounds, Context, Div, Entity, FocusHandle, Focusable as _,
    FontWeight, KeyDownEvent, Pixels, QuitMode, Render, ScrollHandle, Subscription,
    TitlebarOptions, Window, WindowBounds, WindowOptions, canvas, div, prelude::*, px, rgb, size,
};
use tweeq_gpui::{
    Boolean, BooleanKind, Button, Choice, ChoiceOption, Code, Color, Complex, ComplexField,
    ComplexInput, CubicBezier, Dropdown, EditEvent, ExactEditEvent, GroupAxis, InputString,
    ModalRoot, Number, NumberConstraints, NumberPalette, PaneExpandable, PaneSplit, ParamId,
    ParamSnapshot, ParamValue, Popover, PopoverPlacement, Ruler, RulerDrag, RulerTick,
    SelectionContext, SelectionEditEvent, Shuffle, SplitEvent, SplitPane, SplitSize, StyleProfile,
    TabItem, Tabs, Timecode, TimecodeFormat, Timeline, TimelineEvent, Tooltip, TooltipLayer,
    VectorComponent, VectorEditEvent, VectorInput, VectorValue, input_group, parameter_group,
    parameter_row_with_style, selectable, tooltip_with_focus,
};

#[cfg(feature = "kit")]
use gpui_kit::component::{ActiveTheme as _, Theme, ThemeMode};
#[cfg(feature = "kit")]
#[path = "kit_style.rs"]
mod kit_style;

use crate::{
    capture_check,
    model::{GroupHistory, INITIAL, Model},
};
#[path = "modal_examples.rs"]
mod modal_examples;
use modal_examples::ModalExamples;
#[path = "app_examples.rs"]
mod app_examples;
#[path = "public_examples.rs"]
mod public_examples;

const HOST: &str = if cfg!(feature = "kit") {
    "GPUI Kit"
} else {
    "GPUI"
};

pub(crate) type VerifyA11y = fn(&Entity<ModalRoot>, &mut Window, &mut App);

pub(crate) fn run(configure_input: Option<fn(&mut App)>, verify_a11y: Option<VerifyA11y>) {
    let headless = std::env::args().any(|arg| arg == "--headless");
    let check_capture = std::env::args().any(|arg| arg == "--verify-capture-loss");
    let app = if headless {
        gpui_platform::headless()
    } else {
        gpui_platform::application()
    };
    app.with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx: &mut App| {
            #[cfg(feature = "kit")]
            gpui_kit::init(cx);

            if let Some(configure_input) = configure_input {
                configure_input(cx);
            }
            if headless {
                #[cfg(feature = "kit")]
                assert!(!cx.theme().is_dark());
                println!("{HOST} initialized without a window");
                cx.quit();
                return;
            }

            let bounds = Bounds::centered(None, size(px(900.), px(720.)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                show: verify_a11y.is_none(),
                focus: verify_a11y.is_none(),
                titlebar: Some(TitlebarOptions {
                    title: Some(format!("Tweeq — {HOST}").into()),
                    ..Default::default()
                }),
                ..Default::default()
            };
            #[cfg(feature = "kit")]
            let (handle, root) = gpui_kit::open_window(options, cx, |window, cx| {
                gallery(window, check_capture, verify_a11y.is_some(), cx).0
            })
            .expect("open GPUI Kit window");
            #[cfg(not(feature = "kit"))]
            let (handle, root) = {
                let handle = cx
                    .open_window(options, |window, cx| {
                        gallery(window, check_capture, verify_a11y.is_some(), cx).0
                    })
                    .expect("open GPUI window");
                (
                    gpui::AnyWindowHandle::from(handle),
                    handle.entity(cx).expect("gallery root"),
                )
            };
            if let Some(verify) = verify_a11y {
                handle
                    .update(cx, |_, window, cx| verify(&root, window, cx))
                    .expect("verify a11y");
            } else {
                cx.activate(true);
            }
        });
}

fn gallery(
    window: &mut Window,
    check_capture: bool,
    verify_components: bool,
    cx: &mut App,
) -> (Entity<ModalRoot>, Entity<app_examples::AppExamples>) {
    let mut app = None;
    let root = cx.new(|cx| {
        let root = cx.weak_entity();
        let panel = cx.new(|cx| {
            let mut panel = Panel::new(window, check_capture, cx);
            if !check_capture && !verify_components {
                panel.page = GalleryPage::Examples;
            }
            let palette = panel.palette();
            panel.modals = Some(cx.new(|cx| ModalExamples::new(root, palette, cx)));
            panel
        });
        let gallery = cx.new(|cx| app_examples::AppExamples::new(panel, window, cx));
        app = Some(gallery.clone());
        ModalRoot::new(window, cx).with_content(move |_, _| gallery.clone())
    });
    (root, app.unwrap())
}

enum Control {
    Number(Entity<Number>),
    Color(Entity<Color>),
    Boolean(Entity<Boolean>),
    String(Entity<InputString>),
    Choice(Entity<Choice>),
    Dropdown(Entity<Dropdown>),
    Vector(Entity<VectorInput>),
    Timecode(Entity<Timecode>),
    Bezier(Entity<CubicBezier>),
}

impl Control {
    fn element(&self) -> AnyElement {
        match self {
            Self::Number(view) => view.clone().into_any_element(),
            Self::Color(view) => view.clone().into_any_element(),
            Self::Boolean(view) => view.clone().into_any_element(),
            Self::String(view) => view.clone().into_any_element(),
            Self::Choice(view) => view.clone().into_any_element(),
            Self::Dropdown(view) => view.clone().into_any_element(),
            Self::Vector(view) => view.clone().into_any_element(),
            Self::Timecode(view) => view.clone().into_any_element(),
            Self::Bezier(view) => view.clone().into_any_element(),
        }
    }

    fn focus_handle(&self, cx: &App) -> FocusHandle {
        match self {
            Self::Number(view) => view.read(cx).focus_handle(cx),
            Self::Color(view) => view.read(cx).focus_handle(cx),
            Self::Boolean(view) => view.read(cx).focus_handle(cx),
            Self::String(view) => view.read(cx).focus_handle(cx),
            Self::Choice(view) => view.read(cx).focus_handle(cx),
            Self::Dropdown(view) => view.read(cx).focus_handle(cx),
            Self::Vector(view) => view.read(cx).focus_handle(cx),
            Self::Timecode(view) => view.read(cx).focus_handle(cx),
            Self::Bezier(view) => view.read(cx).focus_handle(cx),
        }
    }

    fn focused(&self, window: &Window, cx: &App) -> bool {
        self.focus_handle(cx).contains_focused(window, cx)
    }

    fn set_palette(&self, palette: NumberPalette, cx: &mut App) {
        match self {
            Self::Number(view) => view.update(cx, |view, cx| view.set_palette(palette, cx)),
            Self::Color(view) => view.update(cx, |view, cx| view.set_palette(palette, cx)),
            Self::Boolean(view) => view.update(cx, |view, cx| view.set_palette(palette, cx)),
            Self::String(view) => view.update(cx, |view, cx| view.set_palette(palette, cx)),
            Self::Choice(view) => view.update(cx, |view, cx| view.set_palette(palette, cx)),
            Self::Dropdown(view) => view.update(cx, |view, cx| view.set_palette(palette, cx)),
            Self::Vector(view) => view.update(cx, |view, cx| view.set_palette(palette, cx)),
            Self::Timecode(view) => view.update(cx, |view, cx| view.set_palette(palette, cx)),
            Self::Bezier(view) => view.update(cx, |view, cx| view.set_palette(palette, cx)),
        }
    }

    fn cancel(&self, window: &mut Window, cx: &mut App) {
        match self {
            Self::Number(view) => view.update(cx, |view, cx| view.cancel(window, cx)),
            Self::Color(view) => view.update(cx, |view, cx| view.cancel(window, cx)),
            Self::Boolean(view) => view.update(cx, |view, cx| view.cancel(window, cx)),
            Self::String(view) => view.update(cx, |view, cx| view.cancel(window, cx)),
            Self::Choice(view) => view.update(cx, |view, cx| view.cancel(window, cx)),
            Self::Dropdown(view) => view.update(cx, |view, cx| view.cancel(window, cx)),
            Self::Vector(view) => view.update(cx, |view, cx| view.cancel(window, cx)),
            Self::Timecode(view) => view.update(cx, |view, cx| view.cancel(window, cx)),
            Self::Bezier(view) => view.update(cx, |view, cx| view.cancel(window, cx)),
        }
    }

    fn notify(&self, cx: &mut App) {
        match self {
            Self::Number(view) => view.update(cx, |_, cx| cx.notify()),
            Self::Color(view) => view.update(cx, |_, cx| cx.notify()),
            Self::Boolean(view) => view.update(cx, |_, cx| cx.notify()),
            Self::String(view) => view.update(cx, |_, cx| cx.notify()),
            Self::Choice(view) => view.update(cx, |_, cx| cx.notify()),
            Self::Dropdown(view) => view.update(cx, |_, cx| cx.notify()),
            Self::Vector(view) => view.update(cx, |_, cx| cx.notify()),
            Self::Timecode(view) => view.update(cx, |_, cx| cx.notify()),
            Self::Bezier(view) => view.update(cx, |_, cx| cx.notify()),
        }
    }
}

struct Example {
    label: &'static str,
    width: Pixels,
    model: Entity<Model>,
    view: Control,
    release_pending: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum GalleryPage {
    Examples,
    Components,
    Workspace,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum WorkspaceTopic {
    Timeline,
    Panes,
    Dialogs,
}

struct Panel {
    examples: Vec<Example>,
    last_target: usize,
    last_public_target: Option<usize>,
    capture_check: bool,
    focus: FocusHandle,
    dark: bool,
    #[cfg(feature = "kit")]
    use_kit_style: bool,
    font: &'static str,
    actions: usize,
    dropdowns_open: bool,
    help_open: bool,
    help_focus: FocusHandle,
    help_anchor: Bounds<Pixels>,
    tooltips: Entity<TooltipLayer>,
    selection: Entity<SelectionContext>,
    selection_examples: Range<usize>,
    page: GalleryPage,
    expanded_example: Option<usize>,
    fullscreen_actions: [FocusHandle; public_examples::SECTION_COUNT],
    example_scroll: ScrollHandle,
    workspace_scroll: ScrollHandle,
    workspace_topic: WorkspaceTopic,
    history: GroupHistory,
    advanced: Entity<Advanced>,
    workspace: Entity<WorkspaceExamples>,
    panes: Entity<PaneExamples>,
    modals: Option<Entity<ModalExamples>>,
    scroll: ScrollHandle,
    _edits: Vec<Subscription>,
    #[cfg(feature = "kit")]
    _theme: Subscription,
}

impl Panel {
    fn new(window: &mut Window, check_capture: bool, cx: &mut Context<Self>) -> Self {
        let mut examples = Vec::new();
        let mut number = |label, width, value, constraints, configure: fn(Number) -> Number| {
            let model = cx.new(|_| Model::new(ParamValue::Number(value), ParamValue::Number(42.)));
            let view = cx.new(|cx| {
                let model = model.clone();
                configure(Number::new(
                    ParamId::from_static(label),
                    label,
                    constraints,
                    move |cx| model.read(cx).number(),
                    window,
                    cx,
                ))
            });
            examples.push(Example {
                label,
                width: px(width),
                model,
                view: Control::Number(view),
                release_pending: check_capture,
            });
        };
        let range = NumberConstraints {
            min: Some(0.),
            max: Some(100.),
            step: Some(5.),
            ..Default::default()
        };
        number(
            "Number",
            224.,
            0.,
            NumberConstraints {
                min: Some(0.),
                max: Some(2.),
                clamp_min: false,
                clamp_max: false,
                ..Default::default()
            },
            |n| n.with_reset(0.),
        );
        number("Number (25%)", 200., 25., range, |n| {
            n.with_suffix(" px").with_reset(25.)
        });
        number(
            "Unranged",
            224.,
            120.,
            NumberConstraints {
                step: Some(0.1),
                ..Default::default()
            },
            |n| n.with_suffix(" px"),
        );
        let angle = NumberConstraints::default();
        number("Angle", 224., 35., angle, |n| {
            n.with_angle_dial(45.).with_angle_offset(0.)
        });
        number("Angle (96 px)", 96., 35., angle, |n| {
            n.with_angle_dial(45.).with_angle_offset(0.)
        });
        number("Angle (97 px)", 97., 35., angle, |n| {
            n.with_angle_dial(45.).with_angle_offset(0.)
        });
        number(
            "Below range",
            224.,
            -10.,
            NumberConstraints {
                clamp_min: false,
                ..range
            },
            |n| n,
        );
        number("Disabled", 224., 50., range, |n| n.with_disabled(true));
        number("Invalid", 224., 50., range, |n| n.with_invalid(true));
        if check_capture {
            number(
                "f64 precision",
                224.,
                INITIAL,
                NumberConstraints {
                    step: Some(1.),
                    ..Default::default()
                },
                |n| n,
            );
        }
        let states = examples.split_off(6);
        for (label, width, color, alpha, presets) in [
            ("Color", 224., [1., 0., 0., 1.], true, false),
            (
                "Color + presets",
                224.,
                [0.375, 0.4375, 0.5, 0.5],
                true,
                true,
            ),
            ("Color (84 px)", 84., [0.16, 0.42, 1., 1.], false, false),
        ] {
            let model = cx.new(|_| {
                Model::new(
                    ParamValue::Color(color),
                    ParamValue::Color([1., 0.75, 0., 1.]),
                )
            });
            let view = cx.new(|cx| {
                let model = model.clone();
                let color = Color::new(
                    ParamId::from_static(label),
                    move |cx| model.read(cx).color(),
                    window,
                    cx,
                )
                .with_alpha(alpha);
                if presets {
                    color.with_presets(vec![
                        [1., 0., 0., 1.],
                        [1., 0.75, 0., 1.],
                        [0.16, 0.42, 1., 1.],
                        [0., 0., 0., 0.],
                    ])
                } else {
                    color
                }
            });
            examples.push(Example {
                label,
                width: px(width),
                model,
                view: Control::Color(view),
                release_pending: check_capture,
            });
        }
        examples.extend(states);
        basic_examples(&mut examples, window, check_capture, cx);
        dropdown_examples(&mut examples, window, cx);
        vector_examples(&mut examples, window, check_capture, cx);
        time_and_easing_examples(&mut examples, window, check_capture, cx);
        let selection = cx.new(|_| SelectionContext::default());
        let selection_start = examples.len();
        selection_examples(&mut examples, &selection, window, check_capture, cx);
        let selection_examples = selection_start..examples.len();
        public_examples::add(&mut examples, window, cx);
        let mut edits: Vec<_> = examples
            .iter()
            .enumerate()
            .map(|(index, example)| match &example.view {
                Control::Number(view) => {
                    cx.subscribe_in(view, window, move |this, _, event, window, cx| {
                        this.edit(index, event, window, cx)
                    })
                }
                Control::Color(view) => {
                    cx.subscribe_in(view, window, move |this, _, event, window, cx| {
                        this.edit(index, event, window, cx)
                    })
                }
                Control::Boolean(view) => {
                    cx.subscribe_in(view, window, move |this, _, event, window, cx| {
                        this.edit(index, event, window, cx)
                    })
                }
                Control::String(view) => {
                    cx.subscribe_in(view, window, move |this, _, event, window, cx| {
                        this.edit(index, event, window, cx)
                    })
                }
                Control::Choice(view) => {
                    cx.subscribe_in(view, window, move |this, _, event, window, cx| {
                        this.edit(index, event, window, cx)
                    })
                }
                Control::Dropdown(view) => {
                    cx.subscribe_in(view, window, move |this, _, event, window, cx| {
                        this.edit(index, event, window, cx)
                    })
                }
                Control::Vector(view) => {
                    cx.subscribe_in(view, window, move |this, _, event, window, cx| {
                        this.edit_vector(index, event, window, cx);
                    })
                }
                Control::Timecode(view) => {
                    cx.subscribe_in(view, window, move |this, _, event, window, cx| {
                        // The gallery's 0..=100_000 frame range is exactly representable as f64.
                        this.edit_exact(
                            index,
                            event,
                            |frame| ParamValue::Number(frame as f64),
                            window,
                            cx,
                        );
                    })
                }
                Control::Bezier(view) => {
                    cx.subscribe_in(view, window, move |this, _, event, window, cx| {
                        this.edit_exact(
                            index,
                            event,
                            |curve| VectorValue::try_from(curve).unwrap().into(),
                            window,
                            cx,
                        );
                    })
                }
            })
            .collect();
        edits.push(
            cx.subscribe_in(&selection, window, |this, _, event, window, cx| {
                this.edit_selection(event, window, cx);
            }),
        );
        edits.push(cx.observe(&selection, |_, _, cx| cx.notify()));
        let focus = cx.focus_handle().tab_stop(true);
        window.focus(&focus, cx);
        let font = if cx
            .text_system()
            .all_font_names()
            .iter()
            .any(|font| font == "Geist")
        {
            "Geist"
        } else {
            "Segoe UI"
        };
        #[cfg(feature = "kit")]
        let dark = cx.theme().is_dark();
        #[cfg(not(feature = "kit"))]
        let dark = false;
        if dark {
            for example in &examples {
                example.view.set_palette(NumberPalette::dark(), cx);
            }
        }
        let tooltips = cx.new(|cx| {
            TooltipLayer::new(
                if dark {
                    NumberPalette::dark()
                } else {
                    NumberPalette::default()
                },
                window,
                cx,
            )
        });
        let advanced = cx.new(|cx| Advanced::new(window, cx));
        let workspace = cx.new(|cx| WorkspaceExamples::new(window, cx));
        let panes = cx.new(|cx| PaneExamples::new(window, cx));
        if dark {
            advanced.update(cx, |advanced, cx| {
                advanced.set_palette(NumberPalette::dark(), cx)
            });
            workspace.update(cx, |example, cx| {
                example.set_palette(NumberPalette::dark(), cx)
            });
            panes.update(cx, |example, cx| {
                example.set_palette(NumberPalette::dark(), cx)
            });
        }
        Self {
            examples,
            last_target: 0,
            last_public_target: None,
            capture_check: check_capture,
            focus,
            dark,
            #[cfg(feature = "kit")]
            use_kit_style: false,
            font,
            actions: 0,
            dropdowns_open: true,
            help_open: false,
            help_focus: cx.focus_handle().tab_stop(true),
            help_anchor: Bounds::default(),
            tooltips,
            selection,
            selection_examples,
            page: GalleryPage::Components,
            expanded_example: None,
            fullscreen_actions: std::array::from_fn(|_| cx.focus_handle().tab_stop(true)),
            example_scroll: ScrollHandle::new(),
            workspace_scroll: ScrollHandle::new(),
            workspace_topic: WorkspaceTopic::Timeline,
            history: GroupHistory::default(),
            advanced,
            workspace,
            panes,
            modals: None,
            scroll: ScrollHandle::new(),
            _edits: edits,
            #[cfg(feature = "kit")]
            _theme: cx.observe_global_in::<Theme>(window, |this, window, cx| {
                let dark = cx.theme().is_dark();
                if this.dark != dark {
                    this.set_dark(dark, cx);
                }
                this.apply_style(window, cx);
            }),
        }
    }

    fn set_dark(&mut self, dark: bool, cx: &mut Context<Self>) {
        self.dark = dark;
        let palette = self.palette();
        for example in &self.examples {
            example.view.set_palette(palette, cx);
        }
        self.tooltips
            .update(cx, |layer, cx| layer.set_palette(palette, cx));
        self.advanced
            .update(cx, |advanced, cx| advanced.set_palette(palette, cx));
        self.workspace
            .update(cx, |example, cx| example.set_palette(palette, cx));
        self.panes
            .update(cx, |example, cx| example.set_palette(palette, cx));
        if let Some(modals) = &self.modals {
            modals.update(cx, |example, cx| example.set_palette(palette, cx));
        }
        cx.notify();
    }

    fn palette(&self) -> NumberPalette {
        if self.dark {
            NumberPalette::dark()
        } else {
            NumberPalette::default()
        }
    }

    fn toggle_theme(&mut self, cx: &mut Context<Self>) {
        let dark = !self.dark;
        #[cfg(feature = "kit")]
        Theme::change(
            if dark {
                ThemeMode::Dark
            } else {
                ThemeMode::Light
            },
            None,
            cx,
        );
        #[cfg(not(feature = "kit"))]
        self.set_dark(dark, cx);
    }

    #[cfg(feature = "kit")]
    fn apply_style(&self, window: &mut Window, cx: &mut App) {
        let profile = self
            .use_kit_style
            .then(|| kit_style::kit_profile(cx.theme(), window.rem_size()));
        StyleProfile::apply(window, cx, profile);
    }

    fn edit(&mut self, index: usize, event: &EditEvent, window: &Window, cx: &mut Context<Self>) {
        if matches!(event, EditEvent::Begin { .. }) {
            if index >= self.selection_examples.end {
                self.last_public_target = Some(index);
            } else {
                self.last_target = index;
            }
        }
        let example = &mut self.examples[index];
        let shared_history = self.selection_examples.contains(&index);
        let change = example.model.update(cx, |model, _| {
            let depth = model.undo.len();
            model.edit(event);
            (shared_history && model.undo.len() > depth)
                .then(|| (model.undo.pop().unwrap(), model.value.clone()))
        });
        if let Some((before, after)) = change {
            let id = ParamId::from_static(example.label);
            self.history.record(
                vec![ParamSnapshot { id, value: before }],
                vec![ParamSnapshot { id, value: after }],
            );
        }
        if self.capture_check {
            let model = example.model.read(cx);
            println!(
                "{}: {event:?} => value={:?} undo={}",
                example.label,
                model.value,
                model.undo.len()
            );
        }
        if example.release_pending
            && window.captured_hitbox().is_some()
            && matches!(event, EditEvent::Update { .. })
        {
            example.release_pending = false;
            capture_check::release_then_mouse_up(window, cx);
        }
    }

    fn apply_snapshots(
        examples: &[Example],
        status: &'static str,
        values: &[ParamSnapshot],
        cx: &mut App,
    ) {
        for snapshot in values {
            if let Some(example) = examples
                .iter()
                .find(|example| ParamId::from_static(example.label) == snapshot.id)
            {
                example.model.update(cx, |model, _| {
                    model.value = snapshot.value.clone();
                    model.status = status;
                });
                example.view.notify(cx);
            }
        }
    }

    fn edit_selection(
        &mut self,
        event: &SelectionEditEvent,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if let SelectionEditEvent::Begin { source, .. } = event
            && let Some(index) = self
                .examples
                .iter()
                .position(|example| ParamId::from_static(example.label) == *source)
        {
            self.last_target = index;
        }
        if let Some((status, values)) = self.history.edit(event) {
            Self::apply_snapshots(&self.examples, status, values, cx);
        }
        if self.capture_check {
            println!("Selection: {event:?}");
        }
        if matches!(event, SelectionEditEvent::Preview { .. })
            && window.captured_hitbox().is_some()
            && self.examples[self.last_target].release_pending
        {
            self.examples[self.last_target].release_pending = false;
            capture_check::release_then_mouse_up(window, cx);
        }
        cx.notify();
    }

    fn edit_vector(
        &mut self,
        index: usize,
        event: &VectorEditEvent,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if matches!(event, VectorEditEvent::Begin { .. }) {
            self.last_target = index;
        }
        let example = &mut self.examples[index];
        example
            .model
            .update(cx, |model, _| model.edit_vector(event));
        if self.capture_check {
            let model = example.model.read(cx);
            println!(
                "{}: {event:?} => value={:?} undo={}",
                example.label,
                model.vector().as_slice(),
                model.undo.len()
            );
        }
        if example.release_pending
            && window.captured_hitbox().is_some()
            && matches!(event, VectorEditEvent::Preview { .. })
        {
            example.release_pending = false;
            capture_check::release_then_mouse_up(window, cx);
        }
        cx.notify();
    }

    fn edit_exact<T: Copy + std::fmt::Debug>(
        &mut self,
        index: usize,
        event: &ExactEditEvent<T>,
        encode: impl Fn(T) -> ParamValue,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if matches!(event, ExactEditEvent::Begin { .. }) {
            self.last_target = index;
        }
        let example = &mut self.examples[index];
        example
            .model
            .update(cx, |model, _| model.edit_exact(event, encode));
        if self.capture_check {
            let model = example.model.read(cx);
            println!(
                "{}: {event:?} => value={:?} undo={}",
                example.label,
                model.value,
                model.undo.len()
            );
        }
        if example.release_pending
            && window.captured_hitbox().is_some()
            && matches!(event, ExactEditEvent::Preview { .. })
        {
            example.release_pending = false;
            capture_check::release_then_mouse_up(window, cx);
        }
        cx.notify();
    }

    fn toggle_example(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.expanded_example = (self.expanded_example != Some(index)).then_some(index);
        window.focus(&self.fullscreen_actions[index], cx);
        window.refresh();
        cx.notify();
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        let shortcut = key.modifiers.control || key.modifiers.platform;
        let command = match key.key.as_str() {
            "escape" if self.page == GalleryPage::Examples && self.expanded_example.is_some() => {
                self.toggle_example(self.expanded_example.unwrap(), window, cx);
                cx.stop_propagation();
                return;
            }
            "escape" if self.page == GalleryPage::Components && self.help_open => {
                self.help_open = false;
                cx.notify();
                cx.stop_propagation();
                return;
            }
            "escape"
                if self.page == GalleryPage::Components
                    && !self.selection.read(cx).selected().is_empty()
                    && self.selection.read(cx).active_source().is_none() =>
            {
                self.selection
                    .update(cx, |selection, cx| selection.clear(cx));
                cx.stop_propagation();
                return;
            }
            "f6" => "replace",
            "z" if shortcut && key.modifiers.shift => "redo",
            "z" if shortcut => "undo",
            "y" if shortcut => "redo",
            "tab" if self.focus.is_focused(window) => {
                if key.modifiers.shift {
                    window.focus_prev(cx);
                } else {
                    window.focus_next(cx);
                }
                cx.stop_propagation();
                return;
            }
            "f2" => {
                self.toggle_theme(cx);
                cx.stop_propagation();
                return;
            }
            _ => return,
        };
        let active_source = (self.page == GalleryPage::Components)
            .then(|| self.selection.read(cx).active_source())
            .flatten();
        let last_target_on_page = match self.page {
            GalleryPage::Examples => self.last_public_target,
            GalleryPage::Components => Some(self.last_target),
            GalleryPage::Workspace => None,
        };
        let Some(index) = active_source
            .and_then(|source| {
                self.examples
                    .iter()
                    .position(|example| ParamId::from_static(example.label) == source)
            })
            .or_else(|| {
                self.examples
                    .iter()
                    .position(|example| example.view.focused(window, cx))
            })
            .or(last_target_on_page)
        else {
            return;
        };
        self.examples[index].view.cancel(window, cx);
        let panel = cx.weak_entity();
        // Deliver Cancel before editing the host's value or undo history.
        window.defer(cx, move |_, cx| {
            let _ = panel.update(cx, |panel, cx| {
                let grouped = panel.selection_examples.contains(&index);
                if command == "replace" || !grouped {
                    let example = &panel.examples[index];
                    example.model.update(cx, |model, _| {
                        if command == "replace" {
                            model.replace();
                        } else if command == "undo" {
                            model.undo();
                        } else {
                            model.redo();
                        }
                    });
                    example.view.notify(cx);
                    if grouped {
                        panel.history.reset();
                    }
                } else if grouped {
                    let (status, values) = if command == "undo" {
                        ("Undo", panel.history.undo())
                    } else {
                        ("Redo", panel.history.redo())
                    };
                    if let Some(values) = values {
                        Self::apply_snapshots(&panel.examples, status, values, cx);
                    }
                }
                cx.notify();
            });
        });
        cx.stop_propagation();
    }
}

fn selection_examples(
    examples: &mut Vec<Example>,
    selection: &Entity<SelectionContext>,
    window: &mut Window,
    check_capture: bool,
    cx: &mut Context<Panel>,
) {
    // The range from A to C spans both columns.
    for (label, initial) in [
        ("A", ParamValue::Number(10.)),
        ("Enabled", ParamValue::Boolean(false)),
        ("Other flag", ParamValue::Boolean(true)),
        ("C", ParamValue::Number(20.)),
        ("Angle A", ParamValue::Number(35.)),
        ("Angle B", ParamValue::Number(125.)),
        ("Color A · S 25%", ParamValue::Color([0.8, 0.6, 0.6, 1.])),
        ("Color B · S 50%", ParamValue::Color([0.3, 0.6, 0.3, 1.])),
        ("Name A", ParamValue::String("Salmon".into())),
        ("Name B", ParamValue::String("Trout".into())),
    ] {
        let model = cx.new(|_| {
            Model::new(
                initial.clone(),
                match &initial {
                    ParamValue::Number(_) => ParamValue::Number(42.),
                    ParamValue::Boolean(value) => ParamValue::Boolean(!value),
                    ParamValue::Color(_) => ParamValue::Color([1., 0.75, 0., 1.]),
                    ParamValue::String(_) => ParamValue::String("External".into()),
                    ParamValue::Vector { .. } => unreachable!(),
                },
            )
        });
        let id = ParamId::from_static(label);
        let view = match initial {
            ParamValue::Number(_) => Control::Number(cx.new(|cx| {
                let read = model.clone();
                let constraints = if label == "C" {
                    NumberConstraints {
                        min: Some(0.),
                        max: Some(100.),
                        ..Default::default()
                    }
                } else {
                    NumberConstraints::default()
                };
                let mut field = Number::new(
                    id,
                    label,
                    constraints,
                    move |cx| read.read(cx).number(),
                    window,
                    cx,
                );
                if label.starts_with("Angle") {
                    field = field.with_angle_dial(45.);
                }
                field.with_selection(selection.clone(), cx)
            })),
            ParamValue::Color(_) => Control::Color(cx.new(|cx| {
                let read = model.clone();
                Color::new(id, move |cx| read.read(cx).color(), window, cx)
                    .with_selection(selection.clone(), cx)
            })),
            ParamValue::Boolean(_) => Control::Boolean(cx.new(|cx| {
                let read = model.clone();
                Boolean::new(
                    id,
                    label,
                    BooleanKind::Checkbox,
                    move |cx| read.read(cx).boolean(),
                    window,
                    cx,
                )
                .with_selection(selection.clone(), cx)
            })),
            ParamValue::String(_) => Control::String(cx.new(|cx| {
                let read = model.clone();
                InputString::new(id, label, move |cx| read.read(cx).string(), window, cx)
                    .with_selection(selection.clone(), cx)
            })),
            ParamValue::Vector { .. } => unreachable!(),
        };
        examples.push(Example {
            label,
            model,
            view,
            width: px(0.),
            release_pending: check_capture,
        });
    }
}

fn vector_examples(
    examples: &mut Vec<Example>,
    window: &mut Window,
    check_capture: bool,
    cx: &mut Context<Panel>,
) {
    let bounds = NumberConstraints {
        min: Some(-100.),
        max: Some(100.),
        ..Default::default()
    };
    let positive = NumberConstraints {
        min: Some(0.),
        ..Default::default()
    };
    for (label, values) in [
        ("Vec", &[1., 2., 3.][..]),
        ("Translate", &[10., 20.]),
        ("Position", &[24., -12.]),
        ("Size", &[100., 250.]),
        ("Size (zero)", &[0., 250.]),
    ] {
        let initial = VectorValue::try_from(values).unwrap();
        let alternate = VectorValue::try_from(&[0.; 4][..values.len()]).unwrap();
        let model = cx.new(|_| Model::new(initial.into(), alternate.into()));
        let id = ParamId::from_static(label);
        let view = cx.new(|cx| {
            let read = model.clone();
            if label == "Vec" {
                let step = NumberConstraints {
                    step: Some(0.1),
                    ..Default::default()
                };
                let components =
                    ["First", "Second", "Third"].map(|name| VectorComponent::new(name, step));
                return VectorInput::new(
                    id,
                    components,
                    move |cx| read.read(cx).vector(),
                    window,
                    cx,
                )
                .unwrap();
            }
            let read_pair = move |cx: &App| read.read(cx).vector().as_slice().try_into().unwrap();
            match label {
                "Translate" => VectorInput::translate(id, [bounds; 2], read_pair, window, cx),
                "Position" => VectorInput::position(id, [bounds; 2], read_pair, window, cx),
                _ => VectorInput::size(id, [positive; 2], read_pair, window, cx),
            }
        });
        examples.push(Example {
            label,
            width: px(224.),
            model,
            view: Control::Vector(view),
            release_pending: check_capture,
        });
    }
}

fn time_and_easing_examples(
    examples: &mut Vec<Example>,
    window: &mut Window,
    check_capture: bool,
    cx: &mut Context<Panel>,
) {
    for (label, fps, frames) in [
        ("Timecode · 24 fps", 24, 1476.),
        ("Timecode · 30 fps", 30, 30.),
    ] {
        let model = cx.new(|_| Model::new(ParamValue::Number(frames), ParamValue::Number(29.)));
        let view = cx.new(|cx| {
            let model = model.clone();
            Timecode::new(
                ParamId::from_static(label),
                label,
                fps,
                move |cx| model.read(cx).number() as i64,
                window,
                cx,
            )
            .with_bounds(0..=100_000)
        });
        examples.push(Example {
            label,
            width: px(224.),
            model,
            view: Control::Timecode(view),
            release_pending: check_capture,
        });
    }
    let label = "Cubic Bézier";
    let model = cx.new(|_| {
        Model::new(
            VectorValue::try_from([0.25, 0.1, 0.25, 1.]).unwrap().into(),
            VectorValue::try_from([0.42, 0., 0.58, 1.]).unwrap().into(),
        )
    });
    let view = cx.new(|cx| {
        let model = model.clone();
        CubicBezier::new(
            ParamId::from_static(label),
            move |cx| model.read(cx).vector().as_slice().try_into().unwrap(),
            window,
            cx,
        )
    });
    examples.push(Example {
        label,
        width: px(224.),
        model,
        view: Control::Bezier(view),
        release_pending: check_capture,
    });
}

fn basic_examples(
    examples: &mut Vec<Example>,
    window: &mut Window,
    check_capture: bool,
    cx: &mut Context<Panel>,
) {
    for (label, caption, kind, disabled) in [
        ("ButtonToggle", "Toggle", BooleanKind::ButtonToggle, false),
        ("Checkbox", "Enabled", BooleanKind::Checkbox, false),
        ("Checkbox off", "Disabled", BooleanKind::Checkbox, true),
        ("Switch", "Enabled", BooleanKind::Switch, false),
    ] {
        let model = cx.new(|_| Model::new(ParamValue::Boolean(false), ParamValue::Boolean(true)));
        let view = cx.new(|cx| {
            let model = model.clone();
            Boolean::new(
                ParamId::from_static(label),
                caption,
                kind,
                move |cx| model.read(cx).boolean(),
                window,
                cx,
            )
            .with_disabled(disabled)
        });
        examples.push(Example {
            label,
            width: px(224.),
            model,
            view: Control::Boolean(view),
            release_pending: check_capture,
        });
    }
    let model = cx.new(|_| {
        Model::new(
            ParamValue::String("Baby salmon".into()),
            ParamValue::String("Trout".into()),
        )
    });
    let view = cx.new(|cx| {
        let model = model.clone();
        InputString::new(
            ParamId::from_static("String"),
            "String",
            move |cx| model.read(cx).string(),
            window,
            cx,
        )
        .with_reset("Baby salmon")
    });
    examples.push(Example {
        label: "String",
        width: px(224.),
        model,
        view: Control::String(view),
        release_pending: false,
    });
    for (label, width, icon_only, drum) in [
        ("Radio", 224., false, false),
        ("Radio (84 px)", 84., true, false),
        ("Input Drum", 240., false, true),
    ] {
        let options = ["apple", "banana", "cherry"]
            .into_iter()
            .zip(["●", "◆", "▲"])
            .map(|(value, icon)| {
                let option = ChoiceOption::new(value, value);
                if icon_only {
                    option.with_icon(icon)
                } else {
                    option
                }
            })
            .collect();
        let model = cx.new(|_| {
            Model::new(
                ParamValue::String("apple".into()),
                ParamValue::String("cherry".into()),
            )
        });
        let view = cx.new(|cx| {
            let model = model.clone();
            let create = if drum { Choice::drum } else { Choice::radio };
            create(
                ParamId::from_static(label),
                label,
                options,
                move |cx: &App| model.read(cx).string(),
                window,
                cx,
            )
        });
        examples.push(Example {
            label,
            width: px(width),
            model,
            view: Control::Choice(view),
            release_pending: check_capture,
        });
    }
}

fn dropdown_examples(examples: &mut Vec<Example>, window: &mut Window, cx: &mut Context<Panel>) {
    let fruits = ["apple", "banana", "cherry", "pineapple", "grape"]
        .into_iter()
        .map(|name| ChoiceOption::new(name, name))
        .collect();
    let long = (1..=96)
        .map(|take| {
            let name = format!("Take {take:02}");
            ChoiceOption::new(name.clone(), name)
        })
        .collect();
    for (label, initial, alternate, options) in [
        ("Dropdown", "banana", "cherry", fruits),
        ("Long list", "Take 48", "Take 01", long),
    ] {
        let model = cx.new(|_| {
            Model::new(
                ParamValue::String(initial.into()),
                ParamValue::String(alternate.into()),
            )
        });
        let view = cx.new(|cx| {
            let model = model.clone();
            Dropdown::new(
                ParamId::from_static(label),
                label,
                options,
                move |cx| model.read(cx).string(),
                window,
                cx,
            )
        });
        examples.push(Example {
            label,
            width: px(224.),
            model,
            view: Control::Dropdown(view),
            release_pending: false,
        });
    }
}

fn gallery_gutter(width: Pixels) -> Pixels {
    if width >= px(960.) {
        px(40.)
    } else if width >= px(720.) {
        px(32.)
    } else {
        px(24.)
    }
}

fn gallery_width(window: &Window) -> Pixels {
    let width = window.viewport_size().width;
    (width - gallery_gutter(width) * 2.).clamp(px(0.), px(740.))
}

fn gallery_article(title: &'static str, window: &Window, body: impl IntoElement) -> Div {
    let width = window.viewport_size().width;
    div().w_full().px(gallery_gutter(width)).py(px(32.)).child(
        div()
            .mx_auto()
            .max_w(px(740.))
            .w_full()
            .flex()
            .flex_col()
            .gap(px(32.))
            .debug_selector(|| "gallery-article".into())
            .child(
                div()
                    .id("gallery-page-heading")
                    .role(gpui::Role::Heading)
                    .aria_level(1)
                    .text_size(if width < px(720.) { px(30.4) } else { px(32.) })
                    .line_height(if width < px(720.) { px(38.) } else { px(40.) })
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(body),
    )
}

fn gallery_section(title: &'static str, body: impl IntoElement) -> Div {
    div()
        .flex()
        .flex_col()
        .debug_selector(move || title.into())
        .child(
            div()
                .id(title)
                .role(gpui::Role::Heading)
                .aria_level(3)
                .text_size(px(21.6))
                .line_height(px(27.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(title),
        )
        .child(div().pt(px(56.)).pb(px(32.)).child(body))
}

const DEMO_PREVIEW: Pixels = px(240.);
const DEMO_DIVIDER_GAP: Pixels = px(32.);
const DEMO_TWO_COLUMNS: Pixels = px(540.);

fn gallery_columns(
    name: &'static str,
    primary: impl IntoElement,
    aside: impl IntoElement,
    width: Pixels,
    style: &StyleProfile,
) -> Div {
    let stacked = width < DEMO_TWO_COLUMNS;
    div()
        .flex()
        .items_start()
        .when(stacked, |layout| layout.flex_col().gap(px(16.)))
        .child(
            div()
                .w_full()
                .max_w(DEMO_PREVIEW)
                .flex_none()
                .debug_selector(move || format!("{name} preview"))
                .child(primary),
        )
        .child(
            div()
                .min_w_0()
                .when_else(
                    stacked,
                    |aside| aside.w_full(),
                    |aside| {
                        aside
                            .flex_1()
                            .ml(DEMO_DIVIDER_GAP)
                            .pl(DEMO_DIVIDER_GAP)
                            .border_l_1()
                            .border_color(style.colors.border)
                    },
                )
                .debug_selector(move || format!("{name} aside"))
                .child(aside),
        )
}

impl Panel {
    fn time_and_easing_section(
        &self,
        window: &Window,
        style: &StyleProfile,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let themed = StyleProfile::active(window, cx).is_some();
        let label_width = if themed {
            self.examples
                .iter()
                .filter(|example| matches!(example.view, Control::Timecode(_)))
                .map(|example| style.measure_text(example.label, window))
                .fold(px(95.), Pixels::max)
                .ceil()
                .min(gallery_width(window) * 0.44)
        } else {
            px(95.)
        };
        div().flex().flex_col().gap(px(9.)).children(
            self.examples
                .iter()
                .filter(|example| matches!(example.view, Control::Timecode(_) | Control::Bezier(_)))
                .map(|example| {
                    let input = div()
                        .flex()
                        .flex_wrap()
                        .gap(style.metrics.gap)
                        .items_center()
                        .child(example.view.element())
                        .children(matches!(example.view, Control::Bezier(_)).then(|| {
                            let value = example.model.read(cx).vector();
                            let [x1, y1, x2, y2] = value.as_slice() else {
                                unreachable!()
                            };
                            div()
                                .text_color(style.colors.muted)
                                .child(format!("[{x1:.2}, {y1:.2}, {x2:.2}, {y2:.2}]"))
                        }));
                    parameter_row_with_style(
                        example.label,
                        label_width,
                        example.width,
                        input,
                        style,
                    )
                }),
        )
    }

    fn vector_section(&self, style: &StyleProfile, cx: &Context<Self>) -> impl IntoElement {
        div().flex().flex_col().gap(px(9.)).children(
            self.examples
                .iter()
                .filter(|example| matches!(example.view, Control::Vector(_)))
                .map(|example| {
                    let input = div()
                        .flex()
                        .flex_wrap()
                        .gap(style.metrics.gap)
                        .items_center()
                        .child(example.view.element())
                        .children((example.label == "Translate").then(|| {
                            let value = example.model.read(cx).vector();
                            div().text_color(style.colors.muted).child(format!(
                                "X {}  Y {}",
                                value.as_slice()[0],
                                value.as_slice()[1]
                            ))
                        }));
                    parameter_row_with_style(example.label, px(95.), example.width, input, style)
                }),
        )
    }

    fn selection_section(&self, style: &StyleProfile, cx: &Context<Self>) -> impl IntoElement {
        let palette = self.palette();
        let examples = &self.examples[self.selection_examples.clone()];
        let order = self
            .selection
            .read(cx)
            .selected()
            .iter()
            .filter_map(|id| {
                examples
                    .iter()
                    .find(|example| ParamId::from_static(example.label) == *id)
                    .map(|example| example.label)
            })
            .collect::<Vec<_>>()
            .join(" → ");
        div()
            .flex()
            .flex_col()
            .gap(px(9.))
            .child(
                div()
                    .text_color(style.colors.muted)
                    .child("Ctrl / Shift-click to select; click a selected field to edit."),
            )
            .children(examples.chunks(2).map(|row| {
                div()
                    .flex()
                    .gap(px(12.))
                    .children(row.iter().map(|example| {
                        let item = example.model.read(cx);
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_color(style.colors.muted)
                                    .child(format!("{} · {}", example.label, item.status)),
                            )
                            .child(selectable(
                                self.selection.clone(),
                                ParamId::from_static(example.label),
                                palette,
                                example.view.element(),
                            ))
                    }))
            }))
            .child(
                div()
                    .text_color(style.colors.muted)
                    .child(if order.is_empty() {
                        "No selection".into()
                    } else {
                        format!("Order: {order}  (last = anchor)")
                    }),
            )
    }

    fn dropdown_section(&self, style: &StyleProfile, cx: &Context<Self>) -> impl IntoElement {
        let palette = self.palette();
        let panel = cx.weak_entity();
        let help = tooltip_with_focus(
            "picker-help",
            Tooltip::text("Dropdown keyboard shortcuts"),
            self.tooltips.clone(),
            &self.help_focus,
            div()
                .relative()
                .child(
                    Button::new("dropdown-help", "Keys")
                        .with_subtle(true)
                        .render_with_style(
                            style,
                            cx.listener(|this, _, _, cx| {
                                this.help_open = !this.help_open;
                                cx.notify();
                            }),
                        )
                        .track_focus(&self.help_focus)
                        .debug_selector(|| "dropdown-help-trigger".into()),
                )
                .child(
                    canvas(
                        |_, _, _| (),
                        move |bounds, (), window, cx| {
                            let _ = panel.update(cx, |this, cx| {
                                if this.help_anchor != bounds {
                                    this.help_anchor = bounds;
                                    if this.help_open {
                                        let panel = cx.weak_entity();
                                        window.defer(cx, move |_, cx| {
                                            let _ = panel.update(cx, |_, cx| cx.notify());
                                        });
                                    }
                                }
                            });
                        },
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
                ),
        )
        .into_any_element();
        let rows = self
            .examples
            .iter()
            .filter(|example| matches!(example.view, Control::Dropdown(_)))
            .map(|example| {
                let tip = if example.label == "Long list" {
                    Tooltip::details(
                        "96 takes",
                        "Wheel to scroll. Start at Take 48 and type 72 to filter.",
                    )
                } else {
                    Tooltip::text("Type to filter. Try bnn for banana.")
                };
                parameter_row_with_style(
                    example.label,
                    px(95.),
                    example.width,
                    tooltip_with_focus(
                        example.label,
                        tip,
                        self.tooltips.clone(),
                        &example.view.focus_handle(cx),
                        example.view.element(),
                    ),
                    style,
                )
                .debug_selector(move || format!("picker {}", example.label))
            });
        let close = cx.weak_entity();
        div()
            .relative()
            .child(parameter_group(
                "dropdown-examples",
                "Dropdown",
                self.dropdowns_open,
                Some(help),
                rows,
                palette,
                cx.listener(|this, _, window, cx| {
                    this.dropdowns_open = !this.dropdowns_open;
                    if !this.dropdowns_open {
                        this.help_open = false;
                        for example in &this.examples {
                            if matches!(example.view, Control::Dropdown(_)) {
                                example.view.cancel(window, cx);
                            }
                        }
                    }
                    cx.notify();
                }),
            ))
            .children(self.help_open.then(|| {
                Popover::new(self.help_anchor, PopoverPlacement::BottomStart)
                    .with_gap(px(4.))
                    .light(
                        "picker-shortcuts",
                        div()
                            .debug_selector(|| "dropdown-help-popup".into())
                            .flex()
                            .flex_col()
                            .gap(px(9.))
                            .w(px(224.))
                            .p(px(9.))
                            .rounded(px(13.))
                            .shadow_md()
                            .border_1()
                            .border_color(palette.border)
                            .bg(palette.surface())
                            .text_color(palette.foreground)
                            .child(div().font_weight(FontWeight::BOLD).child("Dropdown keys"))
                            .child(div().child("↑ / ↓ Preview · Enter Confirm · Esc Restore"))
                            .child(
                                Button::new("close-dropdown-help", "Close")
                                    .with_subtle(true)
                                    .render(
                                        palette,
                                        cx.listener(|this, _, _, cx| {
                                            this.help_open = false;
                                            cx.notify();
                                        }),
                                    )
                                    .debug_selector(|| "dropdown-help-close".into()),
                            ),
                        move |_, _, cx| {
                            let _ = close.update(cx, |this, cx| {
                                this.help_open = false;
                                cx.notify();
                            });
                        },
                    )
            }))
    }
}

impl Render for Panel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = self.palette();
        let appearance = StyleProfile::active(window, cx).cloned();
        let mut style = appearance
            .clone()
            .unwrap_or_else(|| StyleProfile::tweeq(palette));
        if appearance.is_none() {
            style.colors.window = rgb(match (self.dark, self.page) {
                (true, GalleryPage::Examples) => 0x1b1b1f,
                (true, _) => 0x111111,
                (false, _) => 0xffffff,
            })
            .into();
        }
        #[cfg(feature = "kit")]
        let styles =
            div()
                .flex()
                .gap(px(2.))
                .children(
                    ["Tweeq", "Kit"]
                        .into_iter()
                        .enumerate()
                        .map(|(index, name)| {
                            let kit = index == 1;
                            Button::new(("window-style", index), name)
                                .with_subtle(self.use_kit_style != kit)
                                .render_with_style(
                                    &style,
                                    cx.listener(move |this, _, window, cx| {
                                        this.use_kit_style = kit;
                                        this.apply_style(window, cx);
                                        cx.notify();
                                    }),
                                )
                                .debug_selector(move || name.into())
                        }),
                );
        let theme = Button::new("theme", if self.dark { "Light" } else { "Dark" })
            .with_subtle(true)
            .render_with_style(&style, cx.listener(|this, _, _, cx| this.toggle_theme(cx)));
        let header = div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .px(px(16.))
            .py(px(6.))
            .flex_none()
            .border_b_1()
            .border_color(style.colors.border)
            .child(
                div().flex().flex_wrap().gap(px(2.)).children(
                    [
                        (GalleryPage::Examples, "Examples"),
                        (GalleryPage::Components, "Components"),
                        (GalleryPage::Workspace, "Workspace"),
                    ]
                    .into_iter()
                    .map(|(page, label)| {
                        Button::new(("gallery-page", page as usize), label)
                            .with_subtle(self.page != page)
                            .render_with_style(
                                &style,
                                cx.listener(move |this, _, window, cx| {
                                    if this.page != page {
                                        this.page = page;
                                        this.expanded_example = None;
                                        this.help_open = false;
                                        window.focus(&this.focus, cx);
                                        cx.notify();
                                    }
                                }),
                            )
                            .debug_selector(move || label.into())
                    }),
                ),
            )
            .child({
                let controls = div().flex().gap(px(4.)).items_center();
                #[cfg(feature = "kit")]
                let controls = controls.child(styles);
                controls.child(theme)
            });
        let scroll = match self.page {
            GalleryPage::Examples => &self.example_scroll,
            GalleryPage::Components => &self.scroll,
            GalleryPage::Workspace => &self.workspace_scroll,
        };
        let page = match self.page {
            GalleryPage::Examples => {
                public_examples::render(self, window, &style, cx).into_any_element()
            }
            GalleryPage::Components => self.components_page(window, &style, cx).into_any_element(),
            GalleryPage::Workspace => self.workspace_page(window).into_any_element(),
        };
        div()
            .id("examples")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_down))
            .size_full()
            .flex()
            .flex_col()
            .bg(style.colors.window)
            .text_color(style.colors.foreground)
            .font_family(style.font.clone().unwrap_or_else(|| self.font.into()))
            .text_size(style.text_size)
            .line_height(style.line_height)
            .children(self.expanded_example.is_none().then_some(header))
            .children(
                (self.page == GalleryPage::Workspace)
                    .then(|| self.workspace_navigation(&style, cx)),
            )
            .child(
                div()
                    .id((
                        "gallery-scroll",
                        self.page as usize * 4
                            + if self.page == GalleryPage::Workspace {
                                self.workspace_topic as usize
                            } else {
                                usize::from(self.expanded_example.is_some())
                            },
                    ))
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .debug_selector(|| "gallery-scroll".into())
                    .when(self.expanded_example.is_none(), |body| {
                        body.track_scroll(scroll)
                    })
                    .child(page),
            )
            .child(self.tooltips.clone())
    }
}

impl Panel {
    fn components_page(&self, window: &Window, style: &StyleProfile, cx: &Context<Self>) -> Div {
        let width = gallery_width(window);
        let aside_width = if width >= DEMO_TWO_COLUMNS {
            width - DEMO_PREVIEW - DEMO_DIVIDER_GAP * 2. - px(1.)
        } else {
            width
        };
        let inputs = &self.examples[..self.selection_examples.start];
        let demo = |label| {
            inputs
                .iter()
                .find(|example| example.label == label)
                .expect("named component demo")
        };
        let variants = |lead: &'static str, includes: fn(&Example) -> bool, extra: Option<Div>| {
            let rows = || {
                inputs
                    .iter()
                    .filter(|example| example.label != lead && includes(example))
            };
            let label_width = rows()
                .map(|example| style.measure_text(example.label, window))
                .fold(px(60.), Pixels::max)
                .ceil()
                .min(aside_width * 0.42);
            gallery_columns(
                lead,
                demo(lead).view.element(),
                div()
                    .flex()
                    .flex_col()
                    .gap(px(9.))
                    .children(rows().map(|example| {
                        parameter_row_with_style(
                            example.label,
                            label_width,
                            example.width,
                            example.view.element(),
                            style,
                        )
                    }))
                    .children(extra),
                width,
                style,
            )
        };
        let drum = demo("Input Drum");
        let buttons = parameter_row_with_style(
            "Button",
            px(95.),
            px(224.),
            input_group(GroupAxis::Horizontal, 2, |index, position| {
                let button = if index == 0 {
                    Button::new(
                        "action",
                        if self.actions == 0 {
                            "Action".into()
                        } else {
                            gpui::SharedString::from(format!("Action ({})", self.actions))
                        },
                    )
                    .with_icon("▶")
                    .with_chevron(true)
                } else {
                    Button::new("disabled-action", "Disabled").with_disabled(true)
                };
                button.with_position(position).render_with_style(
                    style,
                    cx.listener(|this, _, _, cx| {
                        this.actions = this.actions.saturating_add(1);
                        cx.notify();
                    }),
                )
            }),
            style,
        );
        gallery_article(
            "Components",
            window,
            div()
                .flex()
                .flex_col()
                .child(
                    div()
                        .id("input-components-heading")
                        .role(gpui::Role::Heading)
                        .aria_level(2)
                        .text_size(px(26.4))
                        .line_height(px(33.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .border_b_1()
                        .border_color(style.colors.border)
                        .pb(px(5.))
                        .mb(px(32.))
                        .child("Input Components"),
                )
                .child(gallery_section(
                    "Input Drum",
                    gallery_columns(
                        "Input Drum",
                        div()
                            .debug_selector(|| "gallery-drum".into())
                            .child(drum.view.element()),
                        div().text_color(style.colors.muted).child(
                            "Scrub left or right, click a neighboring option, or use the wheel.",
                        ),
                        width,
                        style,
                    ),
                ))
                .child(gallery_section(
                    "Number",
                    variants(
                        "Number",
                        |example| {
                            matches!(example.view, Control::Number(_))
                                && !example.label.starts_with("Angle")
                        },
                        None,
                    ),
                ))
                .child(gallery_section(
                    "Angle",
                    variants("Angle", |example| example.label.starts_with("Angle"), None),
                ))
                .child(gallery_section(
                    "Color",
                    variants(
                        "Color",
                        |example| matches!(example.view, Control::Color(_)),
                        None,
                    ),
                ))
                .child(gallery_section(
                    "Buttons and switches",
                    variants(
                        "Checkbox",
                        |example| matches!(example.view, Control::Boolean(_)),
                        Some(buttons),
                    ),
                ))
                .child(gallery_section(
                    "Radio and text",
                    variants(
                        "Radio",
                        |example| {
                            matches!(example.view, Control::String(_) | Control::Choice(_))
                                && example.label != "Input Drum"
                        },
                        None,
                    ),
                ))
                .child(gallery_section(
                    "Dropdown",
                    self.dropdown_section(style, cx),
                ))
                .child(gallery_section(
                    "Coordinates and dimensions",
                    self.vector_section(style, cx),
                ))
                .child(gallery_section(
                    "Time and easing",
                    self.time_and_easing_section(window, style, cx),
                ))
                .child(gallery_section(
                    "Multiple selection",
                    self.selection_section(style, cx),
                ))
                .child(self.advanced.clone()),
        )
    }

    fn workspace_navigation(&self, style: &StyleProfile, cx: &Context<Self>) -> Div {
        div()
            .flex()
            .flex_wrap()
            .flex_none()
            .gap(px(4.))
            .px(px(16.))
            .py(px(6.))
            .border_b_1()
            .border_color(style.colors.border)
            .children(
                [
                    (WorkspaceTopic::Timeline, "Timeline & Ruler"),
                    (WorkspaceTopic::Panes, "Panes"),
                    (WorkspaceTopic::Dialogs, "Dialogs"),
                ]
                .map(|(topic, label)| {
                    Button::new(("workspace-topic", topic as usize), label)
                        .with_subtle(self.workspace_topic != topic)
                        .render_with_style(
                            style,
                            cx.listener(move |this, _, window, cx| {
                                if this.workspace_topic != topic {
                                    this.workspace_topic = topic;
                                    this.workspace_scroll.set_offset(gpui::Point::default());
                                    window.focus(&this.focus, cx);
                                    cx.notify();
                                }
                            }),
                        )
                        .debug_selector(move || label.into())
                }),
            )
    }

    fn workspace_page(&self, window: &Window) -> Div {
        let body = match self.workspace_topic {
            WorkspaceTopic::Timeline => self.workspace.clone().into_any_element(),
            WorkspaceTopic::Panes => self.panes.clone().into_any_element(),
            WorkspaceTopic::Dialogs => div().children(self.modals.clone()).into_any_element(),
        };
        gallery_article("Workspace", window, body)
    }
}

struct Advanced {
    shuffle: [(Entity<Shuffle>, Model); 2],
    code: Entity<Code>,
    code_model: Entity<Model>,
    complex: Entity<Complex>,
    object: Entity<BTreeMap<ParamId, Model>>,
    last_field: ParamId,
    palette: NumberPalette,
    _edits: Vec<Subscription>,
}

#[derive(Clone, Copy)]
enum HistoryCommand {
    Undo,
    Redo,
    Replace,
}

impl HistoryCommand {
    fn apply(self, model: &mut Model) {
        match self {
            Self::Undo => model.undo(),
            Self::Redo => model.redo(),
            Self::Replace => model.replace(),
        }
    }
}

impl Advanced {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let shuffle = [
            (
                cx.new(|_| Shuffle::new("Shuffle color name")),
                Model::new(
                    ParamValue::String("red".into()),
                    ParamValue::String("blue".into()),
                ),
            ),
            (
                cx.new(|_| Shuffle::new("Shuffle number")),
                Model::new(ParamValue::Number(10.), ParamValue::Number(17.)),
            ),
        ];
        let mut edits = Vec::new();
        for (index, (view, _)) in shuffle.iter().enumerate() {
            edits.push(cx.subscribe(view, move |this, _, _, cx| {
                let model = &mut this.shuffle[index].1;
                let next = match &model.value {
                    ParamValue::String(value) => {
                        ParamValue::String(if value == "red" { "blue" } else { "red" }.into())
                    }
                    ParamValue::Number(value) => ParamValue::Number((value + 7.) % 100.),
                    _ => unreachable!(),
                };
                model.change(next);
                cx.notify();
            }));
        }
        let code_model = cx.new(|_| {
            Model::new(
                ParamValue::String("// Edit this text\nlet opacity = 0.75;\n".into()),
                ParamValue::String("// External update\nlet opacity = 1.0;\n".into()),
            )
        });
        let code = cx.new(|cx| {
            let model = code_model.clone();
            Code::new(
                ParamId::from_static("code-example"),
                "Code",
                move |cx| model.read(cx).string(),
                window,
                cx,
            )
            .with_language("javascript")
        });
        edits.push(cx.subscribe(&code, |this, _, event, cx| {
            this.code_model.update(cx, |model, _| model.edit(event));
            cx.notify();
        }));

        let specs = object_fields();
        let last_field = specs[0].0.id;
        let mut models = BTreeMap::new();
        let fields = specs
            .into_iter()
            .map(|(field, value)| {
                models.insert(field.id, Model::new(value.clone(), value));
                field
            })
            .collect::<Vec<_>>();
        let object = cx.new(|_| models);
        let complex = cx.new(|cx| {
            let object = object.clone();
            Complex::new(
                fields,
                move |id, cx| object.read(cx).get(&id).map(|model| model.value.clone()),
                window,
                cx,
            )
            .with_title("Complex · object schema")
        });
        edits.push(cx.subscribe(&complex, |this, _, event, cx| {
            this.last_field = event.field;
            this.object.update(cx, |object, _| {
                object
                    .get_mut(&event.field)
                    .unwrap()
                    .edit_exact(&event.event, |value| value);
            });
            cx.notify();
        }));
        Self {
            shuffle,
            code,
            code_model,
            complex,
            object,
            last_field,
            palette: NumberPalette::default(),
            _edits: edits,
        }
    }

    fn set_palette(&mut self, palette: NumberPalette, cx: &mut Context<Self>) {
        self.palette = palette;
        for (view, _) in &self.shuffle {
            view.update(cx, |view, cx| view.set_palette(palette, cx));
        }
        self.code
            .update(cx, |code, cx| code.set_palette(palette, cx));
        self.complex
            .update(cx, |complex, cx| complex.set_palette(palette, cx));
        cx.notify();
    }

    fn code_history(
        &mut self,
        command: HistoryCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.code.update(cx, |code, cx| code.cancel(window, cx));
        self.code_model.update(cx, |model, _| command.apply(model));
        self.code.update(cx, |_, cx| cx.notify());
        cx.notify();
    }

    fn field_history(
        &mut self,
        command: HistoryCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = self
            .complex
            .read(cx)
            .focused_field(window, cx)
            .unwrap_or(self.last_field);
        self.complex
            .update(cx, |complex, cx| complex.cancel_field(id, window, cx));
        let view = cx.weak_entity();
        window.defer(cx, move |_, cx| {
            let _ = view.update(cx, |this, cx| {
                this.object
                    .update(cx, |object, _| command.apply(object.get_mut(&id).unwrap()));
                this.complex
                    .update(cx, |complex, cx| complex.refresh_field(id, cx));
                cx.notify();
            });
        });
    }
}

fn object_fields() -> [(ComplexField, ParamValue); 8] {
    let field = |name, label, input| ComplexField::new(ParamId::from_static(name), label, input);
    let axis = NumberConstraints {
        step: Some(1.),
        ..Default::default()
    };
    [
        (
            field(
                "opacity",
                "Opacity",
                ComplexInput::Number(NumberConstraints {
                    min: Some(0.),
                    max: Some(1.),
                    step: Some(0.01),
                    ..Default::default()
                }),
            ),
            ParamValue::Number(0.75),
        ),
        (
            field(
                "rotation",
                "Rotation",
                ComplexInput::Angle {
                    constraints: axis,
                    snap_degrees: 15.,
                },
            ),
            ParamValue::Number(35.),
        ),
        (
            field(
                "visible",
                "Visible",
                ComplexInput::Boolean(BooleanKind::Switch),
            ),
            ParamValue::Boolean(true),
        ),
        (
            field("name", "Name", ComplexInput::String)
                .with_string_validator(|text| !text.trim().is_empty()),
            ParamValue::String("Layer A".into()),
        ),
        (
            field(
                "time",
                "Time",
                ComplexInput::Time {
                    fps: 24,
                    bounds: 0..=100_000,
                    format: TimecodeFormat::Frames,
                },
            ),
            ParamValue::Number(1476.),
        ),
        (
            field("tint", "Tint", ComplexInput::Color { alpha: true }),
            ParamValue::String("#33669980".into()),
        ),
        (
            field("position", "Position", ComplexInput::Position([axis; 2])),
            VectorValue::pair([24., -12.]).into(),
        ),
        (
            field(
                "source",
                "Source",
                ComplexInput::Code {
                    language: "javascript".into(),
                    read_only: true,
                },
            ),
            ParamValue::String("// Read-only schema field\nreturn opacity;\n".into()),
        ),
    ]
}

impl Render for Advanced {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = self.palette;
        let themed = StyleProfile::active(window, cx).is_some();
        let style = StyleProfile::active(window, cx)
            .cloned()
            .unwrap_or_else(|| StyleProfile::tweeq(palette));
        let shuffle_rows = self
            .shuffle
            .iter()
            .enumerate()
            .map(|(index, (view, model))| {
                let label = ["Color name", "Number"][index];
                let (row, target) = [
                    ("shuffle-color-row", "color"),
                    ("shuffle-number-row", "number"),
                ][index];
                let value = value_label(&model.value);
                let value_width = if themed {
                    style
                        .measure_text(value.clone(), window)
                        .ceil()
                        .max(px(36.))
                } else {
                    px(55.)
                };
                parameter_row_with_style(
                    label,
                    px(94.),
                    px(260.),
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(6.))
                        .child(view.clone())
                        .child(div().w(value_width).flex_none().child(value))
                        .children(
                            [
                                ("Undo", HistoryCommand::Undo),
                                ("Redo", HistoryCommand::Redo),
                            ]
                            .map(|(label, command)| {
                                Button::new(label, label)
                                    .with_subtle(true)
                                    .render_with_style(
                                        &style,
                                        cx.listener(move |this, _, _, cx| {
                                            command.apply(&mut this.shuffle[index].1);
                                            cx.notify();
                                        }),
                                    )
                                    .flex_none()
                                    .aria_label(format!("{label} {target} shuffle"))
                            }),
                        )
                        .child(
                            div()
                                .flex_none()
                                .text_color(style.colors.muted)
                                .child(format!("Undo {}", model.undo.len())),
                        ),
                    &style,
                )
                .id(row)
            });
        let code_buttons = [
            ("Undo committed", HistoryCommand::Undo),
            ("Redo committed", HistoryCommand::Redo),
            ("Replace text", HistoryCommand::Replace),
        ]
        .map(|(label, command)| {
            Button::new(label, label)
                .with_subtle(true)
                .render_with_style(
                    &style,
                    cx.listener(move |this, _, window, cx| this.code_history(command, window, cx)),
                )
        });
        let field_buttons = [
            ("Undo field", HistoryCommand::Undo),
            ("Redo field", HistoryCommand::Redo),
        ]
        .map(|(label, command)| {
            Button::new(label, label)
                .with_subtle(true)
                .render_with_style(
                    &style,
                    cx.listener(move |this, _, window, cx| this.field_history(command, window, cx)),
                )
        });
        let field = self.object.read(cx).get(&self.last_field).unwrap();
        let code = self.code_model.read(cx);
        div()
            .flex()
            .flex_col()
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if this.complex.read(cx).focused_field(window, cx).is_none() {
                    return;
                }
                let key = &event.keystroke;
                if key.modifiers.control || key.modifiers.platform {
                    let command = match key.key.as_str() {
                        "z" if !key.modifiers.shift => HistoryCommand::Undo,
                        "y" | "z" => HistoryCommand::Redo,
                        _ => return,
                    };
                    this.field_history(command, window, cx);
                    cx.stop_propagation();
                }
            }))
            .child(gallery_section(
                "Shuffle",
                div().flex().flex_col().gap(px(9.)).children(shuffle_rows),
            ))
            .child(gallery_section(
                "Code",
                div()
                    .flex()
                    .flex_col()
                    .gap(px(9.))
                    .child(self.code.clone())
                    .child(div().text_color(style.colors.muted).child(format!(
                        "Enter: newline · Ctrl+Enter: commit · Esc: cancel · Undo {}",
                        code.undo.len()
                    )))
                    .child(div().flex().flex_wrap().gap(px(9.)).children(code_buttons)),
            ))
            .child(gallery_section(
                "Complex inspector",
                div()
                    .flex()
                    .flex_col()
                    .gap(px(9.))
                    .child(self.complex.clone())
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap(px(9.))
                            .children(field_buttons)
                            .child(
                                div()
                                    .text_color(style.colors.muted)
                                    .child(format!("Last field undo: {}", field.undo.len())),
                            ),
                    ),
            ))
    }
}

fn value_label(value: &ParamValue) -> String {
    match value {
        ParamValue::String(value) => value.clone(),
        ParamValue::Number(value) => value.to_string(),
        _ => unreachable!(),
    }
}

struct WorkspaceModel {
    palette: NumberPalette,
    ruler_value: f64,
    ruler_before: Option<f64>,
    playhead: f64,
    clip_clicks: usize,
    zoom_status: &'static str,
    timeline_info: String,
}

struct WorkspaceExamples {
    model: Entity<WorkspaceModel>,
    ruler: Entity<Ruler>,
    timeline: Entity<Timeline>,
    _subscriptions: [Subscription; 3],
}

impl WorkspaceExamples {
    fn new(window: &Window, cx: &mut Context<Self>) -> Self {
        let model = cx.new(|_| WorkspaceModel {
            palette: NumberPalette::default(),
            ruler_value: 20.,
            ruler_before: None,
            playhead: 5.,
            clip_clicks: 0,
            zoom_status: "Ready",
            timeline_info: String::new(),
        });
        let ruler = cx.new(|cx| {
            let model = model.clone();
            Ruler::new(10. ..=30., window, cx)
                .expect("demo ruler range")
                .with_ticks([
                    RulerTick::new(10.),
                    RulerTick {
                        value: 12.5,
                        label: Some("12½".into()),
                        opacity: 0.45,
                    },
                    RulerTick {
                        value: 20.,
                        label: Some("Middle".into()),
                        opacity: 1.,
                    },
                    RulerTick::new(30.),
                ])
                .with_content(move |layout, _, cx| {
                    let model = model.read(cx);
                    div().children(layout.position(model.ruler_value).map(|x| {
                        div()
                            .absolute()
                            .left(x - px(3.))
                            .bottom_0()
                            .size(px(6.))
                            .rounded_sm()
                            .bg(model.palette.focus)
                    }))
                })
        });
        let timeline = cx.new(|cx| {
            let model = model.clone();
            Timeline::new(0. ..120., window, cx)
                .expect("demo timeline range")
                .with_height(px(96.))
                .with_content(move |layout, window, cx| {
                    let state = model.read(cx);
                    let palette = state.palette;
                    let playhead = state.playhead;
                    let style = StyleProfile::active(window, cx)
                        .cloned()
                        .unwrap_or_else(|| StyleProfile::tweeq(palette));
                    let view = layout.view();
                    let visible = view.visible_frame_range();
                    let viewport = view.view_range();
                    let info = format!(
                        "Start {:.2} · visible [{}, {}) · {:.2} px/frame · frame 5 at {:.0}px",
                        viewport.start,
                        visible.start,
                        visible.end,
                        view.pixels_per_frame(),
                        view.frame_to_x(5.),
                    );
                    if info != state.timeline_info {
                        let model = model.clone();
                        window.defer(cx, move |_, cx| {
                            model.update(cx, |model, cx| {
                                if model.timeline_info != info {
                                    model.timeline_info = info;
                                    cx.notify();
                                }
                            });
                        });
                    }
                    let label_spacing =
                        f64::from((style.measure_text("120", window) + px(9.)).as_f32());
                    let label_step =
                        (label_spacing / view.pixels_per_frame()).ceil().max(1.) as i64;
                    let clip = Button::new("pick-clip", "Clip [4, 6)")
                        .render_with_style(&style, {
                            let model = model.clone();
                            move |_, _, cx| {
                                model.update(cx, |model, cx| {
                                    model.playhead = 4.;
                                    model.clip_clicks += 1;
                                    cx.notify();
                                })
                            }
                        })
                        .w_full();
                    let frame_ticks =
                        (visible.start as i64..visible.end as i64).filter_map(|frame| {
                            layout
                                .place_at(
                                    frame as f64,
                                    div()
                                        .h(px(43.))
                                        .border_l_1()
                                        .border_color(style.colors.border)
                                        .pl(px(3.))
                                        .children(
                                            (frame % label_step == 0).then(|| frame.to_string()),
                                        ),
                                )
                                .map(|tick| tick.top(px(8.)))
                        });
                    div()
                        .size_full()
                        .children(frame_ticks)
                        .children(
                            layout
                                .place_at(playhead, div().w(px(2.)).h(px(76.)).bg(palette.focus))
                                .map(|playhead| playhead.top(px(8.))),
                        )
                        .children(
                            layout
                                .place_interval(4. ..6., clip)
                                .map(|clip| clip.top(px(56.))),
                        )
                })
        });
        let drag = cx.subscribe(&ruler, |this, _, event, cx| {
            this.model.update(cx, |model, cx| {
                match *event {
                    RulerDrag::Begin(value) => {
                        model.ruler_before = Some(model.ruler_value);
                        model.ruler_value = value;
                    }
                    RulerDrag::Update(value) => model.ruler_value = value,
                    RulerDrag::End(value) => {
                        model.ruler_value = value;
                        model.ruler_before = None;
                    }
                    RulerDrag::Cancel => {
                        if let Some(before) = model.ruler_before.take() {
                            model.ruler_value = before;
                        }
                    }
                }
                cx.notify();
            });
        });
        let zoom = cx.subscribe(&timeline, |this, _, event, cx| {
            this.model.update(cx, |model, cx| {
                model.zoom_status = match event {
                    TimelineEvent::ZoomChanged { .. } => "Zooming",
                    TimelineEvent::ZoomFinished { .. } => "Zoom finished",
                    TimelineEvent::ZoomCancelled => "Zoom cancelled",
                };
                cx.notify();
            });
        });
        let repaint = cx.observe(&model, |this, _, cx| {
            this.ruler.update(cx, |_, cx| cx.notify());
            this.timeline.update(cx, |_, cx| cx.notify());
            cx.notify();
        });
        Self {
            model,
            ruler,
            timeline,
            _subscriptions: [drag, zoom, repaint],
        }
    }

    fn set_palette(&mut self, palette: NumberPalette, cx: &mut Context<Self>) {
        self.ruler
            .update(cx, |ruler, cx| ruler.set_palette(palette, cx));
        self.timeline
            .update(cx, |timeline, cx| timeline.set_palette(palette, cx));
        self.model.update(cx, |model, cx| {
            model.palette = palette;
            cx.notify();
        });
    }
}

impl Render for WorkspaceExamples {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let model = self.model.read(cx);
        let palette = model.palette;
        let style = StyleProfile::active(window, cx)
            .cloned()
            .unwrap_or_else(|| StyleProfile::tweeq(palette));
        type Command = fn(&mut Timeline, &mut Context<Timeline>);
        let commands: [(&str, Command); 5] = [
            ("Home", |timeline, cx| {
                timeline.zoom_at(px(0.), 60., cx);
                timeline.pan(px(timeline.view().frame_to_x(0.) as f32), cx);
            }),
            ("Pan +120", |timeline, cx| timeline.pan(px(120.), cx)),
            ("Zoom 90 @180", |timeline, cx| {
                timeline.zoom_at(px(180.), 90., cx)
            }),
            ("Center 20", |timeline, cx| timeline.center_frame(20., cx)),
            ("Show [10, 24)", |timeline, cx| {
                timeline.show_range(10. ..24., cx)
            }),
        ];
        div()
            .w_full()
            .flex()
            .flex_col()
            .child(gallery_section(
                "Ruler",
                gallery_columns(
                    "Ruler",
                    self.ruler.clone(),
                    div()
                        .text_color(style.colors.muted)
                        .child(format!("Host value {:.2}", model.ruler_value)),
                    gallery_width(window),
                    &style,
                ),
            ))
            .child(gallery_section(
                "Timeline",
                div()
                    .flex()
                    .flex_col()
                    .gap(px(9.))
                    .child(
                        div()
                            .debug_selector(|| "timeline-track".into())
                            .child(self.timeline.clone()),
                    )
                    .child(
                        div()
                            .debug_selector(|| "timeline-summary".into())
                            .text_color(style.colors.muted)
                            .child(model.timeline_info.clone()),
                    )
                    .child(div().text_color(style.colors.muted).child(format!(
                        "Horizontal wheel: pan · Alt+wheel: zoom · {} · Clip clicks: {}",
                        model.zoom_status, model.clip_clicks,
                    )))
                    .child(div().flex().flex_wrap().gap(px(9.)).children(commands.map(
                        |(label, command)| {
                            Button::new(label, label)
                                .with_subtle(true)
                                .render_with_style(
                                    &style,
                                    cx.listener(move |this, _, _, cx| {
                                        this.timeline.update(cx, command)
                                    }),
                                )
                        },
                    ))),
            ))
    }
}

struct PaneDemoModel {
    size: SplitSize,
    palette: NumberPalette,
    actions: usize,
}

struct PaneExamples {
    model: Entity<PaneDemoModel>,
    split: Entity<PaneSplit>,
    tabs: Entity<Tabs>,
    notes: Entity<InputString>,
    expandable: [Entity<PaneExpandable>; 2],
    width: Pixels,
    resize_status: &'static str,
    _subscriptions: Vec<Subscription>,
}

impl PaneExamples {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let model = cx.new(|_| PaneDemoModel {
            size: SplitSize::Percent(50.),
            palette: NumberPalette::default(),
            actions: 0,
        });
        let split = cx.new(|cx| {
            let source = model.clone();
            let left = model.clone();
            let right = model.clone();
            let split = PaneSplit::new(
                GroupAxis::Horizontal,
                move |cx| source.read(cx).size,
                window,
                cx,
            );
            #[cfg(feature = "kit")]
            let split = split.with_scrollbar(|pane, handle, window, cx| {
                StyleProfile::active(window, cx)?;
                Some(
                    gpui_kit::base::Scrollbar::vertical(handle)
                        .id((
                            "kit-split-scrollbar",
                            usize::from(pane == SplitPane::Second),
                        ))
                        .mode(cx.theme().scrollbar_mode),
                )
            });
            split.with_panes(
                move |window, cx| pane_demo_list("Left", left.read(cx).palette, window, cx),
                move |window, cx| pane_demo_list("Right", right.read(cx).palette, window, cx),
            )
        });
        let mut subscriptions = vec![cx.subscribe(&split, |this, _, event, cx| {
            let (value, status) = match *event {
                SplitEvent::Begin(value) => (value, "Begin"),
                SplitEvent::Preview(value) => (value, "Preview"),
                SplitEvent::Commit(value) => (value, "Commit"),
                SplitEvent::Cancel(value) => (value, "Cancel"),
            };
            this.resize_status = status;
            this.model.update(cx, |model, cx| {
                model.size = value;
                cx.notify();
            });
        })];
        let text = cx.new(|_| {
            Model::new(
                ParamValue::String("Host-owned note".into()),
                ParamValue::String("Replacement".into()),
            )
        });
        let notes = cx.new(|cx| {
            let text = text.clone();
            InputString::new(
                ParamId::from_static("pane-notes"),
                "Note",
                move |cx| text.read(cx).string(),
                window,
                cx,
            )
        });
        subscriptions.push(cx.subscribe(&notes, move |_, _, event, cx| {
            text.update(cx, |text, _| text.edit(event))
        }));
        let tabs = cx.new(|cx| {
            let notes = notes.clone();
            let model = model.clone();
            Tabs::new(
                GroupAxis::Vertical,
                [
                    TabItem::new("Overview"),
                    TabItem::new("Edit Note").with_icon("✎"),
                    TabItem::new("Disabled").with_disabled(true),
                ],
                Some("overview"),
                cx,
            )
            .with_content(move |id, window, cx| {
                let panel = div().pt(px(5.)).max_w(px(225.));
                if id == "edit-note" {
                    panel.child(notes.clone())
                } else {
                    panel.child(pane_demo_action(
                        "overview-action",
                        model.clone(),
                        window,
                        cx,
                    ))
                }
            })
        });
        let expandable = [(false, "Hover to open", "◇"), (true, "Click to pin", "◆")].map(
            |(persistent, label, icon)| {
                cx.new(|cx| {
                    let model = model.clone();
                    PaneExpandable::new(label, icon, window, cx)
                        .with_persistent(persistent)
                        .with_placement(PopoverPlacement::Top)
                        .with_content(move |window, cx| {
                            pane_demo_action(label, model.clone(), window, cx)
                        })
                })
            },
        );
        subscriptions.push(cx.observe(&model, |this, _, cx| {
            this.split.update(cx, |_, cx| cx.notify());
            cx.notify();
        }));
        Self {
            model,
            split,
            tabs,
            notes,
            expandable,
            width: px(400.),
            resize_status: "Ready",
            _subscriptions: subscriptions,
        }
    }

    fn set_palette(&mut self, palette: NumberPalette, cx: &mut Context<Self>) {
        self.model.update(cx, |model, cx| {
            model.palette = palette;
            cx.notify();
        });
        self.split
            .update(cx, |split, cx| split.set_palette(palette, cx));
        self.tabs
            .update(cx, |tabs, cx| tabs.set_palette(palette, cx));
        self.notes
            .update(cx, |notes, cx| notes.set_palette(palette, cx));
        for pane in &self.expandable {
            pane.update(cx, |pane, cx| pane.set_palette(palette, cx));
        }
    }
}

fn pane_demo_action(
    id: &'static str,
    model: Entity<PaneDemoModel>,
    window: &Window,
    cx: &App,
) -> gpui::Stateful<gpui::Div> {
    let style = StyleProfile::active(window, cx)
        .cloned()
        .unwrap_or_else(|| StyleProfile::tweeq(model.read(cx).palette));
    Button::new(id, "Host action")
        .with_subtle(true)
        .render_with_style(&style, move |_, _, cx| {
            model.update(cx, |model, cx| {
                model.actions += 1;
                cx.notify();
            });
        })
}

fn pane_demo_list(
    name: &'static str,
    palette: NumberPalette,
    window: &Window,
    cx: &App,
) -> gpui::Div {
    let style = StyleProfile::active(window, cx);
    let height = style.map_or(px(22.), |s| s.metrics.list_row);
    let padding = style.map_or(px(6.), |s| s.metrics.input_padding);
    div()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(style.map_or(px(2.), |s| s.metrics.grouped_gap))
        .bg(style.map_or(palette.background.into(), |s| s.colors.input))
        .children((1..=14).map(|row| {
            div()
                .h(height)
                .flex_none()
                .px(padding)
                .truncate()
                .child(format!("{name} · row {row}"))
        }))
}

impl Render for PaneExamples {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let model = self.model.read(cx);
        let palette = model.palette;
        let style = StyleProfile::active(window, cx)
            .cloned()
            .unwrap_or_else(|| StyleProfile::tweeq(palette));
        let mode = match model.size {
            SplitSize::Percent(value) => format!("Stored {value:.1}%"),
            SplitSize::Fixed { pane, px } => format!("Stored {pane:?} {:.0}px", f32::from(px)),
        };
        let modes = [
            ("50%", SplitSize::Percent(50.)),
            (
                "Fixed right 220",
                SplitSize::Fixed {
                    pane: SplitPane::Second,
                    px: px(220.),
                },
            ),
        ];
        let split = div()
            .flex()
            .flex_col()
            .gap(px(9.))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(9.))
                    .children(modes.map(|(label, value)| {
                        Button::new(label, label)
                            .with_subtle(true)
                            .render_with_style(
                                &style,
                                cx.listener(move |this, _, window, cx| {
                                    this.split.update(cx, |split, cx| split.cancel(window, cx));
                                    let model = this.model.clone();
                                    window.defer(cx, move |_, cx| {
                                        model.update(cx, |model, cx| {
                                            model.size = value;
                                            cx.notify();
                                        })
                                    });
                                }),
                            )
                    }))
                    .children([400, 300, 62].map(|width| {
                        let label = format!("{width}px");
                        Button::new(gpui::SharedString::from(label.clone()), label)
                            .with_subtle(true)
                            .render_with_style(
                                &style,
                                cx.listener(move |this, _, _, cx| {
                                    this.width = px(width as f32);
                                    cx.notify();
                                }),
                            )
                    })),
            )
            .child(
                div()
                    .text_color(style.colors.muted)
                    .child(format!("{mode} · {}", self.resize_status)),
            )
            .child(
                div()
                    .w(self.width)
                    .max_w_full()
                    .h(px(112.))
                    .child(self.split.clone()),
            );
        let expandable = div()
            .flex()
            .flex_col()
            .gap(px(9.))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(18.))
                    .children(self.expandable.iter().zip(["Hover", "Persistent"]).map(
                        |(pane, label)| {
                            div()
                                .flex()
                                .items_center()
                                .gap(px(9.))
                                .child(pane.clone())
                                .child(label)
                        },
                    ))
                    .child(pane_demo_action(
                        "behind-panes",
                        self.model.clone(),
                        window,
                        cx,
                    )),
            )
            .child(
                div()
                    .text_color(style.colors.muted)
                    .child(format!("Host actions: {}", model.actions)),
            );
        div()
            .flex()
            .flex_col()
            .child(gallery_section("PaneSplit", split))
            .child(gallery_section(
                "Tabs",
                div().h(px(120.)).child(self.tabs.clone()),
            ))
            .child(gallery_section("PaneExpandable", expandable))
    }
}

#[cfg(test)]
mod gallery_actions {
    use gpui::{Hsla, Modifiers, Point, TestAppContext, VisualTestContext, point};

    use super::*;

    #[cfg(feature = "kit")]
    #[test]
    fn kit_profile_follows_same_mode_host_updates_without_rebuilding_or_writing_theme() {
        use gpui::{linear_color_stop, linear_gradient};
        use gpui_kit::component::ThemeToken;

        let cx = &mut TestAppContext::single();
        let (handle, panel) = cx.update(|cx| {
            gpui_kit::init(cx);
            gpui_kit::open_window(WindowOptions::default(), cx, |window, cx| {
                cx.new(|cx| Panel::new(window, false, cx))
            })
            .unwrap()
        });
        let mut visual = VisualTestContext::from_window(handle, cx);
        let gradient = linear_gradient(
            90.,
            linear_color_stop(rgb(0xa34625), 0.),
            linear_color_stop(rgb(0x3e215e), 1.),
        );
        let initial = visual.update(|window, cx| {
            assert!(StyleProfile::active(window, cx).is_none());
            let panel = panel.read(cx);
            let Control::Number(view) = &panel.examples[0].view else {
                panic!("number entry")
            };
            (
                view.entity_id(),
                panel.examples[0].model.read(cx).value.clone(),
            )
        });
        visual.update(|window, cx| {
            panel.update(cx, |panel, cx| {
                panel.use_kit_style = true;
                panel.apply_style(window, cx);
            })
        });
        visual.update(|_, cx| {
            Theme::update(cx, |theme| {
                theme.tokens.background = ThemeToken::new(theme.background, gradient);
                theme.tokens.tab_bar_segmented = ThemeToken::new(theme.tab_bar_segmented, gradient);
                theme.scrollbar_mode = gpui_kit::base::ScrollbarMode::Hover;
                theme.ring = rgb(0x179379).into();
                theme.radius = px(7.);
            })
        });
        visual.run_until_parked();
        visual.update(|window, cx| {
            window.draw(cx).clear(cx);
            let style = StyleProfile::active(window, cx).unwrap();
            assert_eq!(style.colors.window, gradient);
            assert_eq!(style.colors.segmented, gradient);
            assert_eq!(style.scrollbar, tweeq_gpui::ScrollbarVisibility::Hover);
            assert_eq!(style.colors.ring, rgb(0x179379).into());
            assert_eq!(style.metrics.input_height, px(32.));
            assert_eq!(style.metrics.checkbox, px(16.));
            assert_eq!(style.metrics.radius, px(7.));
            let scale = window.scale_factor();
            assert!(window.painted_quads().iter().any(|quad| {
                quad.background == gradient
                    && (quad.bounds.size.height.as_f32() / scale - 32.).abs() < 0.5
            }));
            assert!(!cx.theme().is_dark());
            panel.update(cx, |panel, cx| {
                panel.use_kit_style = false;
                panel.apply_style(window, cx);
                let Control::Number(view) = &panel.examples[0].view else {
                    panic!("number entry")
                };
                assert_eq!(
                    (
                        view.entity_id(),
                        panel.examples[0].model.read(cx).value.clone()
                    ),
                    initial
                );
                assert!(panel.examples[0].model.read(cx).undo.is_empty());
            });
            assert!(StyleProfile::active(window, cx).is_none());
            assert_eq!(cx.theme().tokens.background.background, gradient);
            assert_eq!(cx.theme().radius, px(7.));
            assert_eq!(
                cx.theme().scrollbar_mode,
                gpui_kit::base::ScrollbarMode::Hover
            );
        });
        visual.update(|window, cx| {
            panel.update(cx, |panel, cx| {
                panel.use_kit_style = true;
                panel.apply_style(window, cx);
                panel.toggle_theme(cx);
            });
        });
        visual.run_until_parked();
        visual.update(|window, cx| {
            assert!(cx.theme().is_dark());
            assert_eq!(
                StyleProfile::active(window, cx).unwrap().colors.input,
                cx.theme().input_background().into()
            );
        });
    }

    #[test]
    fn shuffle_rows_click_and_replay_their_own_history() {
        let cx = &mut TestAppContext::single();
        let (handle, gallery) = cx.update(|cx| {
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    point(px(0.), px(0.)),
                    size(px(480.), px(600.)),
                ))),
                ..Default::default()
            };
            let build = |window: &mut Window, cx: &mut App| cx.new(|cx| Advanced::new(window, cx));
            #[cfg(feature = "kit")]
            {
                gpui_kit::init(cx);
                gpui_kit::open_window(options, cx, build).unwrap()
            }
            #[cfg(not(feature = "kit"))]
            {
                let handle = cx.open_window(options, build).unwrap();
                (handle.into(), handle.entity(cx).unwrap())
            }
        });
        let mut window = VisualTestContext::from_window(handle, cx);
        let (dice, history) = window.update(|window, cx| {
            window.draw(cx).clear(cx);
            let find = |color: Hsla, count: usize| {
                let scale = window.scale_factor();
                let quads = window.painted_quads();
                let mut points = quads
                    .iter()
                    .filter(|quad| quad.background == color.into())
                    .map(|quad| {
                        let center = quad.bounds.center();
                        point(px(center.x.as_f32() / scale), px(center.y.as_f32() / scale))
                    })
                    .collect::<Vec<_>>();
                points.sort_by(|a, b| {
                    f32::from(a.y)
                        .total_cmp(&f32::from(b.y))
                        .then(f32::from(a.x).total_cmp(&f32::from(b.x)))
                });
                points.dedup_by(|a, b| (a.x - b.x).abs() < px(0.5) && (a.y - b.y).abs() < px(0.5));
                assert!(points.len() >= count);
                points.truncate(count);
                points
            };
            (
                find(NumberPalette::default().focus, 2),
                find(rgb(0xe8e8ec).into(), 4),
            )
        });
        let read = |number: f64, number_undo: usize, color: &str, color_undo: usize| {
            cx.read(|cx| {
                let gallery = gallery.read(cx);
                let num = &gallery.shuffle[1].1;
                let name = &gallery.shuffle[0].1;
                assert_eq!(
                    (num.number(), num.undo.len(), name.string(), name.undo.len()),
                    (number, number_undo, color.to_owned(), color_undo)
                );
            });
        };
        let click = |window: &mut VisualTestContext, at: Point<Pixels>| {
            window.simulate_mouse_move(at, None, Modifiers::none());
            window.simulate_click(at, Modifiers::none());
            window.run_until_parked();
        };
        click(&mut window, dice[1]);
        read(17., 1, "red", 0);
        click(&mut window, history[2]);
        read(10., 0, "red", 0);
        click(&mut window, history[3]);
        read(17., 1, "red", 0);
        click(&mut window, dice[0]);
        read(17., 1, "blue", 1);
        click(&mut window, history[0]);
        read(17., 1, "red", 0);
        click(&mut window, history[1]);
        read(17., 1, "blue", 1);
        let themed_undo = window.update(|window, cx| {
            #[cfg(feature = "kit")]
            let mut profile = kit_style::kit_profile(cx.theme(), window.rem_size());
            #[cfg(not(feature = "kit"))]
            let mut profile = {
                let mut style = StyleProfile::tweeq(NumberPalette::default());
                style.font = Some("Segoe UI".into());
                style.text_size = px(14.);
                style.metrics.button_height = px(32.);
                style.metrics.button_padding = px(10.);
                style
            };
            let face: Hsla = rgb(0x265d76).into();
            profile.colors.button = face.into();
            profile.colors.button_hover = face.into();
            let mut required = ["Undo", "Redo"]
                .map(|text| {
                    profile.measure_text(text, window)
                        + profile.metrics.button_padding * 2.
                        + px(2.)
                })
                .into_iter()
                .cycle();
            let height = profile.metrics.button_height;
            StyleProfile::apply(window, cx, Some(profile));
            window.draw(cx).clear(cx);
            let scale = window.scale_factor();
            let mut buttons: Vec<_> = window
                .painted_quads()
                .into_iter()
                .filter(|quad| quad.background == face.into())
                .map(|quad| quad.bounds)
                .collect();
            buttons.sort_by(|a, b| {
                a.top()
                    .as_f32()
                    .total_cmp(&b.top().as_f32())
                    .then_with(|| a.left().as_f32().total_cmp(&b.left().as_f32()))
            });
            buttons.dedup();
            assert!(buttons.len() >= 4);
            for face in &buttons[..4] {
                assert_eq!(face.size.height, height.scale(scale));
                assert!(
                    face.size.width.as_f32() / scale >= required.next().unwrap().as_f32() - 0.5
                );
            }
            let undo = buttons[2];
            point(
                px(undo.right().as_f32() / scale - 2.),
                px(undo.center().y.as_f32() / scale),
            )
        });
        click(&mut window, themed_undo);
        read(10., 0, "blue", 1);
    }
}
