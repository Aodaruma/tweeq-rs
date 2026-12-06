use std::{collections::HashMap, time::Duration};

use gpui::{
    App, Background, BoxShadow, Font, FontFeatures, Global, Hsla, Pixels, SharedString, Styled,
    Subscription, TextRun, Window, WindowId, prelude::*, px, rgb,
};

pub(crate) const CONTROL: Pixels = px(24.);
pub(crate) const RADIUS: Pixels = px(4.);
pub(crate) const RELATED: Pixels = px(9.);
pub(crate) const CONNECTED: Pixels = px(2.);
pub(crate) const POPUP: Pixels = px(240.);

/// Host design roles. Backgrounds retain GPUI fills, including gradients.
#[derive(Clone, Debug, PartialEq)]
pub struct StyleColors {
    pub window: Background,
    pub foreground: Hsla,
    pub muted: Hsla,
    pub border: Hsla,
    pub input: Background,
    pub input_border: Hsla,
    pub input_hover: Background,
    pub ring: Hsla,
    pub caret: Hsla,
    pub selection: Hsla,
    pub invalid: Hsla,
    pub primary: Background,
    pub primary_hover: Background,
    pub on_primary: Hsla,
    pub button: Background,
    pub button_hover: Background,
    pub button_text: Hsla,
    pub popover: Background,
    pub popover_text: Hsla,
    pub dialog: Background,
    pub backdrop: Background,
    pub list_hover: Background,
    pub list_selected: Background,
    pub list_selected_text: Hsla,
    pub tab_bar: Background,
    pub tab: Background,
    pub tab_active: Background,
    pub tab_text: Hsla,
    pub tab_active_text: Hsla,
    pub segmented: Background,
    pub switch_track: Background,
    pub switch_thumb: Background,
    pub scrollbar_thumb: Hsla,
}

/// Component metrics in logical pixels; editing units are independent of these.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StyleMetrics {
    pub input_height: Pixels,
    pub input_padding: Pixels,
    pub button_height: Pixels,
    pub button_padding: Pixels,
    pub checkbox: Pixels,
    pub switch_width: Pixels,
    pub switch_height: Pixels,
    pub tab_height: Pixels,
    pub underline_tab_height: Pixels,
    pub list_row: Pixels,
    pub radius: Pixels,
    pub popover_radius: Pixels,
    pub dialog_radius: Pixels,
    pub gap: Pixels,
    pub grouped_gap: Pixels,
    pub popover_padding: Pixels,
    pub dialog_padding: Pixels,
    pub scrollbar_width: Pixels,
}

/// Optional window-local appearance, without a dependency on a host toolkit.
/// The default appearance uses each widget's existing `NumberPalette`.
#[derive(Clone, Debug, PartialEq)]
pub struct StyleProfile {
    pub colors: StyleColors,
    pub metrics: StyleMetrics,
    pub font: Option<SharedString>,
    pub text_size: Pixels,
    pub line_height: Pixels,
    pub mono_font: Option<SharedString>,
    pub mono_size: Pixels,
    pub mono_line_height: Pixels,
    pub focus_ring: bool,
    pub surface_shadow: Option<Vec<BoxShadow>>,
    pub scrollbar: ScrollbarVisibility,
}

/// When the read-only scroll position indicator in a split pane is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScrollbarVisibility {
    Always,
    Hover,
    Scrolling,
}

struct WindowAppearance {
    current: Option<StyleProfile>,
    pending: Option<Option<StyleProfile>>,
}

struct WindowAppearances {
    windows: HashMap<WindowId, WindowAppearance>,
    _close: Subscription,
}
impl Global for WindowAppearances {}

impl StyleProfile {
    pub fn tweeq(palette: NumberPalette) -> Self {
        let transparent = palette.background.opacity(0.).into();
        Self {
            colors: StyleColors {
                window: palette.surface().into(),
                foreground: palette.foreground,
                muted: palette.muted(),
                border: palette.border,
                input: palette.background.into(),
                input_border: palette.border.opacity(0.),
                input_hover: palette.hover().into(),
                ring: palette.focus,
                caret: palette.focus,
                selection: palette.selection,
                invalid: palette.invalid(),
                primary: palette.focus.into(),
                primary_hover: palette.accent_hover().into(),
                on_primary: palette.on_accent(),
                button: palette.hover().into(),
                button_hover: palette.accent_hover().into(),
                button_text: palette.foreground,
                popover: palette.surface().into(),
                popover_text: palette.foreground,
                dialog: palette.surface().into(),
                backdrop: palette.border.into(),
                list_hover: palette.focus.into(),
                list_selected: palette.selection.into(),
                list_selected_text: palette.on_accent(),
                tab_bar: transparent,
                tab: transparent,
                tab_active: transparent,
                tab_text: palette.foreground.opacity(0.4),
                tab_active_text: palette.foreground,
                segmented: palette.background.into(),
                switch_track: palette.background.into(),
                switch_thumb: palette.muted().into(),
                scrollbar_thumb: palette.muted().opacity(0.44),
            },
            metrics: StyleMetrics {
                input_height: CONTROL,
                input_padding: px(6.),
                button_height: CONTROL,
                button_padding: px(9.),
                checkbox: CONTROL,
                switch_width: CONTROL * 2.,
                switch_height: CONTROL,
                tab_height: CONTROL,
                underline_tab_height: CONTROL,
                list_row: CONTROL,
                radius: RADIUS,
                popover_radius: RADIUS,
                dialog_radius: RADIUS,
                gap: RELATED,
                grouped_gap: CONNECTED,
                popover_padding: px(8.),
                dialog_padding: px(12.),
                scrollbar_width: px(3.),
            },
            font: None,
            text_size: px(12.),
            line_height: px(16.),
            mono_font: None,
            mono_size: px(12.),
            mono_line_height: px(18.),
            focus_ring: true,
            surface_shadow: None,
            scrollbar: ScrollbarVisibility::Always,
        }
    }

    pub fn active<'a>(window: &Window, cx: &'a App) -> Option<&'a Self> {
        cx.try_global::<WindowAppearances>()?
            .windows
            .get(&window.window_handle().window_id())?
            .current
            .as_ref()
    }

    /// Replace the window profile; `None` restores existing per-widget styling.
    /// A captured pointer gesture keeps its layout until release or cancellation.
    pub fn apply(window: &mut Window, cx: &mut App, profile: Option<Self>) {
        let id = window.window_handle().window_id();
        if cx.try_global::<WindowAppearances>().is_none() {
            let close = cx.on_window_closed(|cx, id| {
                cx.global_mut::<WindowAppearances>().windows.remove(&id);
            });
            cx.set_global(WindowAppearances {
                windows: HashMap::new(),
                _close: close,
            });
        }
        let window_styles = &mut cx.global_mut::<WindowAppearances>().windows;
        let appearance = window_styles.entry(id).or_insert(WindowAppearance {
            current: None,
            pending: None,
        });
        if window.captured_hitbox().is_none() {
            appearance.current = profile;
            appearance.pending = None;
            window.refresh();
            return;
        }
        if appearance.pending.replace(profile).is_some() {
            return;
        }
        window
            .spawn(cx, async move |cx| {
                loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(16))
                        .await;
                    let waiting = cx.update(|window, cx| {
                        let Some(appearance) =
                            cx.global_mut::<WindowAppearances>().windows.get_mut(&id)
                        else {
                            return false;
                        };
                        if window.captured_hitbox().is_some() {
                            return appearance.pending.is_some();
                        }
                        if let Some(profile) = appearance.pending.take() {
                            appearance.current = profile;
                            window.refresh();
                        }
                        false
                    });
                    if !matches!(waiting, Ok(true)) {
                        break;
                    }
                }
            })
            .detach();
    }

    pub(crate) fn resolve(window: &Window, cx: &App, fallback: NumberPalette) -> Self {
        Self::active(window, cx)
            .cloned()
            .unwrap_or_else(|| Self::tweeq(fallback))
    }

    pub(crate) fn input<E: Styled + FluentBuilder>(&self, element: E) -> E {
        self.text(element.h(self.metrics.input_height).min_w_0())
    }

    pub(crate) fn text<E: Styled + FluentBuilder>(&self, element: E) -> E {
        element
            .text_size(self.text_size)
            .line_height(self.line_height)
            .text_color(self.colors.foreground)
            .when_some(self.font.clone(), |element, font| element.font_family(font))
    }

    /// Measure a single line in the same font and logical size used by this profile's labels.
    pub fn measure_text(&self, text: impl Into<SharedString>, window: &Window) -> Pixels {
        self.measure_with_font(text, self.text_font(window), window)
    }

    pub(crate) fn text_font(&self, window: &Window) -> Font {
        let mut font = window.text_style().font();
        if let Some(family) = &self.font {
            font.family = family.clone();
        }
        font
    }

    pub(crate) fn measure_with_font(
        &self,
        text: impl Into<SharedString>,
        font: Font,
        window: &Window,
    ) -> Pixels {
        let text = text.into();
        let run = TextRun {
            len: text.len(),
            font,
            color: self.colors.foreground,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        window
            .text_system()
            .shape_line(text, self.text_size, &[run], None)
            .width
    }

    pub(crate) fn text_palette(&self, fallback: NumberPalette) -> NumberPalette {
        NumberPalette {
            foreground: self.colors.foreground,
            focus: self.colors.caret,
            selection: self.colors.selection,
            ..fallback
        }
    }

    pub(crate) fn surface<E: Styled + FluentBuilder>(&self, element: E) -> E {
        element
            .bg(self.colors.popover)
            .text_color(self.colors.popover_text)
            .rounded(self.metrics.popover_radius)
            .border_1()
            .border_color(self.colors.border)
            .when_else(
                self.surface_shadow.is_some(),
                |element| element.shadow(self.surface_shadow.clone().unwrap()),
                |element| element.shadow_md(),
            )
    }
}

/// Tweeq's widget colors. A host can provide its own without a Kit dependency.
#[derive(Clone, Copy, PartialEq)]
pub struct NumberPalette {
    pub background: Hsla,
    pub foreground: Hsla,
    pub border: Hsla,
    pub focus: Hsla,
    pub selection: Hsla,
}

impl Default for NumberPalette {
    fn default() -> Self {
        Self {
            background: rgb(0xeff0f3).into(),
            foreground: rgb(0x1c2024).into(),
            border: rgb(0xd9d9e0).into(),
            focus: rgb(0x0000ff).into(),
            selection: rgb(0xd5dbff).into(),
        }
    }
}

impl NumberPalette {
    pub fn dark() -> Self {
        Self {
            background: rgb(0x212225).into(),
            foreground: rgb(0xeeeef0).into(),
            border: rgb(0x363a3f).into(),
            focus: rgb(0x777bff).into(),
            selection: rgb(0x353976).into(),
        }
    }

    fn is_dark(self) -> bool {
        self.background.l < 0.5
    }

    pub fn surface(self) -> Hsla {
        rgb(if self.is_dark() { 0x18191b } else { 0xfdfdfe }).into()
    }

    pub fn muted(self) -> Hsla {
        rgb(if self.is_dark() { 0xb0b4ba } else { 0x60646c }).into()
    }

    pub(crate) fn hover(self) -> Hsla {
        if self.is_dark() {
            rgb(0x272a2d).into()
        } else {
            rgb(0xe8e8ec).into()
        }
    }

    pub(crate) fn invalid(self) -> Hsla {
        rgb(if self.is_dark() { 0xff9592 } else { 0xc62a38 }).into()
    }

    pub(crate) fn on_accent(self) -> Hsla {
        rgb(if self.is_dark() { 0x111113 } else { 0xffffff }).into()
    }

    pub(crate) fn accent_hover(self) -> Hsla {
        let lightness = self.focus.l;
        Hsla {
            l: if lightness > 0.62 {
                lightness + (1. - lightness) * 0.15
            } else {
                lightness * 0.84
            },
            ..self.focus
        }
    }
}

pub(crate) fn digits() -> FontFeatures {
    FontFeatures(std::sync::Arc::new(vec![("tnum".into(), 1)]))
}

pub(crate) fn field<E: Styled>(element: E, palette: NumberPalette) -> E {
    element
        .h(CONTROL)
        .min_w_0()
        .text_size(px(12.))
        .line_height(px(16.))
        .text_color(palette.foreground)
}
