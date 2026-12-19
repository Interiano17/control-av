use serde::{Deserialize, Serialize};
use specta::Type;
use tauri_specta::Event;

use crate::machine::runner::Snapshot;

/// Sent after every change, with the whole state.
#[derive(Clone, Debug, Serialize, Deserialize, Type, Event)]
pub struct SnapshotChanged(pub Snapshot);
