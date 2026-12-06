use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

use gpui::{
    App, Background, BorderStyle, Bounds, BoxShadow, ClickEvent, Corners, Div, Hsla, MouseButton,
    Pixels, SharedString, Stateful, Window, bounce, canvas, div, ease_in_out, point, prelude::*,
    px, quad, size,
};

use crate::{
    GroupPosition, NumberPalette, StyleProfile,
    motion::{Curve, Tween, mix_color},
};

const BLINK_CYCLE: Duration = Duration::from_millis(1000);
const FLASH_CYCLE: Duration = Duration::from_millis(600);
const FLASH_DURATION: Duration = Duration::from_millis(1200);

enum Motion {
    Blink(f32),
    Flash(f32),
}

fn phase(elapsed: Duration, cycle: Duration) -> f32 {
    (elapsed.as_nanos() % cycle.as_nanos()) as f32 / cycle.as_nanos() as f32
}

fn motion(now: Instant, blink_since: Option<Instant>, flash_at: Option<Instant>) -> Option<Motion> {
    let flash_end = flash_at.map(|start| start + FLASH_DURATION);
    if let Some(start) = flash_at
        && now.saturating_duration_since(start) < FLASH_DURATION
    {
        return Some(Motion::Flash(bounce(ease_in_out)(phase(
            now.saturating_duration_since(start),
            FLASH_CYCLE,
        ))));
    }
    blink_since.map(|start| {
        // The flash replaces the blink animation; the next blink starts from rest.
        let start = flash_end.map_or(start, |end| start.max(end));
        Motion::Blink(bounce(|t| Curve::Ease.progress(t))(phase(
            now.saturating_duration_since(start),
            BLINK_CYCLE,
        )))
    })
}

/// A momentary action. The callback is invoked once; the button holds no bound value.
pub struct Button {
    id: gpui::ElementId,
    label: SharedString,
    icon: Option<SharedString>,
    chevron: bool,
    disabled: bool,
    subtle: bool,
    position: GroupPosition,
    blink: bool,
    flash_at: Option<Instant>,
}

impl Button {
    pub fn new(id: impl Into<gpui::ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            icon: None,
            chevron: false,
            disabled: false,
            subtle: false,
            position: GroupPosition::Only,
            blink: false,
            flash_at: None,
        }
    }

    /// An 18px text glyph. Assets are not required.
    pub fn with_icon(mut self, icon: impl Into<SharedString>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    pub fn with_chevron(mut self, chevron: bool) -> Self {
        self.chevron = chevron;
        self
    }

    pub fn with_disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn with_subtle(mut self, subtle: bool) -> Self {
        self.subtle = subtle;
        self
    }

    pub fn with_position(mut self, position: GroupPosition) -> Self {
        self.position = position;
        self
    }

    /// Blink while enabled. Use the same element ID across renders.
    pub fn with_blink(mut self, blink: bool) -> Self {
        self.blink = blink;
        self
    }

    /// Play two attention pulses starting at the supplied time. Set from
    /// `cx.background_executor().now()` on each explicit request, then notify
    /// the host view. Retain the timestamp across renders to avoid restarting.
    pub fn with_flash_at(mut self, start: Option<Instant>) -> Self {
        self.flash_at = start;
        self
    }

    pub fn render(
        self,
        palette: NumberPalette,
        action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Stateful<Div> {
        self.render_with_style(&StyleProfile::tweeq(palette), action)
    }

    pub fn render_with_style(
        self,
        style: &StyleProfile,
        action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Stateful<Div> {
        let colors = &style.colors;
        let height = style.metrics.button_height;
        let radius = style.metrics.radius;
        let ring = colors.ring;
        let (rest, hover, text) = if self.subtle {
            (colors.button, colors.button_hover, colors.button_text)
        } else {
            (colors.primary, colors.primary_hover, colors.on_primary)
        };
        let tweeq_subtle =
            self.subtle && style.surface_shadow.is_none() && hover == colors.primary_hover;
        let (hover_text, blink_peak) = if tweeq_subtle {
            (colors.on_primary, colors.border.into())
        } else {
            (text, hover)
        };
        let label = if self.label.is_empty() {
            self.icon.clone().unwrap_or_else(|| "Action".into())
        } else {
            self.label.clone()
        };
        let corners = self.position.corners_at(radius);
        let ink = Rc::new(Cell::new(text));
        let base = face_with_ink(
            div()
                .id(self.id)
                .role(gpui::Role::Button)
                .aria_label(label)
                .children((!self.disabled).then(|| Decoration {
                    hover,
                    hover_text,
                    rest,
                    text,
                    blink_peak,
                    corners,
                    ring,
                    blink: self.blink,
                    flash_at: self.flash_at,
                    ink: ink.clone(),
                })),
            self.label,
            self.icon,
            height,
            style.metrics.button_padding,
            tweeq_subtle.then(|| ink.clone()),
        )
        .when(self.chevron, |el| {
            el.pr(px(7.)).child(Ink {
                glyph: div()
                    .ml_auto()
                    .w(px(9.))
                    .flex_none()
                    .opacity(0.65)
                    .child("⌄"),
                color: tweeq_subtle.then_some(ink),
            })
        });
        let base = self
            .position
            .style_at(style.input(base).h(height), radius)
            .min_w(height)
            .border_1()
            .border_color(if self.subtle {
                colors.input_border
            } else {
                ring.opacity(0.)
            })
            .bg(rest)
            .text_color(text);
        if self.disabled {
            base.opacity(0.4)
        } else {
            base.tab_index(0)
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                .focus(move |el| el.border_color(ring))
                .on_click(action)
        }
    }
}

#[derive(Default)]
struct DecorationState {
    hover: Tween<f32>,
    hovered: Rc<Cell<bool>>,
    blink_since: Option<Instant>,
}

#[derive(IntoElement)]
struct Decoration {
    hover: Background,
    rest: Background,
    text: Hsla,
    hover_text: Hsla,
    blink_peak: Background,
    corners: Corners<Pixels>,
    ring: Hsla,
    blink: bool,
    flash_at: Option<Instant>,
    ink: Rc<Cell<Hsla>>,
}

impl RenderOnce for Decoration {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (hovered, hover_phase, motion) =
            window.with_global_id("tweeq-button-fill".into(), |id, window| {
                window.with_element_state(id, |state: Option<DecorationState>, window| {
                    let mut state = state.unwrap_or_default();
                    let now = cx.background_executor().now();
                    state.blink_since = (self.blink && self.blink_peak != self.rest)
                        .then(|| state.blink_since.unwrap_or(now));
                    let motion = (!cx.reduce_motion())
                        .then(|| motion(now, state.blink_since, self.flash_at))
                        .flatten();
                    let target = if state.hovered.get() { 1. } else { 0. };
                    let hover = if matches!(motion, Some(Motion::Blink(_))) {
                        state.hover = Tween::default();
                        0.
                    } else if self.rest == self.hover && self.text == self.hover_text {
                        0.
                    } else {
                        state.hover.scalar(target, Curve::Hover, window, cx)
                    };
                    ((state.hovered.clone(), hover, motion), state)
                })
            });
        let (peak, phase, ink_phase, pulse) = match motion {
            Some(Motion::Blink(phase)) => (self.blink_peak, phase, 0., 0.),
            Some(Motion::Flash(pulse)) => (self.hover, hover_phase, hover_phase, pulse),
            None => (self.hover, hover_phase, hover_phase, 0.),
        };
        self.ink
            .set(mix_color(self.text, self.hover_text, ink_phase));
        let fill = animated_fill(self.rest, peak, phase);
        let view = window.current_view();
        div()
            .id("tweeq-button-hover")
            .absolute()
            .inset(px(-1.))
            .on_hover(move |hover, _, cx| {
                hovered.set(*hover);
                cx.notify(view);
            })
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds: Bounds<Pixels>, (), window, _| {
                        if motion.is_some() {
                            window.request_animation_frame();
                        }
                        if pulse > 0. {
                            let center = bounds.center();
                            let scale = 1. + 0.06 * pulse;
                            let size = size(bounds.size.width * scale, bounds.size.height * scale);
                            let shape =
                                Bounds::new(center - point(size.width, size.height) / 2., size);
                            let glow = self.ring.opacity(pulse);
                            window.paint_drop_shadows(
                                shape,
                                self.corners,
                                &[
                                    BoxShadow::new(px(0.), px(0.), glow)
                                        .spread_radius(px(2.) * pulse),
                                    BoxShadow::new(px(0.), px(0.), glow)
                                        .spread_radius(px(1.) * pulse)
                                        .blur_radius(px(10.) * pulse),
                                ],
                            );
                        }
                        if let Some(fill) = fill.or_else(|| (pulse > 0.).then_some(self.rest)) {
                            window.paint_quad(quad(
                                bounds,
                                self.corners,
                                fill,
                                px(0.),
                                Hsla::default(),
                                BorderStyle::Solid,
                            ));
                        }
                    },
                )
                .size_full(),
            )
    }
}

fn animated_fill(rest: Background, peak: Background, phase: f32) -> Option<Background> {
    if phase == 0. || rest == peak {
        None
    } else if phase == 1. {
        Some(peak)
    } else if let (Some(rest), Some(peak)) = (rest.as_solid(), peak.as_solid())
        && rest.a == 1.
        && peak.a == 1.
    {
        Some(mix_color(rest, peak, phase).into())
    } else {
        Some(peak.opacity(phase))
    }
}

#[derive(IntoElement)]
struct Ink {
    glyph: Div,
    color: Option<Rc<Cell<Hsla>>>,
}

impl RenderOnce for Ink {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        self.glyph
            .when_some(self.color, |glyph, color| glyph.text_color(color.get()))
    }
}

pub(crate) fn button_face(
    base: Stateful<Div>,
    label: SharedString,
    icon: Option<SharedString>,
    height: gpui::Pixels,
    padding: gpui::Pixels,
) -> Stateful<Div> {
    face_with_ink(base, label, icon, height, padding, None)
}

fn face_with_ink(
    base: Stateful<Div>,
    label: SharedString,
    icon: Option<SharedString>,
    height: Pixels,
    padding: Pixels,
    ink: Option<Rc<Cell<Hsla>>>,
) -> Stateful<Div> {
    let padding = if label.is_empty() {
        px(0.)
    } else if icon.is_some() {
        px(6.)
    } else {
        padding
    };
    base.flex()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .min_w(height)
        .px(padding)
        .children(icon.map(|icon| Ink {
            glyph: icon_glyph(icon),
            color: ink.clone(),
        }))
        .children((!label.is_empty()).then(|| Ink {
            glyph: div().min_w_0().truncate().child(label),
            color: ink,
        }))
}

pub(crate) fn icon_glyph(icon: SharedString) -> Div {
    div()
        .flex()
        .items_center()
        .justify_center()
        .flex_none()
        .size(px(18.))
        .text_size(px(17.))
        .child(icon)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::motion::frame;
    use gpui::{
        Context, KeyUpEvent, Keystroke, Modifiers, Rgba, TestAppContext, VisualTestContext,
        WindowOptions,
    };

    #[test]
    fn blink_alternates_and_flash_runs_twice_with_retrigger() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        for (ms, expected) in [(0, 0.), (250, 0.8024), (500, 1.), (750, 0.8024), (1000, 0.)] {
            let Some(Motion::Blink(actual)) = motion(at(ms), Some(start), None) else {
                panic!("missing blink at {ms} ms")
            };
            assert!((actual - expected).abs() < 0.0001);
        }
        for (ms, expected) in [(0, 0.), (150, 0.5), (300, 1.), (600, 0.), (900, 1.)] {
            assert!(
                matches!(motion(at(ms), Some(start), Some(start)), Some(Motion::Flash(value)) if value == expected)
            );
        }
        assert!(motion(at(1200), None, Some(start)).is_none());
        assert!(matches!(
            motion(at(1200), Some(start), Some(start)),
            Some(Motion::Blink(0.))
        ));
        assert!(matches!(
            motion(at(700), None, Some(at(700))),
            Some(Motion::Flash(0.))
        ));
    }

    #[test]
    fn tweeq_subtle_hover_uses_readable_on_accent_in_both_palettes() {
        fn luminance(color: Hsla) -> f32 {
            let to_linear = |channel: f32| {
                if channel <= 0.04045 {
                    channel / 12.92
                } else {
                    ((channel + 0.055) / 1.055).powf(2.4)
                }
            };
            let Rgba { r, g, b, .. } = color.into();
            0.2126 * to_linear(r) + 0.7152 * to_linear(g) + 0.0722 * to_linear(b)
        }
        for palette in [NumberPalette::default(), NumberPalette::dark()] {
            let colors = StyleProfile::tweeq(palette).colors;
            assert_eq!(colors.button_hover, colors.primary_hover);
            let a = luminance(colors.button_hover.as_solid().unwrap());
            let b = luminance(colors.on_primary);
            let ratio = (a.max(b) + 0.05) / (a.min(b) + 0.05);
            println!("Subtle hover contrast {ratio:.2}:1");
            assert!(ratio >= 4.5);
        }
    }

    #[derive(Default)]
    struct Example {
        blink: bool,
        flash: Option<Instant>,
        disabled: bool,
        clicks: usize,
    }

    impl Render for Example {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div().child(
                Button::new("action", "Action")
                    .with_subtle(true)
                    .with_blink(self.blink)
                    .with_flash_at(self.flash)
                    .with_disabled(self.disabled)
                    .render(
                        NumberPalette::default(),
                        cx.listener(|this, _, _, _| this.clicks += 1),
                    )
                    .debug_selector(|| "action".into())
                    .w(px(90.)),
            )
        }
    }

    #[test]
    fn same_button_keeps_bounds_focus_and_clicks_and_stops_scheduling() {
        let cx = &mut TestAppContext::single();
        let handle = cx.update(|cx| {
            cx.open_window(WindowOptions::default(), |_, cx| {
                cx.new(|_| Example::default())
            })
            .unwrap()
        });
        let mut visual = VisualTestContext::from_window(handle.into(), cx);
        visual.update(|window, cx| window.draw(cx).clear(cx));
        let bounds = visual.debug_bounds("action").unwrap();
        let center = bounds.center();
        let across = point(bounds.right() + px(30.), center.y);
        let colors = StyleProfile::tweeq(NumberPalette::default()).colors;
        let fill = |visual: &mut VisualTestContext| {
            visual.update(|window, _| {
                let bounds = bounds.scale(window.scale_factor());
                window
                    .painted_quads()
                    .into_iter()
                    .filter(|quad| quad.bounds == bounds && !quad.background.is_transparent())
                    .map(|quad| quad.background)
                    .next_back()
                    .unwrap()
            })
        };
        visual.simulate_mouse_move(across, None, Modifiers::none());
        frame(&mut visual, 151);
        assert_eq!(fill(&mut visual), colors.button);
        visual.simulate_mouse_move(center, None, Modifiers::none());
        frame(&mut visual, 75);
        let midway = fill(&mut visual);
        assert_ne!(midway, colors.button);
        assert_ne!(midway, colors.button_hover);
        frame(&mut visual, 75);
        assert_eq!(fill(&mut visual), colors.button_hover);
        assert_eq!(frame(&mut visual, 16), 0);
        visual.simulate_click(center, Modifiers::none());
        assert!(visual.update(|window, cx| window.focused(cx).is_none()));
        visual.update(|window, cx| window.focus_next(cx));
        visual.run_until_parked();
        let focus = visual.update(|window, cx| window.focused(cx).unwrap());
        visual.simulate_keystrokes("space");
        visual.simulate_event(KeyUpEvent {
            keystroke: Keystroke::parse("space").unwrap(),
        });
        handle
            .update(cx, |view, _, cx| {
                assert_eq!(view.clicks, 2);
                view.flash = Some(cx.background_executor().now());
                cx.notify();
            })
            .unwrap();
        visual.run_until_parked();
        assert!(frame(&mut visual, 300) > 0);
        assert_eq!(visual.debug_bounds("action"), Some(bounds));
        assert!(visual.update(|window, _| focus.is_focused(window)));
        assert!(frame(&mut visual, 900) > 0);
        assert_eq!(frame(&mut visual, 16), 0);
        assert_eq!(fill(&mut visual), colors.button);

        handle
            .update(cx, |view, _, cx| {
                view.blink = true;
                cx.notify();
            })
            .unwrap();
        visual.run_until_parked();
        assert!(frame(&mut visual, 500) > 0);
        assert_eq!(fill(&mut visual), colors.border.into());
        handle
            .update(cx, |view, _, cx| {
                view.disabled = true;
                cx.notify();
            })
            .unwrap();
        visual.run_until_parked();
        frame(&mut visual, 16);
        assert_eq!(frame(&mut visual, 16), 0);
        visual.simulate_mouse_move(center, None, Modifiers::none());
        visual.simulate_click(center, Modifiers::none());
        handle
            .update(cx, |view, _, _| assert_eq!(view.clicks, 2))
            .unwrap();
    }
}
