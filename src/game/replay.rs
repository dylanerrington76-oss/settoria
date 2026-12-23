//! Replays: a record of everything that happened in a game, kept while it is played and downloaded once it is over.
//!
//! Nothing here re-runs the rules. After every change (`Game::apply_at` and `Game::tick`) the recorder takes a
//! **snapshot** (what every seat is sent, without the board, the log and the countdown, plus every seat's own cards) and
//! writes down how it differs from the one before, with the new log events. Dice, steals, lava and timeouts need no
//! special care: what they did is what is written. The reader (web/src/replay.ts) applies the differences in order.
//!
//! The file (see "Replay files" in docs/Protocol.md):
//!
//! ```text
//! "STRP"  version(u8)  gzip( header_len  header_json  initial_snapshot  opening_frame  frame* )
//! frame = ms_since_previous  op_count (path value)*  event_count value*
//! ```
//!
//! The opening frame carries the log lines of the game being set up. It belongs to the first moment, so the header's
//! `frames` counts only those after it.
//!
//! All integers are unsigned LEB128 varints. A `value` is a tag byte and what follows it; strings and paths are written
//! out in full the first time and by number after that.

use super::{Game, Phase, PrivateView, PublicView};
use crate::patch;
use crate::types::{PerPlayer, PlayerId};
use flate2::write::GzEncoder;
use flate2::Compression;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{self, Write};
use std::time::Instant;

/// The first bytes of a replay file.
pub const REPLAY_MAGIC: &[u8; 4] = b"STRP";
/// The version of the file format. It changes when the *encoding* does, not when the rules or the view do.
pub const REPLAY_VERSION: u8 = 1;
/// The most a game's record may take, before compression. Without a limit a player could fill the server's memory by
/// offering and withdrawing trades for ever. A game that reaches it is recorded up to there and marked `truncated`.
/// (web/src/replay.ts accepts files up to four times this once decompressed.)
pub const MAX_REPLAY_BYTES: usize = 4 * 1024 * 1024;

// The tags of an encoded value. web/src/replay.ts reads the same ones.
const NULL: u8 = 0;
const FALSE: u8 = 1;
const TRUE: u8 = 2;
const INT: u8 = 3;
const FLOAT: u8 = 4;
const STRING: u8 = 5;
const ARRAY: u8 = 6;
const OBJECT: u8 = 7;
/// Only as an op's value: the key at the path is removed.
const REMOVED: u8 = 8;

/// Everything a replay screen shows that can change during a game. It is built from the types the clients are sent, so a
/// field added to the view is recorded without anything here changing.
#[derive(Serialize)]
struct Snapshot<'a> {
    #[serde(flatten)]
    public: PublicView<'a>,
    /// Every seat's hand, cards and true points, by seat.
    seats: Vec<PrivateView>,
}

/// The bytes written so far, and the strings and paths that have a number.
#[derive(Clone, Default)]
struct Writer {
    out: Vec<u8>,
    strings: HashMap<String, u64>,
    paths: HashMap<String, u64>,
}

impl Writer {
    fn uint(&mut self, mut v: u64) {
        while v >= 0x80 {
            self.out.push(v as u8 | 0x80);
            v >>= 7;
        }
        self.out.push(v as u8);
    }

    /// A string by its number. A number one past the last one given out is followed by the string itself.
    fn string(&mut self, s: &str) {
        if let Some(&id) = self.strings.get(s) {
            return self.uint(id);
        }
        let id = self.strings.len() as u64;
        self.strings.insert(s.to_string(), id);
        self.uint(id);
        self.uint(s.len() as u64);
        self.out.extend_from_slice(s.as_bytes());
    }

    /// The path of an op (as `patch::diff` writes it), by its number, like a string. A new one is followed by how many
    /// steps it has and the steps: `0 string` for a key, `1 index` for an entry of an array.
    fn path(&mut self, path: &Value) {
        let name = path.to_string();
        if let Some(&id) = self.paths.get(&name) {
            return self.uint(id);
        }
        let id = self.paths.len() as u64;
        self.paths.insert(name, id);
        self.uint(id);
        let steps = path.as_array().map(Vec::as_slice).unwrap_or_default();
        self.uint(steps.len() as u64);
        for step in steps {
            match step.as_str() {
                Some(key) => {
                    self.uint(0);
                    self.string(key);
                }
                None => {
                    self.uint(1);
                    self.uint(step.as_u64().unwrap_or_default());
                }
            }
        }
    }

    fn value(&mut self, v: &Value) {
        match v {
            Value::Null => self.out.push(NULL),
            Value::Bool(false) => self.out.push(FALSE),
            Value::Bool(true) => self.out.push(TRUE),
            Value::Number(n) => match n.as_i64() {
                Some(i) => {
                    self.out.push(INT);
                    // zigzag, so that small negative numbers stay small
                    self.uint(((i << 1) ^ (i >> 63)) as u64);
                }
                None => {
                    self.out.push(FLOAT);
                    self.out.extend_from_slice(&n.as_f64().unwrap_or_default().to_le_bytes());
                }
            },
            Value::String(s) => {
                self.out.push(STRING);
                self.string(s);
            }
            Value::Array(items) => {
                self.out.push(ARRAY);
                self.uint(items.len() as u64);
                items.iter().for_each(|item| self.value(item));
            }
            Value::Object(fields) => {
                self.out.push(OBJECT);
                self.uint(fields.len() as u64);
                for (key, item) in fields {
                    self.string(key);
                    self.value(item);
                }
            }
        }
    }
}

/// What a game keeps of its own past.
#[derive(Clone)]
pub(super) struct Recorder {
    /// The snapshot as it was last written, which the next is compared with.
    last: Value,
    /// When that was.
    at: Instant,
    /// How many log events (counted from the start of the game) have been written.
    logged: usize,
    writer: Writer,
    frames: u64,
    /// The record reached `limit` and stops short of the end of the game.
    truncated: bool,
    limit: usize,
}

impl Game {
    fn snapshot(&self) -> Value {
        // (Who is connected is not part of the game, so it is left out of the record: everyone is shown as there.)
        let connected = PerPlayer::from_fn(self.n, |_| true);
        let mut public = self.public_view(&connected, &self.longest_roads());
        public.board = None;
        public.log = &[];
        let seats = PlayerId::range(self.n).map(|p| self.private_view(p)).collect();
        let mut value = serde_json::to_value(Snapshot { public, seats }).expect("a view is plain data");
        if let Some(fields) = value.as_object_mut() {
            // The log is written event by event, and a countdown means nothing in a replay.
            for skipped in ["log", "log_start", "timer"] {
                fields.remove(skipped);
            }
        }
        value
    }

    /// Write down the game as it stands, as the start of its record.
    pub(super) fn start_recording(&mut self, now: Instant) {
        let first = self.snapshot();
        let mut writer = Writer::default();
        writer.value(&first);
        // The events logged while the game was set up belong to the first moment.
        let mut recorder = Recorder { last: first, at: now, logged: 0, writer, frames: 0, truncated: false, limit: MAX_REPLAY_BYTES };
        self.write_frame(&mut recorder, now);
        recorder.frames = 0;
        self.recorder = Some(Box::new(recorder));
        // The snapshot had the road lengths worked out and kept. A new game is handed over without them, as before.
        self.invalidate_road_lens();
    }

    /// Add a frame for whatever has changed since the last one, if anything has.
    pub(super) fn record(&mut self, now: Instant) {
        let Some(mut recorder) = self.recorder.take() else { return };
        self.write_frame(&mut recorder, now);
        self.recorder = Some(recorder);
    }

    fn write_frame(&self, rec: &mut Recorder, now: Instant) {
        if rec.truncated {
            return;
        }
        let next = self.snapshot();
        let mut ops = Vec::new();
        patch::diff(&rec.last, &next, &mut ops);
        let from = rec.logged.clamp(self.log_dropped, self.log_dropped + self.log.len());
        let events = &self.log[from - self.log_dropped..];
        if ops.is_empty() && events.is_empty() {
            return;
        }
        let start = rec.writer.out.len();
        rec.writer.uint(u64::try_from(now.saturating_duration_since(rec.at).as_millis()).unwrap_or(u64::MAX));
        rec.writer.uint(ops.len() as u64);
        for op in &ops {
            rec.writer.path(&op[0]);
            match op.get(1) {
                Some(value) => rec.writer.value(value),
                None => rec.writer.out.push(REMOVED),
            }
        }
        rec.writer.uint(events.len() as u64);
        for event in events {
            rec.writer.value(&serde_json::to_value(event).expect("a log event is plain data"));
        }
        if rec.writer.out.len() > rec.limit {
            // Drop the frame that didn't fit and record nothing more (so the numbers it gave out don't matter).
            rec.writer.out.truncate(start);
            rec.truncated = true;
            return;
        }
        rec.last = next;
        rec.at = now;
        rec.logged = self.log_dropped + self.log.len();
        rec.frames += 1;
    }

    /// The replay of this game, ready for `pack_replay`, or `None` while it is still being played: it shows every hand
    /// and what is under the mist.
    pub fn replay(&self) -> Option<Vec<u8>> {
        if self.phase != Phase::GameOver {
            return None;
        }
        self.replay_so_far()
    }

    /// `replay` whatever the phase.
    pub(super) fn replay_so_far(&self) -> Option<Vec<u8>> {
        let rec = self.recorder.as_deref()?;
        let header = json!({
            "board": &self.board,
            "map_name": &self.map_def.name,
            "frames": rec.frames,
            "truncated": rec.truncated,
        })
        .to_string();
        let mut raw = Writer::default();
        raw.uint(header.len() as u64);
        raw.out.extend_from_slice(header.as_bytes());
        raw.out.extend_from_slice(&rec.writer.out);
        Some(raw.out)
    }

    /// Lower the limit on the record, so a test can reach it.
    #[cfg(test)]
    pub(super) fn limit_replay_for_test(&mut self, spare: usize) {
        if let Some(rec) = self.recorder.as_mut() {
            rec.limit = rec.writer.out.len() + spare;
        }
    }
}

/// The file: the magic, the version and the record, compressed. Not a method of `Game`, so that the server can do it
/// without holding the room's lock.
pub fn pack_replay(raw: &[u8]) -> io::Result<Vec<u8>> {
    let mut file = REPLAY_MAGIC.to_vec();
    file.push(REPLAY_VERSION);
    let mut gzip = GzEncoder::new(file, Compression::best());
    gzip.write_all(raw)?;
    gzip.finish()
}
