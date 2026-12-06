use tweeq_core::{EditSessionId, ParamId};

/// Whole-value previews for controls whose values need an exact, typed payload.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ExactEditEvent<T> {
    Begin {
        session: EditSessionId,
        source: ParamId,
        before: T,
    },
    Preview {
        session: EditSessionId,
        value: T,
    },
    Commit {
        session: EditSessionId,
    },
    Cancel {
        session: EditSessionId,
    },
}

struct Active<T> {
    session: EditSessionId,
    before: T,
    current: T,
}

pub(crate) struct ExactEdit<T> {
    source: ParamId,
    next: u64,
    active: Option<Active<T>>,
}

impl<T: Copy + PartialEq> ExactEdit<T> {
    pub(crate) fn new(source: ParamId) -> Self {
        Self {
            source,
            next: 1,
            active: None,
        }
    }

    pub(crate) fn begin(&mut self, before: T) -> Option<ExactEditEvent<T>> {
        if self.active.is_some() {
            return None;
        }
        let session = EditSessionId::from_u64(self.next);
        self.next = self.next.wrapping_add(1).max(1);
        self.active = Some(Active {
            session,
            before,
            current: before,
        });
        Some(ExactEditEvent::Begin {
            session,
            source: self.source,
            before,
        })
    }

    pub(crate) fn current(&self) -> Option<T> {
        self.active.as_ref().map(|edit| edit.current)
    }

    pub(crate) fn before(&self) -> Option<T> {
        self.active.as_ref().map(|edit| edit.before)
    }

    pub(crate) fn preview(&mut self, value: T) -> Option<ExactEditEvent<T>> {
        let edit = self.active.as_mut()?;
        if edit.current == value {
            return None;
        }
        edit.current = value;
        Some(ExactEditEvent::Preview {
            session: edit.session,
            value,
        })
    }

    pub(crate) fn finish(&mut self, commit: bool) -> Option<ExactEditEvent<T>> {
        let session = self.active.take()?.session;
        Some(if commit {
            ExactEditEvent::Commit { session }
        } else {
            ExactEditEvent::Cancel { session }
        })
    }
}
