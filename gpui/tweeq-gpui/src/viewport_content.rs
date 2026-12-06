use gpui::{AnyElement, App, AvailableSpace, Bounds, IntoElement, Pixels, Styled, Window, div};

// Lay out the slot against the measured viewport, not against the previous
// frame's width. The overflow clip applies to both paint and hit testing.
pub(crate) fn prepaint_content(
    content: AnyElement,
    bounds: Bounds<Pixels>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    use gpui::ParentElement as _;

    let mut child = div()
        .relative()
        .size_full()
        .overflow_hidden()
        .child(content)
        .into_any_element();
    child.prepaint_as_root(
        bounds.origin,
        bounds.size.map(AvailableSpace::Definite),
        window,
        cx,
    );
    child
}
