use gpui::{Background, Hsla, Pixels, px};
use gpui_kit::component::{Theme, ThemeToken};
use tweeq_gpui::{ScrollbarVisibility, StyleColors, StyleMetrics, StyleProfile};

// Keep a resolved gradient, while also respecting a host edit of the plain role.
fn background(token: ThemeToken, color: Hsla) -> Background {
    if token.color == color {
        token.background
    } else {
        color.into()
    }
}

/// Read a Kit 0.12 host's theme without installing or modifying it.
pub fn kit_profile(theme: &Theme, rem: Pixels) -> StyleProfile {
    let semantic = theme.semantic_tokens();
    let colors = &theme.tokens;
    let unit = rem / 16.;
    let medium = unit * 32.;
    let input = if colors.input.color == theme.input && colors.input.background.as_solid().is_none()
    {
        colors.input.background
    } else if theme.is_dark() {
        theme.input_background().into()
    } else {
        background(colors.background, theme.background)
    };
    StyleProfile {
        colors: StyleColors {
            window: background(colors.background, theme.background),
            foreground: semantic.colors.foreground,
            muted: semantic.colors.muted_foreground,
            border: semantic.colors.border,
            input,
            input_border: semantic.colors.input,
            input_hover: input,
            ring: semantic.colors.ring,
            caret: theme.caret,
            selection: semantic.colors.selection,
            invalid: semantic.colors.destructive,
            primary: background(colors.button_primary, theme.button_primary),
            primary_hover: background(colors.button_primary_hover, theme.button_primary_hover),
            on_primary: theme.button_primary_foreground,
            button: background(colors.button, theme.button),
            button_hover: background(colors.button_hover, theme.button_hover),
            button_text: theme.button_foreground,
            popover: background(colors.popover, theme.popover),
            popover_text: semantic.colors.surface_foreground,
            dialog: background(colors.background, theme.background),
            backdrop: semantic.colors.muted.into(),
            list_hover: background(colors.list_hover, theme.list_hover),
            list_selected: background(colors.list_active, theme.list_active),
            list_selected_text: theme.popover_foreground,
            tab_bar: background(colors.tab_bar, theme.tab_bar),
            tab: background(colors.tab, theme.tab),
            tab_active: background(colors.tab_active, theme.tab_active),
            tab_text: theme.tab_foreground,
            tab_active_text: theme.tab_active_foreground,
            segmented: background(colors.tab_bar_segmented, theme.tab_bar_segmented),
            switch_track: background(colors.switch, theme.switch),
            switch_thumb: theme.switch_thumb.into(),
            scrollbar_thumb: theme.scrollbar_thumb,
        },
        metrics: StyleMetrics {
            input_height: medium,
            input_padding: unit * 10.,
            button_height: medium,
            button_padding: unit * 10.,
            checkbox: unit * 16.,
            switch_width: unit * 36.,
            switch_height: unit * 20.,
            tab_height: medium,
            underline_tab_height: unit * 36.,
            list_row: semantic.typography.sm.line_height + unit * 8.,
            radius: semantic.radius.md,
            popover_radius: semantic.radius.md,
            dialog_radius: semantic.radius.lg,
            gap: semantic.spacing.sm,
            grouped_gap: semantic.spacing.xxs,
            popover_padding: semantic.spacing.md,
            dialog_padding: semantic.spacing.lg,
            scrollbar_width: unit * 4.,
        },
        font: Some(semantic.typography.sans),
        text_size: semantic.typography.sm.size,
        line_height: semantic.typography.sm.line_height,
        mono_font: Some(semantic.typography.mono),
        mono_size: semantic.typography.mono_md.size,
        mono_line_height: semantic.typography.mono_md.line_height.max(px(1.)),
        focus_ring: theme.focus_ring,
        surface_shadow: Some(semantic.shadow.md),
        scrollbar: match theme.scrollbar_mode {
            gpui_kit::base::ScrollbarMode::Always => ScrollbarVisibility::Always,
            gpui_kit::base::ScrollbarMode::Hover => ScrollbarVisibility::Hover,
            gpui_kit::base::ScrollbarMode::Scrolling => ScrollbarVisibility::Scrolling,
        },
    }
}
