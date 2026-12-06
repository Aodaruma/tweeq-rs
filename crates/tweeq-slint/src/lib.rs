//! Editing bridge for the Tweeq Slint controls.
//!
//! Slint views carry display strings and pointer coordinates. The host owns an
//! [`Editor`] and observes its edit events to persist values or record history.

mod color;
mod commands;
mod dropdown;
mod editor;
mod expression;
mod modal;
mod rotary;
mod tabs;
mod viewport;
mod zui;

pub use color::{ColorAdjustment, ColorChannel, ColorMode, ColorView};
pub use commands::{command_indices, remember_command};
pub use dropdown::fuzzy_option_indices;
pub use editor::{
    ComplexField, ComplexFieldError, ComplexInput, Editor, NumberOptions, NumberView, ScrubStart,
    SlintEditEvent, TimecodeFormat, TimecodeView, VectorRegistrationError,
};
pub use modal::{ModalFormChange, ModalFormEdit};
pub use tabs::tab_neighbor;
pub use tweeq_core::{
    EditEvent, EditOperation, EditSessionId, GestureModifiers, NumberConstraints, ParamId,
    ParamSnapshot, ParamValue, SelectionRect, TimecodeUnit, TimelineView, ViewTransform,
    format_timecode, hsva_to_rgba, parse_timecode,
};
pub use viewport::{RulerError, RulerLayout, RulerMark, RulerTick, TimelineViewport};
pub use zui::{ZuiTouchEffect, ZuiTouchGate, zui_motion};
