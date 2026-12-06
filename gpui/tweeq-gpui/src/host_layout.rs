use gpui::{
    AnyElement, App, FontWeight, IntoElement, Pixels, RenderOnce, SharedString, Window, div,
    prelude::*, px, relative,
};

use crate::{NumberPalette, StyleProfile};

/// A client-area surface that reads the window's current profile. Hosts can
/// mount existing optional layers without installing any window-global theme.
#[derive(IntoElement)]
pub struct Viewport {
    content: AnyElement,
    overlay: Option<AnyElement>,
    palette: NumberPalette,
}

impl Viewport {
    pub fn new(content: impl IntoElement) -> Self {
        Self {
            content: content.into_any_element(),
            overlay: None,
            palette: NumberPalette::default(),
        }
    }

    pub fn with_overlay(mut self, overlay: impl IntoElement) -> Self {
        self.overlay = Some(overlay.into_any_element());
        self
    }

    pub fn with_palette(mut self, palette: NumberPalette) -> Self {
        self.palette = palette;
        self
    }
}

impl RenderOnce for Viewport {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = StyleProfile::resolve(window, cx, self.palette);
        style.text(
            div()
                .relative()
                .size_full()
                .min_w_0()
                .min_h_0()
                .bg(style.colors.window)
                .child(self.content)
                .children(self.overlay),
        )
    }
}

/// A client-area title bar. Its icon/menu and all controls belong to the host;
/// it does not create native drag regions or replace the OS window buttons.
#[derive(IntoElement)]
pub struct TitleBar {
    title: SharedString,
    icon: Option<AnyElement>,
    left: Option<AnyElement>,
    center: Option<AnyElement>,
    right: Option<AnyElement>,
    height: Pixels,
    palette: NumberPalette,
}

impl TitleBar {
    pub fn new(title: impl Into<SharedString>) -> Self {
        Self {
            title: title.into(),
            icon: None,
            left: None,
            center: None,
            right: None,
            height: px(38.),
            palette: NumberPalette::default(),
        }
    }

    pub fn with_icon(mut self, icon: impl IntoElement) -> Self {
        self.icon = Some(icon.into_any_element());
        self
    }

    pub fn with_left(mut self, left: impl IntoElement) -> Self {
        self.left = Some(left.into_any_element());
        self
    }

    pub fn with_center(mut self, center: impl IntoElement) -> Self {
        self.center = Some(center.into_any_element());
        self
    }

    pub fn with_right(mut self, right: impl IntoElement) -> Self {
        self.right = Some(right.into_any_element());
        self
    }

    /// Minimum client-area height. The profile can require extra space.
    pub fn with_height(mut self, height: Pixels) -> Self {
        self.height = height;
        self
    }

    pub fn with_palette(mut self, palette: NumberPalette) -> Self {
        self.palette = palette;
        self
    }

    pub fn height_for(&self, style: &StyleProfile) -> Pixels {
        self.height
            .max(style.metrics.button_height + style.metrics.grouped_gap * 2.)
    }
}

impl RenderOnce for TitleBar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = StyleProfile::resolve(window, cx, self.palette);
        let height = self.height_for(&style);
        let gap = style.metrics.grouped_gap;
        style.text(
            div()
                .w_full()
                .h(height)
                .flex_none()
                .flex()
                .items_center()
                .gap(gap)
                .px(style.metrics.gap)
                .bg(style.colors.window)
                .border_b_1()
                .border_color(style.colors.border)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap(gap)
                        .children(self.icon.map(|icon| div().flex_none().child(icon)))
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(self.title),
                        )
                        .children(self.left),
                )
                .children(
                    self.center
                        .map(|center| div().max_w(relative(0.45)).flex_none().child(center)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .justify_end()
                        .gap(gap)
                        .children(self.right),
                ),
        )
    }
}

/// Optional composition of a title bar, body and host-supplied overlay. Mount
/// inside an existing `ModalRoot` if the app has one; no second root is created.
#[derive(IntoElement)]
pub struct TweeqApp {
    title: Option<AnyElement>,
    body: AnyElement,
    overlay: Option<AnyElement>,
    palette: NumberPalette,
}

impl TweeqApp {
    pub fn new(body: impl IntoElement) -> Self {
        Self {
            title: None,
            body: body.into_any_element(),
            overlay: None,
            palette: NumberPalette::default(),
        }
    }

    pub fn with_title(mut self, title: impl IntoElement) -> Self {
        self.title = Some(title.into_any_element());
        self
    }

    pub fn with_overlay(mut self, overlay: impl IntoElement) -> Self {
        self.overlay = Some(overlay.into_any_element());
        self
    }

    pub fn with_palette(mut self, palette: NumberPalette) -> Self {
        self.palette = palette;
        self
    }
}

impl RenderOnce for TweeqApp {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let mut viewport = Viewport::new(
            div()
                .size_full()
                .flex()
                .flex_col()
                .children(self.title)
                .child(div().flex_1().min_w_0().min_h_0().child(self.body)),
        )
        .with_palette(self.palette);
        viewport.overlay = self.overlay;
        viewport
    }
}
