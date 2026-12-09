#![allow(clippy::cast_possible_truncation)] // Only local pixel coordinates reach Slint.

use std::{
    cell::{Cell, RefCell},
    ops::Range,
    rc::Rc,
};

use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use tweeq_slint_editor::{RulerLayout, RulerMark, RulerTick, TimelineViewport, tab_neighbor};

use crate::{Gallery, GalleryTimelineDisplay, GalleryWorkspace, TweeqRulerMark};

const RULER_RANGE: Range<f64> = 10.0..30.0;
const TIMELINE_RANGE: Range<f64> = 0.0..120.0;

fn set_ruler_value(ui: &GalleryWorkspace, layout: Option<&RulerLayout>, value: f64) {
    ui.set_ruler_value(value.to_string().into());
    ui.set_ruler_x(
        layout
            .and_then(|layout| layout.position(value))
            .unwrap_or_default() as f32,
    );
}

fn mark_model(marks: Vec<RulerMark>) -> ModelRc<TweeqRulerMark> {
    let marks = marks
        .into_iter()
        .map(|mark| TweeqRulerMark {
            x: mark.x as f32,
            label: mark.label.into(),
            opacity: mark.opacity,
        })
        .collect::<Vec<_>>();
    ModelRc::new(VecModel::from(marks))
}

fn resize_ruler(ui: &GalleryWorkspace, layout: Option<&RulerLayout>, value: f64) {
    ui.set_ruler_valid(layout.is_some());
    let marks = layout.map_or_else(Vec::new, |layout| layout.marks(None));
    let grid = marks.iter().map(|mark| mark.x as f32).collect::<Vec<_>>();
    ui.set_ruler_grid(ModelRc::new(VecModel::from(grid)));
    ui.set_ruler_marks(mark_model(marks));
    let custom = [
        RulerTick {
            value: 12.5,
            label: Some("12½".into()),
            opacity: 0.45,
        },
        RulerTick {
            value: 20.0,
            label: None,
            opacity: 1.0,
        },
    ];
    ui.set_custom_marks(mark_model(
        layout.map_or_else(Vec::new, |layout| layout.marks(Some(&custom))),
    ));
    set_ruler_value(ui, layout, value);
}

fn connect_ruler(window: &Gallery) {
    let ui = window.global::<GalleryWorkspace>();
    let layout = Rc::new(RefCell::new(
        RulerLayout::new(RULER_RANGE, f64::from(window.get_measured_ruler_width())).ok(),
    ));
    let value = Rc::new(Cell::new(20.0));
    let before = Rc::new(Cell::new(value.get()));
    resize_ruler(&ui, layout.borrow().as_ref(), value.get());

    let (weak, ruler, current) = (window.as_weak(), layout.clone(), value.clone());
    ui.on_ruler_resized(move |width| {
        *ruler.borrow_mut() = RulerLayout::new(RULER_RANGE, f64::from(width)).ok();
        if let Some(window) = weak.upgrade() {
            let ui = window.global::<GalleryWorkspace>();
            resize_ruler(&ui, ruler.borrow().as_ref(), current.get());
        }
    });
    let ruler = layout.clone();
    ui.on_ruler_value_at(move |x| {
        ruler
            .borrow()
            .as_ref()
            .and_then(|layout| layout.value_at(f64::from(x)))
            .map_or_else(SharedString::default, |value| value.to_string().into())
    });
    let (current, initial) = (value.clone(), before.clone());
    ui.on_ruler_begin(move || initial.set(current.get()));

    let (weak, ruler, current) = (window.as_weak(), layout.clone(), value.clone());
    ui.on_ruler_drag(move |text| {
        let Ok(raw) = text.parse::<f64>() else { return };
        let rounded = (raw * 10.0).round() / 10.0;
        current.set(rounded);
        if let Some(window) = weak.upgrade() {
            set_ruler_value(
                &window.global::<GalleryWorkspace>(),
                ruler.borrow().as_ref(),
                rounded,
            );
        }
    });
    let weak = window.as_weak();
    ui.on_ruler_end(move |cancelled| {
        if cancelled && let Some(window) = weak.upgrade() {
            value.set(before.get());
            set_ruler_value(
                &window.global::<GalleryWorkspace>(),
                layout.borrow().as_ref(),
                value.get(),
            );
        }
    });
}

fn refresh_timeline(window: &Gallery, timeline: &TimelineViewport) {
    let view = timeline.view();
    let actual = view.view_range();
    let visible = view.visible_frame_range();
    let scale = view.pixels_per_frame();
    let [left, width] = timeline.scrollbar();
    let display = GalleryTimelineDisplay {
        left_x: view.frame_to_x(-0.5) as f32,
        clip_x: view.frame_to_x(4.0) as f32,
        clip_width: view.interval_width(4.0..6.0).unwrap_or_default() as f32,
        frame_five_x: view.frame_to_x(5.0) as f32,
        right_x: view.frame_to_x(7.7) as f32,
        frame_width: view.interval_width(5.0..6.0).unwrap_or_default() as f32,
        scroll_left: left as f32,
        scroll_width: width as f32,
        status: format!(
            "[{:.2}, {:.2}) · visible [{}, {}) · {:.2} px/f",
            actual.start, actual.end, visible.start, visible.end, scale
        )
        .into(),
    };
    window.global::<GalleryWorkspace>().set_timeline(display);
}

pub(super) fn connect(window: &Gallery) {
    connect_ruler(window);
    let ui = window.global::<GalleryWorkspace>();
    ui.on_tab_neighbor(|items, id, forward| {
        let selectable = items
            .iter()
            .filter_map(|item| (!item.disabled && !item.hidden).then_some(item.id));
        tab_neighbor(selectable, id.as_str(), forward).unwrap_or_default()
    });
    let width = f64::from(window.get_measured_timeline_width());
    let timeline = Rc::new(RefCell::new(
        TimelineViewport::new(TIMELINE_RANGE, width).expect("gallery dimensions"),
    ));
    refresh_timeline(window, &timeline.borrow());

    let (weak, state) = (window.as_weak(), timeline.clone());
    ui.on_timeline_resized(move |width| {
        if let Some(window) = weak.upgrade() {
            state.borrow_mut().resize(f64::from(width));
            refresh_timeline(&window, &state.borrow());
        }
    });
    let (weak, state) = (window.as_weak(), timeline.clone());
    ui.on_timeline_pan(move |delta| {
        if let Some(window) = weak.upgrade() {
            state.borrow_mut().pan(f64::from(delta));
            refresh_timeline(&window, &state.borrow());
        }
    });
    let (weak, state) = (window.as_weak(), timeline.clone());
    ui.on_timeline_zoom(move |x, delta| {
        let Some(window) = weak.upgrade() else {
            return false;
        };
        let changed = state
            .borrow_mut()
            .zoom_wheel(f64::from(x), f64::from(delta));
        if changed {
            refresh_timeline(&window, &state.borrow());
        }
        changed
    });
    let (weak, state) = (window.as_weak(), timeline.clone());
    ui.on_timeline_center(move || {
        if let Some(window) = weak.upgrade() {
            state.borrow_mut().center_frame(5.0);
            refresh_timeline(&window, &state.borrow());
        }
    });
    let (weak, state) = (window.as_weak(), timeline.clone());
    ui.on_timeline_show_range(move || {
        if let Some(window) = weak.upgrade() {
            state.borrow_mut().show_range(2.0..14.0);
            refresh_timeline(&window, &state.borrow());
        }
    });
    let weak = window.as_weak();
    ui.on_timeline_reset(move || {
        if let Some(window) = weak.upgrade() {
            let width = f64::from(window.get_measured_timeline_width());
            *timeline.borrow_mut() =
                TimelineViewport::new(TIMELINE_RANGE, width).expect("gallery dimensions");
            refresh_timeline(&window, &timeline.borrow());
        }
    });
}
