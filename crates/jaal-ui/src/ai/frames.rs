//! What jaal-ai sends over its pipe: one JSON object per line.

use serde_json::Value;
use std::io;

/// A frame can carry a whole screenshot, up to 4 MiB of base64 from the
/// engine. The CLI's own reply limit is the same.
const LIMIT: usize = 16 * 1024 * 1024;

#[derive(Default)]
pub(super) struct Frames {
    pending: Vec<u8>,
    /// How much of `pending` is known to hold no line end. A screenshot comes
    /// in over a thousand reads, and each would search all of it again.
    searched: usize,
}

impl Frames {
    pub fn push(&mut self, bytes: &[u8]) {
        self.pending.extend_from_slice(bytes);
    }

    /// The next whole frame, or None until the rest of it arrives.
    pub fn next(&mut self) -> io::Result<Option<Value>> {
        let Some(end) = self.pending[self.searched..]
            .iter()
            .position(|byte| *byte == b'\n')
        else {
            self.searched = self.pending.len();
            if self.pending.len() > LIMIT {
                return Err(io::Error::other("jaal AI frame exceeds its size limit"));
            }
            return Ok(None);
        };
        let end = self.searched + end;
        self.searched = 0;
        let value: Value = serde_json::from_slice(&self.pending[..end])?;
        self.pending.drain(..=end);
        if value["version"] != 1 {
            return Err(io::Error::other("jaal AI protocol version mismatch"));
        }
        Ok(Some(value))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Feeds `bytes` as the pipe does and returns every frame that came out.
    fn read(bytes: &[u8]) -> io::Result<Vec<Value>> {
        let mut frames = Frames::default();
        let mut found = Vec::new();
        for chunk in bytes.chunks(4096) {
            frames.push(chunk);
            while let Some(frame) = frames.next()? {
                found.push(frame);
            }
        }
        Ok(found)
    }

    #[test]
    fn the_largest_screenshot_arrives_and_the_next_frame_follows() {
        let picture = "A".repeat(4 * 1024 * 1024);
        let shot = json!({ "version": 1, "kind": "outside-result", "value": picture });
        let next = json!({ "version": 1, "kind": "browser-end" });
        let found = read(format!("{shot}\n{next}\n").as_bytes()).expect("a screenshot fits");
        assert_eq!(found, [shot, next]);
    }

    #[test]
    fn a_frame_that_never_ends_is_refused() {
        assert!(read(&vec![b'A'; LIMIT + 4096]).is_err());
    }
}
