use gpui::{Context, Div, FontWeight, Window, div, prelude::*, px};
use tweeq_gpui::{
    Boolean, BooleanKind, Button, Color, InputString, Number, NumberConstraints, ParamId,
    ParamValue, StyleProfile, parameter_row_with_style,
};

use super::{Control, Example, Model, Panel};

const TITLES: [&str; 5] = [
    "Many Sliders",
    "Color Palettes",
    "Three Angle Inputs",
    "Bunch of Switches",
    "List of File Names",
];
const COUNTS: [usize; 5] = [5, 5, 3, 10, 10];
const LABEL_WIDTHS: [f32; 5] = [60., 68., 60., 76., 60.];
pub(super) const SECTION_COUNT: usize = TITLES.len();

pub(super) fn add(rows: &mut Vec<Example>, window: &mut Window, cx: &mut Context<Panel>) {
    let sliders = [
        ("Number 1", 10.),
        ("Number 2", 20.),
        ("Number 3", 30.),
        ("Number 4", 40.),
        ("Number 5", 50.),
    ];
    let colors = [
        ("Color 1", 0x000000),
        ("Color 2", 0xFBF4EF),
        ("Color 3", 0xE8EAEB),
        ("Color 4", 0xAAABAE),
        ("Color 5", 0x975E64),
    ];
    let switches = [
        "Switch 1",
        "Switch 2",
        "Switch 3",
        "Switch 4",
        "Switch 5",
        "Switch 6",
        "Switch 7",
        "Switch 8",
        "Switch 9",
        "Switch 10",
    ];
    let files = [
        ("File 1", "icon42.svg"),
        ("File 2", "logo17.svg"),
        ("File 3", "graphic3.svg"),
        ("File 4", "illustration89.svg"),
        ("File 5", "diagram25.svg"),
        ("File 6", "chart64.svg"),
        ("File 7", "banner31.svg"),
        ("File 8", "avatar12.svg"),
        ("File 9", "background76.svg"),
        ("File 10", "pattern58.svg"),
    ];
    let fields = sliders
        .map(|(label, value)| (label, ParamValue::Number(value)))
        .into_iter()
        .chain(colors.map(|(label, color)| {
            let color = gpui::rgb(color);
            (label, ParamValue::Color([color.r, color.g, color.b, 1.]))
        }))
        .chain(["Low", "Mid", "High"].map(|label| (label, ParamValue::Number(0.))))
        .chain(
            switches
                .into_iter()
                .enumerate()
                .map(|(i, label)| (label, ParamValue::Boolean(i % 2 == 0))),
        )
        .chain(files.map(|(label, value)| (label, ParamValue::String(value.into()))));
    for (index, (label, value)) in fields.enumerate() {
        let id = ParamId::from_static(label);
        let alternate = match &value {
            ParamValue::Number(_) => ParamValue::Number(42.),
            ParamValue::Color(_) => ParamValue::Color([1., 0.75, 0., 1.]),
            ParamValue::Boolean(value) => ParamValue::Boolean(!value),
            ParamValue::String(_) => ParamValue::String("example.svg".into()),
            _ => unreachable!(),
        };
        let model = cx.new(|_| Model::new(value.clone(), alternate));
        let read = model.clone();
        let view = match value {
            ParamValue::Number(_) => Control::Number(cx.new(|cx| {
                let angle = index >= sliders.len();
                let constraints = NumberConstraints {
                    min: Some(if angle { -100. } else { 0. }),
                    max: Some(100.),
                    ..Default::default()
                };
                let number = Number::new(
                    id,
                    label,
                    constraints,
                    move |cx| read.read(cx).number(),
                    window,
                    cx,
                );
                if angle {
                    number.with_angle_dial(45.)
                } else {
                    number
                }
            })),
            ParamValue::Color(_) => Control::Color(cx.new(|cx| {
                Color::new(id, move |cx| read.read(cx).color(), window, cx).with_alpha(false)
            })),
            ParamValue::Boolean(_) => Control::Boolean(cx.new(|cx| {
                Boolean::new(
                    id,
                    label,
                    BooleanKind::Switch,
                    move |cx| read.read(cx).boolean(),
                    window,
                    cx,
                )
                .with_hidden_label()
            })),
            ParamValue::String(_) => Control::String(cx.new(|cx| {
                InputString::new(id, label, move |cx| read.read(cx).string(), window, cx)
            })),
            _ => unreachable!(),
        };
        rows.push(Example {
            label,
            width: px(224.),
            model,
            view,
            release_pending: false,
        });
    }
}

pub(super) fn render(
    panel: &Panel,
    window: &Window,
    style: &StyleProfile,
    cx: &Context<Panel>,
) -> Div {
    let width = window.viewport_size().width;
    let side = px(if width > px(959.) {
        40.
    } else if width > px(719.) {
        32.
    } else {
        24.
    });
    let expanded = panel.expanded_example;
    let mut rows = &panel.examples[panel.selection_examples.end..];
    let headings = [(px(32.), px(40.)), (px(26.4), px(33.))];
    #[cfg(feature = "kit")]
    let headings = if StyleProfile::active(window, cx).is_some() {
        use gpui_kit::component::ActiveTheme as _;
        let typography = cx.theme().semantic_tokens().typography;
        [
            (typography.xl.size, typography.xl.line_height),
            (typography.lg.size, typography.lg.line_height),
        ]
    } else {
        headings
    };
    let sections =
        TITLES
            .into_iter()
            .zip(COUNTS)
            .enumerate()
            .filter_map(|(index, (title, count))| {
                let (section, rest) = rows.split_at(count);
                rows = rest;
                if expanded.is_some_and(|active| active != index) {
                    return None;
                }
                let label_width = section
                    .iter()
                    .map(|row| style.measure_text(row.label, window))
                    .fold(px(LABEL_WIDTHS[index]), gpui::Pixels::max)
                    .ceil();
                let grid_width = px(3.) + section[0].width + label_width + style.metrics.gap;
                let fullscreen = Button::new(
                    ("example-fullscreen", index),
                    if expanded.is_some() {
                        "Exit Full Screen"
                    } else {
                        "Full Screen"
                    },
                )
                .with_subtle(true)
                .render_with_style(
                    style,
                    cx.listener(move |panel, _, window, cx| {
                        panel.toggle_example(index, window, cx)
                    }),
                )
                .track_focus(&panel.fullscreen_actions[index])
                .debug_selector(move || format!("{title} Full Screen"));
                Some(
                    div()
                        .id(("public-example-section", index))
                        .debug_selector(move || title.into())
                        .w_full()
                        .flex()
                        .flex_col()
                        .children(expanded.is_none().then(|| {
                            div()
                                .min_h(px(39.))
                                .flex()
                                .items_center()
                                .text_size(headings[1].0)
                                .line_height(headings[1].1)
                                .font_weight(FontWeight::SEMIBOLD)
                                .border_b_1()
                                .border_color(style.colors.border)
                                .pb(px(5.))
                                .child(title)
                        }))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .pt(px(16.))
                                .pb(px(32.))
                                .child(
                                    div()
                                        .flex()
                                        .justify_end()
                                        .when(expanded.is_some(), |button| {
                                            button.absolute().top(px(32.)).right(px(32.))
                                        })
                                        .child(fullscreen),
                                )
                                .child(
                                    div()
                                        .mx_auto()
                                        .mt(px(16.))
                                        .w_full()
                                        .max_w(grid_width)
                                        .pl(px(3.))
                                        .flex()
                                        .flex_col()
                                        .gap(px(9.))
                                        .children(section.iter().map(|row| {
                                            parameter_row_with_style(
                                                row.label,
                                                label_width,
                                                row.width,
                                                row.view.element(),
                                                style,
                                            )
                                            .debug_selector(move || row.label.into())
                                        })),
                                ),
                        ),
                )
            });
    div()
        .w_full()
        .px(side)
        .pt(px(32.))
        .pb(px(32.))
        .when(expanded.is_some(), |surface| {
            surface
                .relative()
                .min_h_full()
                .flex()
                .flex_col()
                .justify_center()
        })
        .child(
            div()
                .mx_auto()
                .w_full()
                .max_w(px(740.))
                .flex()
                .flex_col()
                .gap(px(16.))
                .when(expanded.is_none(), |page| {
                    page.child(
                        div()
                            .min_h(px(40.))
                            .flex()
                            .items_center()
                            .text_size(headings[0].0)
                            .line_height(headings[0].1)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Examples"),
                    )
                })
                .children(sections),
        )
}
