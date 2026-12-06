use tweeq_core::{
    EditEvent, EditOperation, EditSessionId, EditSessions, ParamId, ParamSnapshot, ParamValue,
};

pub(crate) trait EditValue: Clone + PartialEq {
    fn snapshot(self) -> ParamValue;
    fn operation(self) -> EditOperation;
}

impl EditValue for bool {
    fn snapshot(self) -> ParamValue {
        ParamValue::Boolean(self)
    }
    fn operation(self) -> EditOperation {
        EditOperation::SetBoolean(self)
    }
}

impl EditValue for String {
    fn snapshot(self) -> ParamValue {
        ParamValue::String(self)
    }
    fn operation(self) -> EditOperation {
        EditOperation::SetString(self)
    }
}

pub(crate) struct ValueEdit<T> {
    pub(crate) id: ParamId,
    sessions: EditSessions,
    active: Option<(EditSessionId, T)>,
}

impl<T: EditValue> ValueEdit<T> {
    pub(crate) fn new(id: ParamId) -> Self {
        Self {
            id,
            sessions: EditSessions::default(),
            active: None,
        }
    }

    pub(crate) fn begin(&mut self, value: T) -> bool {
        if self.active.is_some() {
            return false;
        }
        let session = self.sessions.begin(
            self.id,
            vec![ParamSnapshot {
                id: self.id,
                value: value.clone().snapshot(),
            }],
        );
        self.active = Some((session, value));
        true
    }

    pub(crate) fn preview(&mut self, value: T) {
        if let Some((session, previous)) = &mut self.active
            && *previous != value
        {
            *previous = value.clone();
            self.sessions.update(*session, value.operation());
        }
    }

    pub(crate) fn finish(&mut self, commit: bool) {
        if let Some((session, _)) = self.active.take() {
            self.sessions.finish(session, commit);
        }
    }

    pub(crate) fn apply(&mut self, before: T, value: T) {
        if before != value && self.begin(before) {
            self.preview(value);
            self.finish(true);
        }
    }

    pub(crate) fn drain(&mut self) -> impl Iterator<Item = EditEvent> + '_ {
        self.sessions.drain()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn previews_deduplicate_and_a_cancel_has_one_terminal_event() {
        let mut edit = ValueEdit::<String>::new(ParamId::from_static("string"));
        assert!(edit.begin("Baby salmon".into()));
        edit.preview("Trout".into());
        edit.preview("Trout".into());
        edit.finish(false);
        edit.finish(true);
        let events = edit.drain().collect::<Vec<_>>();
        assert!(
            matches!(&events[..], [EditEvent::Begin { .. }, EditEvent::Update { operation: EditOperation::SetString(value), .. }, EditEvent::Cancel { .. }] if value == "Trout")
        );
        assert!(
            events
                .iter()
                .all(|event| event.session() == events[0].session())
        );
    }
}
