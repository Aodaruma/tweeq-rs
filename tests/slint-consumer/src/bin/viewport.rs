use std::{cell::RefCell, rc::Rc};

use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use tweeq_slint_editor::{RulerLayout, RulerTick, TimelineViewport, tab_neighbor};

include!(concat!(env!("OUT_DIR"), "/viewport.rs"));

const ORIGIN: f64 = 16_777_217.0;

fn ruler(window: &ViewportHost, width: f32) -> Option<RulerLayout> {
    let layout = RulerLayout::new(10.0..30.0, f64::from(width)).ok();
    let grid = layout.as_ref().map_or_else(Vec::new, |layout| {
        layout
            .marks(None)
            .into_iter()
            .map(|mark| mark.x as f32)
            .collect()
    });
    window.set_ruler_grid(ModelRc::new(VecModel::from(grid)));
    let marks = layout.as_ref().map_or_else(Vec::new, |layout| {
        layout.marks(Some(&[
            RulerTick {
                value: 10.0,
                label: None,
                opacity: 0.5,
            },
            RulerTick {
                value: 20.0,
                label: Some("Middle".into()),
                opacity: 1.0,
            },
            RulerTick {
                value: 30.0,
                label: Some(String::new()),
                opacity: 0.5,
            },
        ]))
    });
    window.set_ruler_valid(layout.is_some());
    window.set_ticks(ModelRc::new(VecModel::from(
        marks
            .into_iter()
            .map(|mark| TweeqRulerMark {
                x: mark.x as f32,
                label: mark.label.into(),
                opacity: mark.opacity,
            })
            .collect::<Vec<_>>(),
    )));
    layout
}

fn draw(window: &ViewportHost, timeline: &TimelineViewport) {
    let view = timeline.view();
    window.set_button_x(view.frame_to_x(ORIGIN - 0.5) as f32);
    window.set_button_width(view.interval_width(ORIGIN..ORIGIN + 2.0).unwrap() as f32);
    let [left, width] = timeline.scrollbar();
    window.set_scroll_x(left as f32);
    window.set_scroll_width(width as f32);
}

fn main() -> Result<(), slint::PlatformError> {
    let window = ViewportHost::new()?;
    window.on_tab_neighbor(|items, id, forward| {
        let selectable = items
            .iter()
            .filter_map(|item| (!item.disabled && !item.hidden).then_some(item.id));
        tab_neighbor(selectable, id.as_str(), forward).unwrap_or_default()
    });
    let layout = Rc::new(RefCell::new(ruler(&window, window.get_ruler_width())));
    let weak = window.as_weak();
    let state = layout.clone();
    window.on_ruler_resized(move |width| {
        if let Some(window) = weak.upgrade() {
            *state.borrow_mut() = ruler(&window, width);
        }
    });
    window.on_ruler_value_at(move |x| {
        layout
            .borrow()
            .as_ref()
            .and_then(|layout| layout.value_at(f64::from(x)))
            .map_or_else(SharedString::default, |value| value.to_string().into())
    });

    let timeline = Rc::new(RefCell::new(
        TimelineViewport::new(
            ORIGIN..ORIGIN + 120.0,
            f64::from(window.get_timeline_width()),
        )
        .unwrap(),
    ));
    draw(&window, &timeline.borrow());
    let (weak, state) = (window.as_weak(), timeline.clone());
    window.on_timeline_resized(move |width| {
        if let Some(window) = weak.upgrade() {
            state.borrow_mut().resize(f64::from(width));
            draw(&window, &state.borrow());
        }
    });
    let (weak, state) = (window.as_weak(), timeline.clone());
    window.on_pan(move |delta| {
        if let Some(window) = weak.upgrade() {
            state.borrow_mut().pan(f64::from(delta));
            draw(&window, &state.borrow());
        }
    });
    let weak = window.as_weak();
    window.on_zoom(move |x, delta| {
        let Some(window) = weak.upgrade() else {
            return false;
        };
        let changed = timeline
            .borrow_mut()
            .zoom_wheel(f64::from(x), f64::from(delta));
        if changed {
            draw(&window, &timeline.borrow());
        }
        changed
    });
    let weak = window.as_weak();
    window.window().on_close_requested(move || {
        if let Some(window) = weak.upgrade() {
            window.invoke_cancel_zoom();
        }
        slint::CloseRequestResponse::HideWindow
    });
    window.run()
}
