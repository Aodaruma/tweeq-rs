use std::time::{Duration, Instant};

use gpui::{Global, Modifiers, Pixels, Point, Window, point, px};

/// Host-owned, opt-in relative input. Install this as a GPUI global; the factory
/// can accept or decline each window and gesture independently. Only accept
/// when the native press and subsequent samples can be associated with the
/// same pointer; return `None` when its source is ambiguous.
///
/// A host that keeps editors and their models alive after the window closes
/// must subscribe to edit events with `Context::subscribe`, rather than
/// `subscribe_in`, to receive the final cancellation without a window.
pub struct RelativeMotionProvider(Box<StartSession>);
type StartSession = dyn Fn(&Window) -> Option<Box<dyn RelativeMotionSession>>;

impl Global for RelativeMotionProvider {}

impl RelativeMotionProvider {
    pub fn new(
        start: impl Fn(&Window) -> Option<Box<dyn RelativeMotionSession>> + 'static,
    ) -> Self {
        Self(Box::new(start))
    }

    pub(crate) fn start(&self, window: &Window) -> Option<Box<dyn RelativeMotionSession>> {
        (self.0)(window)
    }
}

/// The gesture owns this stream. Drop must stop delivery and release any
/// resources the host acquired for this stream. Input is drained on the UI thread.
pub trait RelativeMotionSession {
    /// Return only new samples, in delivery order, and the stream's current status.
    fn drain(&mut self) -> RelativeMotionBatch;
}

#[derive(Clone, Copy, Default)]
pub struct RelativeKeys(u32);

impl RelativeKeys {
    /// Pass the uppercase ASCII letters held at the time of the sample.
    pub fn from_held(letters: impl IntoIterator<Item = u8>) -> Self {
        Self(
            letters
                .into_iter()
                .filter(|letter| letter.is_ascii_uppercase())
                .fold(0, |bits, letter| bits | (1 << (letter - b'A'))),
        )
    }

    fn held(self, letter: u8) -> bool {
        letter.is_ascii_uppercase() && self.0 & (1 << (letter - b'A')) != 0
    }
}

#[derive(Clone, Copy)]
pub struct RelativeMotion {
    /// The host converts to the window's logical pixels before delivery.
    pub delta: Point<Pixels>,
    pub modifiers: Modifiers,
    pub keys: RelativeKeys,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum RelativeMotionStatus {
    #[default]
    Active,
    /// A normal end. Drain the tail, but leave commit/cancel to the native mouse-up.
    Released,
    /// Input is unavailable. Fall back to the normal pointer only if no
    /// relative samples were applied; otherwise cancel without a commit.
    Unavailable,
    /// Input was lost or the gesture was invalidated. Discard pending samples
    /// and cancel the edit, even if a normal mouse-up follows immediately.
    Cancelled,
}

#[derive(Default)]
pub struct RelativeMotionBatch {
    pub samples: Vec<RelativeMotion>,
    pub status: RelativeMotionStatus,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct DragKeys(Option<RelativeKeys>);

impl DragKeys {
    pub(crate) fn held(self, letter: u8) -> bool {
        self.0
            .map_or_else(|| crate::angle::key_held(letter), |keys| keys.held(letter))
    }
}

#[derive(Clone, Copy)]
pub(crate) struct DragSample {
    pub(crate) position: Point<Pixels>,
    pub(crate) modifiers: Modifiers,
    pub(crate) keys: DragKeys,
}

impl DragSample {
    pub(crate) fn pointer(position: Point<Pixels>, modifiers: Modifiers) -> Self {
        Self {
            position,
            modifiers,
            keys: DragKeys::default(),
        }
    }
}

const PROBE: Duration = Duration::from_millis(48);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source {
    Probe,
    Relative,
    Pointer,
    Cancelled,
}

struct Route {
    source: Source,
    virtual_position: Point<Pixels>,
    pointer: DragSample,
    first_pointer_motion: Option<Instant>,
}

impl Route {
    fn new(origin: Point<Pixels>) -> Self {
        Self {
            source: Source::Probe,
            virtual_position: origin,
            pointer: DragSample::pointer(origin, Modifiers::default()),
            first_pointer_motion: None,
        }
    }

    fn samples(
        &mut self,
        pointer: Option<DragSample>,
        batch: RelativeMotionBatch,
        now: Instant,
        final_sample: bool,
    ) -> Vec<DragSample> {
        let unavailable = batch.status == RelativeMotionStatus::Unavailable;
        if batch.status == RelativeMotionStatus::Cancelled
            || unavailable && self.source == Source::Relative
        {
            // Once raw input was applied there is no reliable coordinate at
            // which to resume without duplicating or skipping movement.
            self.source = Source::Cancelled;
        }
        let mut output = Vec::new();
        let pointer_moved = pointer.is_some_and(|sample| {
            let moved = sample.position != self.pointer.position;
            self.pointer = sample;
            if moved {
                self.first_pointer_motion.get_or_insert(now);
            }
            moved
        });
        match self.source {
            Source::Cancelled => return output,
            Source::Pointer => return pointer.into_iter().collect(),
            Source::Probe | Source::Relative => {}
        }
        for motion in batch.samples.into_iter().filter(|_| !unavailable) {
            if !f32::from(motion.delta.x).is_finite() || !f32::from(motion.delta.y).is_finite() {
                self.source = Source::Cancelled;
                return Vec::new();
            }
            if motion.delta == point(px(0.), px(0.)) {
                continue;
            }
            let position = self.virtual_position + motion.delta;
            if !f32::from(position.x).is_finite() || !f32::from(position.y).is_finite() {
                self.source = Source::Cancelled;
                return Vec::new();
            }
            self.source = Source::Relative;
            self.first_pointer_motion = None;
            self.virtual_position = position;
            output.push(DragSample {
                position,
                modifiers: motion.modifiers,
                keys: DragKeys(Some(motion.keys)),
            });
        }
        let overdue = self
            .first_pointer_motion
            .is_some_and(|first| now.duration_since(first) >= PROBE);
        if self.source == Source::Probe && (unavailable || final_sample || overdue) {
            // No raw movement was used, so the ordinary displacement from press is safe.
            self.source = Source::Pointer;
            if self.virtual_position != self.pointer.position {
                self.virtual_position = self.pointer.position;
                output.push(self.pointer);
            }
        } else if self.source == Source::Relative
            && batch.status == RelativeMotionStatus::Active
            && overdue
            && pointer_moved
        {
            // A lone legacy event can be the companion of the last raw packet.
            // Only continuing coordinate movement implies a stalled raw stream.
            self.source = Source::Cancelled;
        }
        output
    }
}

pub(crate) struct MotionDriver {
    session: Option<Box<dyn RelativeMotionSession>>,
    route: Route,
}

impl MotionDriver {
    pub(crate) fn new(session: Box<dyn RelativeMotionSession>, origin: Point<Pixels>) -> Self {
        Self {
            session: Some(session),
            route: Route::new(origin),
        }
    }

    pub(crate) fn sample(
        &mut self,
        pointer: Option<DragSample>,
        final_sample: bool,
    ) -> Vec<DragSample> {
        let batch = self
            .session
            .as_mut()
            .map_or_else(RelativeMotionBatch::default, |session| session.drain());
        let samples = self
            .route
            .samples(pointer, batch, Instant::now(), final_sample);
        if matches!(self.route.source, Source::Pointer | Source::Cancelled) {
            self.stop();
        }
        samples
    }

    pub(crate) fn cancelled(&self) -> bool {
        self.route.source == Source::Cancelled
    }

    pub(crate) fn stop(&mut self) {
        self.session = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::Cell, rc::Rc};

    fn position(x: f32) -> Point<Pixels> {
        point(px(x), px(0.))
    }
    fn pointer(x: f32) -> Option<DragSample> {
        Some(DragSample::pointer(position(x), Modifiers::default()))
    }
    fn batch(dx: f32, status: RelativeMotionStatus) -> RelativeMotionBatch {
        RelativeMotionBatch {
            samples: vec![RelativeMotion {
                delta: position(dx),
                modifiers: Modifiers::default(),
                keys: RelativeKeys::from_held(*b"Q"),
            }],
            status,
        }
    }

    #[test]
    fn one_source_even_at_a_stationary_edge_and_at_release() {
        let start = Instant::now();
        let mut route = Route::new(position(90.));
        assert!(
            route
                .samples(pointer(94.), RelativeMotionBatch::default(), start, false)
                .is_empty()
        );
        let drag = route.samples(
            pointer(100.),
            batch(10., RelativeMotionStatus::Active),
            start,
            false,
        );
        assert_eq!(drag[0].position, position(100.));
        assert!(drag[0].keys.held(b'Q'));
        let edge = route.samples(None, batch(20., RelativeMotionStatus::Active), start, false);
        assert_eq!(edge[0].position, position(120.));
        let up = route.samples(
            pointer(100.),
            batch(3., RelativeMotionStatus::Released),
            start,
            true,
        );
        assert_eq!(up[0].position, position(123.));
        assert!(
            route
                .samples(pointer(100.), RelativeMotionBatch::default(), start, true)
                .is_empty()
        );
    }

    #[test]
    fn no_stream_delivery_times_out_or_falls_back_on_quick_release() {
        let start = Instant::now();
        for (end, elapsed) in [(false, PROBE), (true, Duration::ZERO)] {
            let mut route = Route::new(position(30.));
            assert!(
                route
                    .samples(pointer(45.), RelativeMotionBatch::default(), start, false)
                    .is_empty()
            );
            let result = route.samples(None, RelativeMotionBatch::default(), start + elapsed, end);
            assert_eq!(result[0].position, position(45.));
            assert_eq!(route.source, Source::Pointer);
        }
    }

    #[test]
    fn stream_failure_after_raw_preview_cancels_and_ignores_later_pointer_motion() {
        let now = Instant::now();
        let mut route = Route::new(position(10.));
        let raw = route.samples(
            pointer(20.),
            batch(30., RelativeMotionStatus::Active),
            now,
            false,
        );
        assert_eq!(raw[0].position, position(40.));
        assert!(
            route
                .samples(
                    None,
                    batch(0., RelativeMotionStatus::Unavailable),
                    now,
                    false
                )
                .is_empty()
        );
        assert!(
            route
                .samples(pointer(25.), RelativeMotionBatch::default(), now, false)
                .is_empty()
        );
        let next = route.samples(pointer(30.), RelativeMotionBatch::default(), now, true);
        assert!(next.is_empty());
        assert_eq!(route.source, Source::Cancelled);
    }

    #[test]
    fn an_idle_legacy_echo_does_not_end_raw_input_but_continuing_motion_does() {
        let start = Instant::now();
        let mut route = Route::new(position(10.));
        route.samples(None, batch(10., RelativeMotionStatus::Active), start, false);
        route.samples(pointer(20.), RelativeMotionBatch::default(), start, false);
        let later = start + PROBE;
        assert!(
            route
                .samples(None, RelativeMotionBatch::default(), later, false)
                .is_empty()
        );
        assert_eq!(route.source, Source::Relative);
        assert!(
            route
                .samples(pointer(25.), RelativeMotionBatch::default(), later, false)
                .is_empty()
        );
        assert_eq!(route.source, Source::Cancelled);
    }

    #[test]
    fn a_failed_or_cancelled_stream_is_dropped_once() {
        struct Stream {
            drops: Rc<Cell<usize>>,
            status: RelativeMotionStatus,
        }
        impl RelativeMotionSession for Stream {
            fn drain(&mut self) -> RelativeMotionBatch {
                RelativeMotionBatch {
                    status: self.status,
                    ..Default::default()
                }
            }
        }
        impl Drop for Stream {
            fn drop(&mut self) {
                self.drops.set(self.drops.get() + 1);
            }
        }
        for status in [
            RelativeMotionStatus::Unavailable,
            RelativeMotionStatus::Active,
            RelativeMotionStatus::Cancelled,
        ] {
            let drops = Rc::new(Cell::new(0));
            let mut driver = MotionDriver::new(
                Box::new(Stream {
                    drops: drops.clone(),
                    status,
                }),
                position(0.),
            );
            if status == RelativeMotionStatus::Unavailable {
                let fallback = driver.sample(pointer(10.), false);
                assert_eq!(fallback[0].position, position(10.));
                assert_eq!(drops.get(), 1);
            }
            driver.stop();
            driver.stop();
            drop(driver);
            assert_eq!(drops.get(), 1);
        }
    }

    #[test]
    fn data_loss_at_mouse_up_cancels_instead_of_committing_a_partial_preview() {
        use crate::{EditEvent, ParamId, value_edit::ValueEdit};

        let now = Instant::now();
        let mut route = Route::new(position(99.));
        let mut edit = ValueEdit::new(ParamId::from_static("drag"));
        edit.begin("start".to_owned());
        let preview = route.samples(
            pointer(100.),
            batch(20., RelativeMotionStatus::Active),
            now,
            false,
        );
        edit.preview(f32::from(preview[0].position.x).to_string());
        assert!(
            route
                .samples(
                    pointer(100.),
                    batch(5., RelativeMotionStatus::Cancelled),
                    now,
                    true
                )
                .is_empty()
        );
        assert!(
            route
                .samples(
                    pointer(100.),
                    batch(5., RelativeMotionStatus::Released),
                    now,
                    true
                )
                .is_empty()
        );
        edit.finish(route.source != Source::Cancelled);
        assert!(matches!(
            edit.drain().collect::<Vec<_>>().as_slice(),
            [
                EditEvent::Begin { .. },
                EditEvent::Update { .. },
                EditEvent::Cancel { .. },
            ]
        ));
    }
}
