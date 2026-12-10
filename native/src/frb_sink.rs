//! Delivers engine events to a Dart stream. Kept out of `api/` so the
//! bridge generator does not expose it to Dart.

use crate::api::types::EngineEvent;
use crate::engine::{self, EventSink};
use crate::frb_generated::StreamSink;

pub(crate) struct DartSink(pub StreamSink<EngineEvent>);

impl EventSink for DartSink {
    fn send(&self, event: engine::EngineEvent) -> bool {
        self.0.add(event.into()).is_ok()
    }
}
