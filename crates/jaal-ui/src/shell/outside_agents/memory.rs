//! The memory and history an outside agent may ask for.

use serde_json::Value;

use super::*;

const HISTORY_OFF: &str = "The user hasn't let your pairing read History and Rewind. \
     Ask the user for the address instead";

/// Answers a read of memory or history. jaal keeps no memory yet, and no
/// pairing has the history grant until jaal has a switch for it.
pub(super) fn answer(request: &Request) -> Result<Value, &'static str> {
    match request {
        Request::MemorySearch { .. } => {
            Ok(json!({"results":[], "note":"jaal has no memory for agents yet"}))
        }
        Request::MemoryRead { .. } => Err("jaal has no memory for agents yet"),
        _ => Err(HISTORY_OFF),
    }
}
