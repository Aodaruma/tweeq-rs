#![deny(unsafe_code)]
#![cfg(windows)]

mod angle;
mod bezier;
mod boolean;
mod button;
#[allow(unsafe_code)]
mod capture;
mod choice;
mod code;
mod color;
mod command_palette;
mod complex;
mod dropdown;
mod edit;
mod exact_edit;
mod host_layout;
mod layout;
mod motion;
mod number;
mod pane_expandable;
mod pane_floating;
mod pane_modal;
mod pane_modal_forms;
mod pane_split;
mod pane_zui;
mod popover;
mod relative_motion;
mod ruler;
mod selection;
mod shuffle;
mod string;
mod style;
mod tabs;
mod text;
mod timecode;
mod timeline;
mod tooltip;
mod translate;
mod value_edit;
mod vector;
mod viewport_content;

pub use bezier::{CubicBezier, CubicBezierEditEvent};
pub use boolean::{Boolean, BooleanKind};
pub use button::Button;
pub use choice::{Choice, ChoiceOption};
pub use code::Code;
pub use color::Color;
pub use command_palette::{CommandAction, CommandInvoked, CommandPalette};
pub use complex::{Complex, ComplexEditEvent, ComplexField, ComplexInput};
pub use dropdown::Dropdown;
pub use exact_edit::ExactEditEvent;
pub use host_layout::{TitleBar, TweeqApp, Viewport};
pub use layout::{
    GroupAxis, GroupPosition, input_group, parameter_group, parameter_heading, parameter_row,
    parameter_row_with_style,
};
pub use number::Number;
pub use pane_expandable::{PaneExpandable, PaneOpenChanged};
pub use pane_floating::{FloatingChanged, FloatingDimension, FloatingPosition, PaneFloating};
pub use pane_modal::{ModalClose, ModalRoot, PaneModal, PaneModalClosed};
pub use pane_modal_forms::{
    ModalEdit, ModalForm, ModalTab, ModalTabValues, ModalValues, PaneModalComplex, PaneModalTabs,
};
pub use pane_split::{PaneSplit, SplitEvent, SplitLayout, SplitPane, SplitSize};
pub use pane_zui::{PaneZui, ZuiEvent, ZuiLayout};
pub use popover::{Popover, PopoverDismiss, PopoverPlacement};
pub use relative_motion::{
    RelativeKeys, RelativeMotion, RelativeMotionBatch, RelativeMotionProvider,
    RelativeMotionSession, RelativeMotionStatus,
};
pub use ruler::{Ruler, RulerDrag, RulerLayout, RulerRangeError, RulerTick};
pub use selection::{SelectionContext, SelectionEditEvent, selectable};
pub use shuffle::{Shuffle, ShuffleAction};
pub use string::InputString;
pub use style::{NumberPalette, ScrollbarVisibility, StyleColors, StyleMetrics, StyleProfile};
pub use tabs::{TabItem, Tabs, TabsChanged};
pub use timecode::{Timecode, TimecodeEditEvent, TimecodeFormat};
pub use timeline::{Timeline, TimelineBoundsError, TimelineEvent, TimelineLayout};
pub use tooltip::{Tooltip, TooltipLayer, tooltip, tooltip_with_focus};
pub use tweeq_core::{
    EditEvent, EditOperation, EditSessionId, NumberConstraints, ParamId, ParamSnapshot, ParamValue,
    TimecodeUnit, TimelineView, ViewTransform,
};
pub use vector::{
    VectorComponent, VectorDimensionsError, VectorEditEvent, VectorInput, VectorValue,
};

#[cfg(test)]
fn test_window<V: gpui::Render>(
    cx: &gpui::TestAppContext,
    options: gpui::WindowOptions,
    build: impl FnOnce(&mut gpui::Window, &mut gpui::App) -> gpui::Entity<V> + 'static,
) -> gpui::WindowHandle<V> {
    let opening = cx.update(|cx| cx.open_window(options, build));
    cx.foreground_executor().block_test(opening).unwrap()
}

fn reserve_keys(cx: &mut gpui::App, keys: &[&'static str], context: &'static str) {
    use gpui::{KeyBinding, NoAction};

    let missing = {
        let bindings = cx.key_bindings();
        let bindings = bindings.borrow();
        keys.iter()
            .copied()
            .map(|key| KeyBinding::new(key, NoAction, Some(context)))
            .filter(|mask| {
                bindings
                    .bindings()
                    .rev()
                    .find(|binding| binding.keystrokes() == mask.keystrokes())
                    .is_none_or(|binding| {
                        binding.predicate() != mask.predicate()
                            || !binding.action().as_any().is::<NoAction>()
                    })
            })
            .collect::<Vec<_>>()
    };
    if !missing.is_empty() {
        cx.bind_keys(missing);
    }
}
