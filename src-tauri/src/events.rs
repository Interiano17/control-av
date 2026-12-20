use serde::{Deserialize, Serialize};
use specta::Type;
use tauri_specta::Event;

use crate::machine::runner::Snapshot;

/// Sent after every change, with the whole state.
#[derive(Clone, Debug, Serialize, Deserialize, Type, Event)]
pub struct SnapshotChanged(pub Snapshot);

/// A shortcut that could not be used, with the same message its button would give.
#[derive(Clone, Debug, Serialize, Deserialize, Type, Event)]
pub struct ShortcutRejected(pub String);
