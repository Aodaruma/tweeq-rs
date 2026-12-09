/// Finds the next or previous enabled, visible tab ID in display order.
///
/// The host supplies selectable IDs only. Navigation wraps; if the current ID
/// is missing, it starts at the first (forward) or last (backward) item.
#[must_use]
pub fn tab_neighbor<T: AsRef<str>>(
    selectable: impl IntoIterator<Item = T>,
    current: &str,
    forward: bool,
) -> Option<T> {
    let mut ids: Vec<_> = selectable
        .into_iter()
        .filter(|id| !id.as_ref().is_empty())
        .collect();
    let count = ids.len();
    if count == 0 {
        return None;
    }
    let index = match (ids.iter().position(|id| id.as_ref() == current), forward) {
        (Some(index), true) => (index + 1) % count,
        (Some(index), false) => (index + count - 1) % count,
        (None, true) => 0,
        (None, false) => count - 1,
    };
    Some(ids.swap_remove(index))
}

#[cfg(test)]
mod tests {
    use super::tab_neighbor;

    #[test]
    fn wraps_in_both_directions_and_handles_replacement_or_empty_items() {
        assert_eq!(
            tab_neighbor(["layers", "", "clips"], "layers", true),
            Some("clips")
        );
        assert_eq!(
            tab_neighbor(["layers", "clips"], "clips", true),
            Some("layers")
        );
        assert_eq!(
            tab_neighbor(["layers", "clips"], "layers", false),
            Some("clips")
        );
        assert_eq!(
            tab_neighbor(["layers", "clips"], "removed", true),
            Some("layers")
        );
        assert_eq!(
            tab_neighbor(["layers", "clips"], "removed", false),
            Some("clips")
        );
        assert_eq!(tab_neighbor::<&str>([], "layers", true), None);
    }
}
