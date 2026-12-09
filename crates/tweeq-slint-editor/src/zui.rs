use tweeq_core::ViewTransform;

/// Input boundary for a ZUI embedded in a host window. Feed it raw contacts
/// before forwarding them to Slint 1.18's single-touch-to-pointer adapter.
#[derive(Debug, Default)]
pub struct ZuiTouchGate {
    contacts: Vec<u64>,
    owned: bool,
    blocked: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZuiTouchEffect {
    Ignore,
    /// Enable the viewport's pointer shield and dispatch `PointerExited`.
    BlockChildren,
    /// Unblock only after the backend processes the final contact.
    ClearChildren,
    /// Cancel a single contact's pointer grab before forwarding the cancellation.
    CancelPointer,
}

impl ZuiTouchGate {
    pub fn start(&mut self, id: u64, starts_in_view: bool) -> ZuiTouchEffect {
        if self.contacts.contains(&id) {
            return ZuiTouchEffect::Ignore;
        }
        if self.contacts.is_empty() {
            self.owned = starts_in_view;
        }
        self.contacts.push(id);
        if self.owned && self.contacts.len() == 2 && !self.blocked {
            self.blocked = true;
            ZuiTouchEffect::BlockChildren
        } else {
            ZuiTouchEffect::Ignore
        }
    }

    pub fn end(&mut self, id: u64, cancelled: bool) -> ZuiTouchEffect {
        let Some(index) = self.contacts.iter().position(|contact| *contact == id) else {
            return ZuiTouchEffect::Ignore;
        };
        self.contacts.swap_remove(index);
        if !self.contacts.is_empty() {
            return ZuiTouchEffect::Ignore;
        }
        let owned = std::mem::take(&mut self.owned);
        if std::mem::take(&mut self.blocked) {
            ZuiTouchEffect::ClearChildren
        } else if owned && cancelled {
            ZuiTouchEffect::CancelPointer
        } else {
            ZuiTouchEffect::Ignore
        }
    }

    #[must_use]
    pub const fn blocked(&self) -> bool {
        self.blocked
    }
}

/// Pans in screen pixels while keeping the world point under the anchor fixed
/// during a zoom. A pan can also move that anchor (e.g. a moving touch midpoint).
#[must_use]
pub fn zui_motion(
    view: ViewTransform,
    anchor: [f64; 2],
    pan: [f64; 2],
    factor: f64,
) -> ViewTransform {
    if !view.scale.is_finite()
        || view.scale <= 0.0
        || !factor.is_finite()
        || factor <= 0.0
        || view
            .offset
            .into_iter()
            .chain(anchor)
            .chain(pan)
            .any(|x| !x.is_finite())
    {
        return view;
    }
    let scale = (view.scale * factor).clamp(0.05, 32.0);
    let world = view.screen_to_world(anchor);
    let offset = std::array::from_fn(|i| world[i] - (anchor[i] + pan[i]) / scale);
    if offset.into_iter().all(f64::is_finite) {
        ViewTransform { offset, scale }
    } else {
        view
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_first_contacts_view_owns_the_sequence() {
        let mut gate = ZuiTouchGate::default();
        assert_eq!(gate.start(1, false), ZuiTouchEffect::Ignore);
        assert_eq!(gate.start(2, true), ZuiTouchEffect::Ignore);
        assert_eq!(gate.end(1, false), ZuiTouchEffect::Ignore);
        assert_eq!(gate.end(2, true), ZuiTouchEffect::Ignore);
        assert_eq!(gate.start(1, true), ZuiTouchEffect::Ignore);
        assert_eq!(gate.end(1, true), ZuiTouchEffect::CancelPointer);
    }

    #[test]
    fn either_lift_order_keeps_children_blocked_until_the_last_contact() {
        for order in [[1, 2], [2, 1]] {
            let mut gate = ZuiTouchGate::default();
            assert_eq!(gate.start(1, true), ZuiTouchEffect::Ignore);
            assert_eq!(gate.start(1, true), ZuiTouchEffect::Ignore);
            assert_eq!(gate.start(2, true), ZuiTouchEffect::BlockChildren);
            assert_eq!(gate.end(order[0], false), ZuiTouchEffect::Ignore);
            assert!(gate.blocked());
            assert_eq!(gate.end(order[1], true), ZuiTouchEffect::ClearChildren);
            assert!(!gate.blocked());
            assert_eq!(gate.start(1, true), ZuiTouchEffect::Ignore);
            assert_eq!(gate.end(1, false), ZuiTouchEffect::Ignore);
        }
    }

    #[test]
    fn the_same_world_point_stays_under_a_fixed_or_moving_anchor() {
        let view = ViewTransform {
            offset: [13.0, -27.0],
            scale: 2.0,
        };
        let anchor = [64.0, 96.0];
        let fixed = view.screen_to_world(anchor);
        let zoomed = zui_motion(view, anchor, [0.0, 0.0], 2.0);
        assert_eq!(
            zoomed.world_to_screen(fixed).map(f64::to_bits),
            anchor.map(f64::to_bits)
        );
        let moved = zui_motion(view, anchor, [16.0, -32.0], 0.5);
        assert_eq!(
            moved.world_to_screen(fixed).map(f64::to_bits),
            [80.0, 64.0].map(f64::to_bits)
        );
    }

    #[test]
    fn clamped_zoom_keeps_its_anchor_and_invalid_motion_is_ignored() {
        let view = ViewTransform {
            offset: [1.0, 2.0],
            scale: 1.0,
        };
        let anchor = [64.0, 128.0];
        let zoomed = zui_motion(view, anchor, [0.0, 0.0], 1024.0);
        assert_eq!(zoomed.scale.to_bits(), 32.0_f64.to_bits());
        assert_eq!(
            zoomed
                .world_to_screen(view.screen_to_world(anchor))
                .map(f64::to_bits),
            anchor.map(f64::to_bits)
        );
        assert_eq!(zui_motion(view, anchor, [0.0, 0.0], f64::NAN), view);
    }
}
