use std::collections::BTreeSet;

use crate::ParamId;

/// Persistent parameter selection with spreadsheet-like range selection.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Selection {
    selected: BTreeSet<ParamId>,
    anchor: Option<ParamId>,
}

impl Selection {
    /// Selects only `id` and moves the range anchor.
    pub fn select_only(&mut self, id: ParamId) {
        self.selected.clear();
        self.selected.insert(id);
        self.anchor = Some(id);
    }

    /// Toggles one ID and moves the range anchor to an added ID.
    pub fn toggle(&mut self, id: ParamId) {
        if !self.selected.remove(&id) {
            self.selected.insert(id);
            self.anchor = Some(id);
        }
    }

    /// Selects the inclusive range between the anchor and `id`.
    pub fn select_range(&mut self, order: &[ParamId], id: ParamId) {
        let Some(anchor) = self.anchor else {
            self.select_only(id);
            return;
        };
        let Some(start) = order.iter().position(|candidate| *candidate == anchor) else {
            self.select_only(id);
            return;
        };
        let Some(end) = order.iter().position(|candidate| *candidate == id) else {
            self.select_only(id);
            return;
        };
        let (first, last) = if start <= end {
            (start, end)
        } else {
            (end, start)
        };
        self.selected.extend(order[first..=last].iter().copied());
    }

    /// Returns whether `id` is selected.
    #[must_use]
    pub fn contains(&self, id: ParamId) -> bool {
        self.selected.contains(&id)
    }

    /// Returns selected IDs in deterministic ID order.
    pub fn iter(&self) -> impl Iterator<Item = ParamId> + '_ {
        self.selected.iter().copied()
    }

    /// Clears all selected parameters.
    pub fn clear(&mut self) {
        self.selected.clear();
        self.anchor = None;
    }
}

/// Input bounds in a shared screen coordinate space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SelectionRect {
    pub min: [f32; 2],
    pub max: [f32; 2],
}

impl SelectionRect {
    fn is_valid(self) -> bool {
        self.min.into_iter().chain(self.max).all(f32::is_finite)
            && self.min[0] <= self.max[0]
            && self.min[1] <= self.max[1]
    }

    fn center(self) -> [f64; 2] {
        std::array::from_fn(|axis| f64::midpoint(self.min[axis].into(), self.max[axis].into()))
    }
}

/// Selection in focus order. The last ID is the anchor for the next Shift range.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OrderedSelection {
    ids: Vec<ParamId>,
}

impl OrderedSelection {
    /// Adds `id` to the end, moving it there if it was already selected.
    pub fn select(&mut self, id: ParamId) {
        self.remove(id);
        self.ids.push(id);
    }

    /// Extends selection from its last ID to `id` using the registered input bounds.
    ///
    /// `inputs` are in registration order, with one rectangle per input. Candidates
    /// touching the bounding rectangle of the two endpoints count as intersecting.
    /// Intersecting IDs move to the end in center projection order, with ties in
    /// registration order. The newly focused `id` always ends up last.
    /// Missing or invalid endpoint bounds skip the range and only move `id` to the
    /// end. Invalid candidate bounds (non-finite or reversed edges) are ignored.
    pub fn select_range(&mut self, inputs: &[(ParamId, SelectionRect)], id: ParamId) {
        let rect_for = |id| {
            inputs
                .iter()
                .find_map(|&(input, rect)| (input == id && rect.is_valid()).then_some(rect))
        };
        if let Some(start) = self.ids.last().copied().and_then(rect_for)
            && let Some(end) = rect_for(id)
        {
            for candidate in projected_range(inputs, start, end) {
                self.select(candidate);
            }
        }
        self.select(id);
    }

    /// Removes `id`, returning whether it was selected.
    pub fn remove(&mut self, id: ParamId) -> bool {
        let Some(index) = self.ids.iter().position(|&selected| selected == id) else {
            return false;
        };
        self.ids.remove(index);
        true
    }

    /// Clears all selected IDs.
    pub fn clear(&mut self) {
        self.ids.clear();
    }

    /// Returns every selected ID in order. Enumerate before filtering by kind or
    /// excluding the source to keep the original zero-based expression index.
    #[must_use]
    pub fn as_slice(&self) -> &[ParamId] {
        &self.ids
    }
}

fn projected_range(
    inputs: &[(ParamId, SelectionRect)],
    start: SelectionRect,
    end: SelectionRect,
) -> impl Iterator<Item = ParamId> {
    let min: [f32; 2] = std::array::from_fn(|axis| start.min[axis].min(end.min[axis]));
    let max: [f32; 2] = std::array::from_fn(|axis| start.max[axis].max(end.max[axis]));
    let [start_x, start_y] = start.center();
    let [end_x, end_y] = end.center();
    let (dx, dy) = (end_x - start_x, end_y - start_y);
    let mut ranked: Vec<_> = inputs
        .iter()
        .filter(|(_, rect)| {
            rect.is_valid()
                && (0..2).all(|axis| min[axis] <= rect.max[axis] && rect.min[axis] <= max[axis])
        })
        .map(|&(id, rect)| {
            let [x, y] = rect.center();
            let projection = (x - start_x) * dx + (y - start_y) * dy;
            (id, projection)
        })
        .collect();
    // Stable sort retains registration order, including ties at signed zero.
    ranked.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
    ranked.into_iter().map(|(id, _)| id)
}

#[cfg(test)]
mod tests {
    use super::{OrderedSelection, Selection, SelectionRect};
    use crate::ParamId;

    #[test]
    fn range_selection_is_inclusive() {
        let ids = [1, 2, 3, 4].map(ParamId::from_u64);
        let mut selection = Selection::default();
        selection.select_only(ids[1]);
        selection.select_range(&ids, ids[3]);
        assert!(!selection.contains(ids[0]));
        assert!(selection.contains(ids[1]));
        assert!(selection.contains(ids[2]));
        assert!(selection.contains(ids[3]));
    }

    #[test]
    fn ordered_selection_keeps_full_indices_when_filtering_targets() {
        let [source, other_kind, target] = [3, 1, 2].map(ParamId::from_u64);
        let mut selection = OrderedSelection::default();
        for id in [target, source, other_kind, target] {
            selection.select(id);
        }
        assert_eq!(selection.as_slice(), &[source, other_kind, target]);
        let targets: Vec<_> = selection
            .as_slice()
            .iter()
            .copied()
            .enumerate()
            .filter(|&(_, id)| id == target)
            .collect();
        assert_eq!(targets, [(2, target)]);
        assert!(selection.remove(other_kind));
        assert!(!selection.remove(other_kind));
        assert_eq!(selection.as_slice(), &[source, target]);
        selection.clear();
        assert!(selection.as_slice().is_empty());
    }

    #[test]
    fn screen_range_uses_intersection_and_directional_projection() {
        let [kept, start, end, first_tie, second_tie, edge, outside] =
            [9, 8, 7, 6, 5, 4, 3].map(ParamId::from_u64);
        let inputs = [
            (first_tie, rect([7.0, 2.0], [9.0, 4.0])),
            (outside, rect([11.0, 0.0], [13.0, 2.0])),
            (end, rect([8.0, 8.0], [10.0, 10.0])),
            (second_tie, rect([2.0, 7.0], [4.0, 9.0])),
            (edge, rect([10.0, 10.0], [12.0, 12.0])),
            (start, rect([0.0, 0.0], [2.0, 2.0])),
        ];
        let mut selection = OrderedSelection::default();
        for id in [kept, second_tie, start] {
            selection.select(id);
        }
        selection.select_range(&inputs, end);
        assert_eq!(
            selection.as_slice(),
            &[kept, start, first_tie, second_tie, edge, end]
        );
        selection.select_range(&inputs, start);
        assert_eq!(
            selection.as_slice(),
            &[kept, edge, end, first_tie, second_tie, start]
        );
    }

    #[test]
    fn screen_range_handles_coincident_centers_and_unusable_bounds() {
        let [start, end, tie, reversed, non_finite, missing] =
            [1, 2, 3, 4, 5, 6].map(ParamId::from_u64);
        let point = rect([1.0; 2], [1.0; 2]);
        let inputs = [
            (end, point),
            (tie, point),
            (reversed, rect([2.0, 0.0], [0.0, 2.0])),
            (non_finite, rect([f32::NEG_INFINITY, 0.0], [2.0, 2.0])),
            (start, point),
        ];
        let mut selection = OrderedSelection::default();
        selection.select_range(&inputs, start);
        assert_eq!(selection.as_slice(), &[start]);
        selection.select_range(&inputs, end);
        assert_eq!(selection.as_slice(), &[tie, start, end]);
        selection.select_range(&inputs, missing);
        assert_eq!(selection.as_slice(), &[tie, start, end, missing]);
        selection.select_range(&inputs, reversed);
        assert_eq!(selection.as_slice(), &[tie, start, end, missing, reversed]);
        selection.select_range(&inputs, tie);
        assert_eq!(selection.as_slice(), &[start, end, missing, reversed, tie]);
    }

    fn rect(min: [f32; 2], max: [f32; 2]) -> SelectionRect {
        SelectionRect { min, max }
    }
}
