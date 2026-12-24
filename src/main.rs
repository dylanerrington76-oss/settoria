mod board;
mod board_wire;
mod bot;
mod builtin;
mod game;
mod log_event;
mod map_def;
mod map_files;
mod map_loader;
mod maps;
mod patch;
mod rooms;
mod terrain;
mod types;
mod validate;

use axum::{
    body::Bytes,
    extract::{
        rejection::BytesRejection,
        ws::{Message, WebSocket, WebSocketUpgrade},
        DefaultBodyLimit, Query, State,
    },
    http::{header, HeaderMap, HeaderValue, StatusCode},
    middleware,
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use futures_util::{SinkExt, StreamExt};
use game::{palette_color, Action, Game, NumSetting, Phase, Settings, TimerMode, NUM_SETTINGS, PALETTE};
use log_event::LogEvent;
use maps::SharedMaps;
use rand::Rng;
use rooms::{CreateError, RoomCode, Table};
use terrain::{TerrainSpec, TERRAIN_SPECS};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::mpsc::{unbounded_channel, UnboundedSender};
use tower_http::services::{ServeDir, ServeFile};
use types::{PerPlayer, PlayerId};

/// What a connection's writer task is handed to send. The room puts these on the channel while it holds its lock, and the
/// order they go on in is the order the client gets them in; but a game message need not be turned into text there and
/// then. Doing it would keep the lock for as long as the text takes to write, for every seat, so a message that is made
/// of data the room has already copied out of the game (`Lazy`) is written by the writer task, once the lock is let go.
enum Outgoing {
    /// Already text: the small messages that borrow from the room (the lobby, the maps, errors).
    Text(String),
    /// Text that is made when the writer task gets to it. `None` if it could not be (it never fails in practice).
    Lazy(Box<dyn FnOnce() -> Option<String> + Send>),
}

impl Outgoing {
    fn into_text(self) -> Option<String> {
        match self {
            Outgoing::Text(text) => Some(text),
            Outgoing::Lazy(write) => write(),
        }
    }
}

type Tx = UnboundedSender<Outgoing>;
/// One room, behind a lock of its own.
type Shared = Arc<Mutex<Room>>;
/// Every open room by its code (`Arc<Mutex<HashMap<RoomCode, Arc<Mutex<Room>>>>>`, see rooms.rs).
type Rooms = rooms::Rooms<Room>;

/// Seats at the table (the engine's limit; a map can allow fewer, see `PlayerRange`).
const MAX_PLAYERS: usize = map_def::MAX_PLAYERS;

/// The host is whoever sits in the first seat; every host-only message checks for it.
const HOST: PlayerId = PlayerId::new(0);

/// What a connection is told when the room it asks for isn't there: one that never was and one that has closed look alike.
const NO_SUCH_ROOM: &str = "There is no room with that code. It may have closed.";

/// Messages for joining and managing the room (everything else is a game `Action`).
#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Control {
    /// `delta` asks for patches instead of a whole view after every action (see `update_seat`). Left out, the
    /// seat is sent a whole view each time, as it always was, so clients that know nothing of patches still work.
    Join {
        name: String,
        color: Option<String>,
        token: Option<String>,
        #[serde(default)]
        delta: bool,
    },
    /// A client that was sent patches and has lost track of them asks for the whole view again.
    /// The first message on a connection that came without `?room=`: opens a new room and seats the sender in it, as its
    /// host. The fields are those of `join`, less the token (there is no seat to take back). The answer is
    /// `room_created`, then what a `join` is answered with.
    CreateRoom {
        name: String,
        color: Option<String>,
        #[serde(default)]
        delta: bool,
    },
    Resync,
    Start,
    /// Host only, before the game starts: pick the turn timer mode.
    SetTimer { mode: TimerMode },
    /// Host only, before the game starts: replace the game rules (the whole `Settings` object).
    SetSettings { settings: Settings },
    /// Host only, before the game starts: pick the map, by the id the lobby lists it under.
    SetMap { map: String },
    AddBot,
    /// Host only, before the game starts: take the bot in seat `seat` away again.
    RemoveBot { seat: usize },
    /// After a game ends: the sender leaves the game-over screen for the lobby. Nobody else is moved: each person stays
    /// at the finished game until they send this themselves (or leave).
    Reset,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum ClientMsg {
    Control(Control),
    Action(Action),
}

#[derive(Serialize)]
struct LobbyPlayer {
    name: String,
    color: String,
    /// A bot always counts as connected: there is nobody behind it to lose.
    connected: bool,
    bot: bool,
}

/// How the table stands before a game starts, as one seat sees it. `map` is the id of the chosen map. The maps the host
/// can choose from are not part of it: they are sent once, when a seat joins (`ServerMsg::Maps`), and one more at a time
/// as they are added (`ServerMsg::MapAdded`), so a change to the lobby never carries them. `setting_specs` is the table of
/// numeric settings (`NUM_SETTINGS`) that the lobby's form is drawn from: it never changes, so it adds nothing to a lobby
/// patch, but it is part of every whole lobby.
///
/// It is both the body of a `lobby` message and, as JSON, what a seat that asks for patches keeps of the lobby
/// (`Seat::lobby`), so the next change can be sent as the difference (`update_lobby`).
#[derive(Serialize)]
struct LobbyView<'a> {
    you: PlayerId,
    players: &'a [LobbyPlayer],
    timer: TimerMode,
    settings: Settings,
    map: &'a str,
    setting_specs: &'static [NumSetting],
}

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum ServerMsg<'a> {
    /// Answer to `create_room`: the code that others give as `/ws?room=CODE` (or in the address, `/r/CODE`) to join.
    RoomCreated { code: &'a str },
    Welcome { token: &'a str },
    /// The whole lobby. A seat that asked for patches is sent one first, and again whenever it asks (`resync`) or a
    /// game has been played since; the changes after it come as `LobbyPatch`. A seat that didn't ask is sent one each time.
    Lobby(LobbyView<'a>),
    /// What changed in the lobby since the last `lobby` or `lobby_patch` message to this seat: `ops` (see patch.rs),
    /// applied to the lobby as the seat holds it. Nothing is sent when nothing the seat can see has changed.
    LobbyPatch { ops: Vec<serde_json::Value> },
    /// Every map the host can choose from, in the order to show them. Sent to everyone who joins or rejoins, and
    /// again on `resync` in the lobby, and never as part of a lobby message.
    Maps { maps: &'a [maps::MapInfo] },
    /// One map that has just been uploaded (`POST /api/maps`): the client puts it at the end of the list it holds.
    MapAdded { map: &'a maps::MapInfo },
    /// The table of numeric settings (`NUM_SETTINGS`). Sent to everyone who joins or rejoins, right after `maps`, so a
    /// seat that comes back to a game in progress (and is never sent a lobby) can still label the rules. The lobby carries it too.
    SettingSpecs { specs: &'static [NumSetting] },
    /// The table of terrains (`TERRAIN_SPECS`): what each is called, the colors it is drawn in, whether it has a number
    /// and what resource it makes, and the reminder for it. Sent right after `setting_specs`, to the same connections and for
    /// the same reason: a seat that comes back to a game in progress is sent no lobby, and the board and the log are drawn
    /// and worded from it. It never changes, and is not part of a lobby.
    TerrainSpecs { specs: &'static [TerrainSpec] },
    /// The whole view, board and log included. A seat that asked for patches is sent one first (`seq` 0) and
    /// again whenever it asks (`resync`) or reconnects; it counts the patches after it from there. A seat that
    /// didn't ask is sent one each time, with no `seq`.
    Game {
        #[serde(skip_serializing_if = "Option::is_none")]
        seq: Option<u64>,
        view: WholeView<'a>,
    },
    /// What changed in the view since the last message to this seat: `ops` (see patch.rs) for everything but
    /// the board and the log, and the log events the seat hasn't got, numbered from `log_from`. `seq` is one
    /// more than the last message's, so a client can tell it missed one.
    Patch {
        seq: u64,
        ops: Ops<'a>,
        #[serde(skip_serializing_if = "Option::is_none")]
        log_from: Option<usize>,
        #[serde(skip_serializing_if = "Option::is_none")]
        log: Option<&'a [LogEvent]>,
    },
    /// `code` lets the client react to specific failures (`color_taken`, `no_such_room`, `no_room`).
    Error {
        message: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        code: Option<&'static str>,
    },
}

struct Seat {
    name: String,
    color: &'static str,
    token: String,
    tx: Option<Tx>,
    /// Whether the client asked for patches (`delta` in its `join`).
    delta: bool,
    /// What this seat has been sent of the game in progress, if it asks for patches. `None` until it has been
    /// sent a whole view, and again whenever it must be sent one afresh (it reconnects, asks to resync, or the
    /// game ends).
    synced: Option<Synced>,
    /// What this seat has been sent of the lobby, if it asks for patches: the lobby as JSON, as the client now holds
    /// it. `None` until it has been sent a whole lobby, and again whenever it must be sent one afresh (it reconnects,
    /// asks to resync, or a game has been played since).
    lobby: Option<serde_json::Value>,
    /// A computer player (`bot.rs`). It has no connection (`tx` is `None`) and its token is never given to anyone,
    /// but it is not "away": the game plays it itself (see `Room::tick_at`).
    bot: bool,
    /// Once the game is over: `Some(n)` if this person has left the game-over screen for the lobby, `n` being how many
    /// people had done so before them (so the first to come back is the host of the lobby, see `Room::host`). `None` while
    /// they are still looking at the results, and always `None` outside a finished game.
    returned: Option<usize>,
}

impl Seat {
    /// A seat with nothing sent to it yet; `human` and `bot` set the few fields that differ.
    fn new(name: String, color: &'static str, token: String) -> Seat {
        Seat { name, color, token, tx: None, delta: false, synced: None, lobby: None, bot: false, returned: None }
    }

    /// A person at the table, connected through `tx`.
    fn human(name: String, color: &'static str, token: String, tx: Tx, delta: bool) -> Seat {
        Seat { tx: Some(tx), delta, ..Seat::new(name, color, token) }
    }

    /// A computer player: no connection, and a token nobody is ever given.
    fn bot(name: String, color: &'static str, token: String) -> Seat {
        Seat { bot: true, ..Seat::new(name, color, token) }
    }
}

/// Everything a new game is made from, copied out of the room so that it can be built without the room's lock.
struct StartJob {
    /// Which start this is (`Room::starting`).
    ticket: u64,
    names: Vec<String>,
    colors: Vec<String>,
    timer: TimerMode,
    settings: Settings,
    map: String,
    def: Arc<map_def::MapDef>,
}

impl StartJob {
    /// Deal the board and set the game up. This can take a while on a big map (`Board::from_def`), so the server
    /// runs it on a blocking thread.
    fn build(self) -> Result<Game, String> {
        Game::try_with_def(self.names, self.colors, self.timer, self.settings, &self.map, &self.def)
            .map_err(|e| format!("Can't start on this map: {e}"))
    }
}

/// A fresh seat token: 16 random hex digits.
fn new_token() -> String {
    format!("{:016x}", rand::thread_rng().gen::<u64>())
}

/// What a seat that asks for patches has been sent, so the next message can be the difference.
///
/// The view is held in two pieces, as it is built in two (`Round`): the part every seat shares, and the seat's own.
/// Neither has the board or the log: the board never changes, and the log is sent by number (see `log_end`).
struct Synced {
    /// The part of the view that is the same for every seat, as the client now holds it, as JSON (without the
    /// countdown, which is each seat's own: see `sync_timer`). It is shared with every other seat that holds the same
    /// thing, which is what lets a broadcast work out what changed in it once for all of them (`Round::shared_ops`).
    shared: Arc<serde_json::Value>,
    /// The rest of the view as the client now holds it, as JSON: the seat's private fields and its countdown.
    own: serde_json::Value,
    /// The `seq` of the last message sent.
    seq: u64,
    /// One more than the number of the last log event sent (events are numbered from 0 for the whole game).
    log_end: usize,
    /// When the countdown in `own` was last sent; see `steady_timer`.
    timer_at: Instant,
    /// How many times the countdown has been sent afresh since the last whole view; see `stamp_timer`.
    timer_sent: u64,
}

/// How far a countdown may be from where the client has counted it to before the server sends the time again.
/// The server checks its clocks every 200 ms, and a message takes a moment to build.
const TIMER_SLACK_MS: u64 = 500;

/// A view's `timer.remaining_ms` is measured when the view is built, so it differs in every view even when
/// nothing about the clock has happened, and would put an op in every patch. The client counts down by itself,
/// so a countdown that is where the client has counted it to is left out: `next`'s `remaining_ms` is put back
/// to what was last sent, and the diff then finds nothing. A different clock (another kind or player, a new
/// total), a bonus or a clock that appeared or went is sent as it is. Returns when the countdown in `next` was
/// last sent: `sent_at` if it wasn't sent again, else `now`.
fn steady_timer(prev: &serde_json::Value, next: &mut serde_json::Value, sent_at: Instant, now: Instant) -> Instant {
    let (Some(old), Some(new)) = (prev.get("timer"), next.get_mut("timer")) else { return now };
    let remaining = |t: &serde_json::Value| t.get("remaining_ms").and_then(serde_json::Value::as_u64);
    let (Some(was), Some(is)) = (remaining(old), remaining(new)) else { return now };
    let same_clock = ["kind", "player", "total_ms"].iter().all(|k| old.get(*k) == new.get(*k));
    let elapsed = now.saturating_duration_since(sent_at).as_millis() as u64;
    if same_clock && is.abs_diff(was.saturating_sub(elapsed)) <= TIMER_SLACK_MS {
        if let (Some(fields), Some(was)) = (new.as_object_mut(), old.get("remaining_ms")) {
            fields.insert("remaining_ms".to_string(), was.clone());
        }
        sent_at
    } else {
        now
    }
}

/// Mark the countdown in `state` with how many times it has been sent afresh (`timer_sent`), as `timer.sent`.
///
/// Without it a restarted countdown can go unnoticed: in Speed mode the clock starts again at the same time after every
/// roll, so its `remaining_ms` is the same as the one the client was last sent, the diff finds nothing to say about the
/// timer, and the client's countdown (which restarts only when it hears something about the timer) runs down to 00:00
/// and stays there until the next roll changes some other value. Every fresh send now changes `sent`, so there is always
/// an op for the client to restart its countdown on. Nothing is added until the first fresh send: a whole view has no
/// `sent`, and neither does the state kept for it.
fn stamp_timer(state: &mut serde_json::Value, timer_sent: u64) {
    if timer_sent == 0 {
        return;
    }
    if let Some(clock) = state.get_mut("timer").and_then(serde_json::Value::as_object_mut) {
        clock.insert("sent".to_string(), serde_json::Value::from(timer_sent));
    }
}

/// What to do about the countdown in `state` (the seat's own part of its next view) before it is diffed against what the seat holds:
/// leave out a time the client has counted to (`steady_timer`) and stamp the rest (`stamp_timer`). Returns when the
/// countdown was last sent and how many times it has been sent afresh, for the seat to keep once the message goes out.
fn sync_timer(synced: &Synced, state: &mut serde_json::Value, now: Instant) -> (Instant, u64) {
    let timer_at = steady_timer(&synced.own, state, synced.timer_at, now);
    let mut sent = synced.timer_sent;
    if timer_at != synced.timer_at && state.get("timer").is_some_and(serde_json::Value::is_object) {
        // The countdown is sent afresh (it started, changed hands, got a bonus or began again): the client must be
        // able to tell, even when its `remaining_ms` is just what it was.
        sent += 1;
    }
    stamp_timer(state, sent);
    (timer_at, sent)
}

/// A patch's ops: first those for the part of the view every seat shares, then those for the seat's own part. The paths
/// say where each goes, so the two runs can be sent one after the other as if they had been found together.
struct Ops<'a>(&'a [serde_json::Value], &'a [serde_json::Value]);

impl Serialize for Ops<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.0.iter().chain(self.1))
    }
}

/// The view of one seat, as the whole message carries it: the shared part, the seat's own part (both objects, put
/// side by side so that the view is one flat object, as it always was), then the board and the log.
#[derive(Serialize)]
struct WholeView<'a> {
    #[serde(flatten)]
    shared: &'a serde_json::Value,
    #[serde(flatten)]
    own: &'a serde_json::Value,
    board: &'a serde_json::Value,
    log: &'a [LogEvent],
    log_start: usize,
}

/// What a whole view has that what patches are made of has not: the board as it goes over the wire, and the log's window.
struct WholeExtra {
    board: serde_json::Value,
    log: Vec<LogEvent>,
    log_start: usize,
}

/// What one broadcast of the game works out once, however many seats it is sent to. The view of a seat is two pieces:
/// what every seat is sent (`PublicView`), which is built, turned into JSON and diffed against what the seats hold here,
/// one time; and what is the seat's own (`PrivateView`), which `update_seat` builds for each seat that has a connection.
struct Round<'a> {
    game: &'a Game,
    now: Instant,
    /// The shared part of the view as JSON, without the board, the log or the countdown. Seats that are sent it keep
    /// this very `Arc` (`Synced::shared`).
    shared: Arc<serde_json::Value>,
    /// The countdown as it is now. Each seat's copy is steadied and stamped on its own (`sync_timer`), because what
    /// the client has been told of it is the seat's own.
    clock: serde_json::Value,
    board: &'a board::Board,
    log: &'a [LogEvent],
    log_start: usize,
    /// Made the first time a seat needs a whole view, and then shared by every seat that does.
    whole: Option<Arc<WholeExtra>>,
    /// What the shared part has changed by since each state that seats hold: found the first time a seat holding it
    /// asks, not for each seat. All the seats that were last sent the same thing share one.
    diffs: Vec<(Arc<serde_json::Value>, Arc<Vec<serde_json::Value>>)>,
}

impl<'a> Round<'a> {
    fn new(game: &'a Game, connected: &PerPlayer<bool>, road_lens: &PerPlayer<usize>) -> Option<Round<'a>> {
        let mut public: game::PublicView<'_> = game.public_view(connected, road_lens);
        // What patches are made of is the view without its board and its log: neither is ever patched.
        let board = public.board.take()?;
        let (log, log_start) = (public.log, public.log_start);
        public.log = &[];
        let mut shared = serde_json::to_value(&public).ok()?;
        let fields = shared.as_object_mut()?;
        fields.remove("log");
        fields.remove("log_start");
        let clock = fields.remove("timer").unwrap_or(serde_json::Value::Null);
        Some(Round { game, now: Instant::now(), shared: Arc::new(shared), clock, board, log, log_start, whole: None, diffs: Vec::new() })
    }

    /// The board and the log for a whole view.
    fn whole(&mut self) -> Option<Arc<WholeExtra>> {
        if self.whole.is_none() {
            let board = serde_json::to_value(self.board).ok()?;
            self.whole = Some(Arc::new(WholeExtra { board, log: self.log.to_vec(), log_start: self.log_start }));
        }
        self.whole.clone()
    }

    /// What turns the shared part as `held` has it into the shared part as it is now.
    fn shared_ops(&mut self, held: &Arc<serde_json::Value>) -> Arc<Vec<serde_json::Value>> {
        if let Some((_, ops)) = self.diffs.iter().find(|(from, _)| Arc::ptr_eq(from, held)) {
            return ops.clone();
        }
        let mut ops = Vec::new();
        patch::diff(held, &self.shared, &mut ops);
        let ops = Arc::new(ops);
        self.diffs.push((held.clone(), ops.clone()));
        ops
    }
}

/// Put a whole view on a seat's channel. It is written by the connection's writer task, not here: the pieces it is made
/// of are the ones the round has already built and every seat that needs them shares, so nothing in it borrows
/// from the game, and the room's lock is not held while the (large) text is written.
fn send_whole(tx: &Tx, round: &mut Round<'_>, seq: Option<u64>, own: serde_json::Value) {
    let Some(extra) = round.whole() else { return };
    let shared = round.shared.clone();
    let write = move || {
        let view = WholeView { shared: &shared, own: &own, board: &extra.board, log: &extra.log, log_start: extra.log_start };
        serde_json::to_string(&ServerMsg::Game { seq, view }).ok()
    };
    let _ = tx.send(Outgoing::Lazy(Box::new(write)));
}

/// Tell one seat how the game stands. A seat that didn't ask for patches is sent the whole view. One that
/// did is sent the whole view the first time (the board in it is the only time it is ever sent), and after
/// that only what changed since the last message, or nothing at all if nothing did. `round` is the broadcast this is
/// part of; the seat is `you`. A seat with no connection is sent nothing, and costs nothing: its view is not built.
fn update_seat(seat: &mut Seat, you: PlayerId, round: &mut Round<'_>) {
    let Some(tx) = seat.tx.clone() else { return };
    // The seat's own part of the view: what only it is sent, and the countdown.
    let private: game::PrivateView = round.game.private_view(you);
    let Ok(mut own) = serde_json::to_value(&private) else { return };
    if let Some(fields) = own.as_object_mut() {
        fields.insert("timer".to_string(), round.clock.clone());
    }
    if !seat.delta {
        return send_whole(&tx, round, None, own);
    }
    let log_start = round.log_start;
    let log_end = log_start + round.log.len();
    // A seat that is missing events the view has already dropped from its window can't be patched (a patch
    // can't say "you missed some"), so it starts again. That takes more than a window's worth of events
    // between two messages, which a turn never makes.
    let resumable = matches!(&seat.synced, Some(s) if s.log_end >= log_start);
    if !resumable {
        send_whole(&tx, round, Some(0), own.clone());
        seat.synced = Some(Synced { shared: round.shared.clone(), own, seq: 0, log_end, timer_at: round.now, timer_sent: 0 });
        return;
    }
    let Some(synced) = seat.synced.as_mut() else { return };
    let (timer_at, timer_sent) = sync_timer(synced, &mut own, round.now);
    let shared_ops = round.shared_ops(&synced.shared);
    let mut own_ops = Vec::new();
    patch::diff(&synced.own, &own, &mut own_ops);
    let fresh = &round.log[(synced.log_end - log_start).min(round.log.len())..];
    if shared_ops.is_empty() {
        // The seat holds what the shared part is now, so let it hold this very `Arc`: then, even if the seat is told
        // nothing this time, it is still diffed together with the seats that were.
        synced.shared = round.shared.clone();
    }
    if shared_ops.is_empty() && own_ops.is_empty() && fresh.is_empty() {
        return;
    }
    synced.seq += 1;
    let seq = synced.seq;
    let log_from = if fresh.is_empty() { None } else { Some(log_end - fresh.len()) };
    let fresh = fresh.to_vec();
    synced.shared = round.shared.clone();
    synced.own = own;
    synced.log_end = log_end;
    synced.timer_at = timer_at;
    synced.timer_sent = timer_sent;
    // Written by the connection's writer task, once the room's lock is let go.
    let write = move || {
        let msg = ServerMsg::Patch { seq, ops: Ops(&shared_ops, &own_ops), log_from, log: if fresh.is_empty() { None } else { Some(&fresh) } };
        serde_json::to_string(&msg).ok()
    };
    let _ = tx.send(Outgoing::Lazy(Box::new(write)));
}

/// Tell one seat how the lobby stands. A seat that didn't ask for patches is sent the whole lobby. One that did is
/// sent it the first time, and after that only what changed since the last message, or nothing at all if nothing did.
/// (The lobby is a few KB, most of it the table of settings, but a seat that asks for patches is sent only the
/// part of it that moved: a timer or a rule being set, a player's connection coming and going.)
fn update_lobby(seat: &mut Seat, view: LobbyView<'_>) {
    let Some(tx) = seat.tx.clone() else { return };
    if !seat.delta {
        return send(&tx, &ServerMsg::Lobby(view));
    }
    let Ok(state) = serde_json::to_value(&view) else { return };
    match &seat.lobby {
        Some(held) => {
            let mut ops = Vec::new();
            patch::diff(held, &state, &mut ops);
            if ops.is_empty() {
                return;
            }
            send(&tx, &ServerMsg::LobbyPatch { ops });
        }
        None => send(&tx, &ServerMsg::Lobby(view)),
    }
    seat.lobby = Some(state);
}

/// One table: its seats, the lobby choices and the game. There is one for each room code (see `Rooms`), each behind its
/// own lock. Nothing here is ever written to disk.
struct Room {
    seats: PerPlayer<Seat>,
    game: Option<Game>,
    /// Chosen by the host in the lobby; used when the game starts.
    timer: TimerMode,
    /// Rules chosen by the host in the lobby; used when the game starts.
    settings: Settings,
    /// Map chosen by the host in the lobby, by id; used when the game starts.
    map: String,
    /// Every map the server can play. Shared, with a lock of its own, so looking one up never waits on this
    /// room's lock for long and never makes the room wait on it.
    maps: SharedMaps,
    /// Moves the bots' seats in the game in progress, at a pace people can follow. Started afresh with each game.
    bots: bot::Driver,
    /// Set when the room has been taken off the list of rooms (`Table::close`). Whoever still holds it, such as a
    /// connection that looked it up a moment before, is told so instead of being seated at a table nobody can find.
    closed: bool,
    /// `Some` while a game is being built off this room's lock (see `start_game`), holding the number of that start.
    /// Until it is done the table counts as playing: nobody new sits down and the lobby can't be changed.
    starting: Option<u64>,
    /// Start presses that have got as far as building a game, to number them.
    starts: u64,
    /// When the room was opened, so the list of open lobbies (`GET /api/rooms`) can put the newest first.
    opened: Instant,
}

impl Room {
    /// An empty table that can play on the maps in `maps`.
    fn new(maps: SharedMaps) -> Room {
        Room {
            seats: PerPlayer::new(),
            game: None,
            timer: TimerMode::default(),
            settings: Settings::default(),
            map: builtin::DEFAULT_MAP.to_string(),
            maps,
            bots: bot::Driver::new(Instant::now(), &mut rand::thread_rng()),
            closed: false,
            starting: None,
            starts: 0,
            opened: Instant::now(),
        }
    }
}

impl Default for Room {
    fn default() -> Room {
        Room::new(maps::shared_with_builtins())
    }
}

impl Table for Room {
    /// Nobody is connected. (A bot has no connection, and a table of bots plays on for nobody.)
    fn is_abandoned(&self) -> bool {
        self.seats.iter().all(|s| s.tx.is_none())
    }

    fn close(&mut self) {
        self.closed = true;
    }
}

fn send(tx: &Tx, msg: &ServerMsg) {
    if let Ok(s) = serde_json::to_string(msg) {
        let _ = tx.send(Outgoing::Text(s));
    }
}

fn error(tx: &Tx, message: impl Into<String>) {
    send(tx, &ServerMsg::Error { message: message.into(), code: None });
}

impl Room {
    fn color_taken(&self, color: &str) -> bool {
        self.seats.iter().any(|s| s.color == color)
    }

    fn seat_of(&self, token: &str) -> Option<PlayerId> {
        self.seats.position(|s| s.token == token)
    }

    /// Who is connected, by seat. A bot is always there.
    fn connected(&self) -> PerPlayer<bool> {
        self.seats.iter().map(|s| s.tx.is_some() || s.bot).collect()
    }

    /// The host is whoever sits in the first seat, and a bot can't be host (it can't start the game or choose the
    /// map). So when the host leaves and a bot would be first, the people move up ahead of the bots, keeping their
    /// order. Nothing changes otherwise.
    fn humans_first(&mut self) {
        if !self.seats.get(HOST).map_or(false, |s| s.bot) {
            return;
        }
        let mut all = Vec::new();
        while !self.seats.is_empty() {
            all.push(self.seats.remove(HOST));
        }
        all.sort_by_key(|s| s.bot); // stable: people first, each group in the order it sat
        for seat in all {
            self.seats.push(seat);
        }
    }

    /// Tell one connection every map the server can play (see `ServerMsg::Maps`).
    fn send_maps(&self, tx: &Tx) {
        send(tx, &ServerMsg::Maps { maps: &maps::infos(&self.maps) });
    }

    /// Tell one connection the table of numeric settings and the table of terrains (see `ServerMsg::SettingSpecs` and
    /// `ServerMsg::TerrainSpecs`).
    fn send_specs(&self, tx: &Tx) {
        send(tx, &ServerMsg::SettingSpecs { specs: NUM_SETTINGS });
        send(tx, &ServerMsg::TerrainSpecs { specs: TERRAIN_SPECS });
    }

    /// Tell everyone at the table about a map that has just been added, whether they are in the lobby or in a game:
    /// a game doesn't need the list, but the table comes back to a lobby that does.
    fn announce_map(&self, info: &maps::MapInfo) {
        for seat in self.seats.iter() {
            if let Some(tx) = &seat.tx {
                send(tx, &ServerMsg::MapAdded { map: info });
            }
        }
    }

    /// Whether a game has been played at this table and is over, but is still held for the people who haven't left its
    /// results screen yet.
    fn game_over(&self) -> bool {
        matches!(&self.game, Some(g) if g.phase == Phase::GameOver)
    }

    /// Whether this seat is shown the lobby (rather than the game). With no game everyone is. After a game, a person is
    /// only once they have left its results screen (`Control::Reset`); the bots always are. While a game is being played
    /// nobody is.
    fn in_lobby(&self, i: PlayerId) -> bool {
        match &self.game {
            None => true,
            Some(_) if !self.game_over() => false,
            Some(_) => self.seats[i].bot || self.seats[i].returned.is_some(),
        }
    }

    /// The seats listed in the lobby, in the order it lists them. With no game that is every seat. After a game it is
    /// the bots and the people who have come back and are still connected: the people in the order they came back, then
    /// the bots. (Seats keep their places in the game until the last person has come back, so nobody is moved or
    /// dropped before then: see `finish_game`.)
    fn lobby_order(&self) -> Vec<PlayerId> {
        let mut order: Vec<PlayerId> = self
            .seats
            .entries()
            .filter(|(_, s)| self.game.is_none() || s.bot || (s.returned.is_some() && s.tx.is_some()))
            .map(|(i, _)| i)
            .collect();
        if self.game.is_some() {
            order.sort_by_key(|&i| (self.seats[i].bot, self.seats[i].returned));
        }
        order
    }

    /// The host: seat 0, except at a finished game, where it is the first person who came back to the lobby.
    fn host(&self) -> PlayerId {
        if self.game.is_some() && !self.game_over() {
            return HOST;
        }
        self.lobby_order().first().copied().unwrap_or(HOST)
    }

    /// Whether `me` may do something only the host does in the lobby (`what` finishes "Only the host can ..."), and
    /// the reason if not.
    fn host_job(&self, me: PlayerId, what: &str) -> Result<(), String> {
        if self.starting.is_some() || (self.game.is_some() && !self.game_over()) {
            // A game is being dealt or played: as ever, a guest is told it is the host's job and the host that it is too late.
            return Err(if me != HOST { format!("Only the host can {what}") } else { "The game has already started".into() });
        }
        if !self.in_lobby(me) {
            return Err("Go back to the lobby first".into());
        }
        if me != self.host() {
            return Err(format!("Only the host can {what}"));
        }
        Ok(())
    }

    /// Whether everyone who is still connected has left the results screen of the finished game.
    fn all_back(&self) -> bool {
        self.seats.iter().all(|s| s.bot || s.tx.is_none() || s.returned.is_some())
    }

    /// The last person has left the results screen (or the last one still there has gone): the game is forgotten and the
    /// table is the lobby for everyone. People who left during the game lose their seats; the bots stay for the next
    /// one. The people keep the order they came back in, so the host is still the one the lobby already had.
    fn finish_game(&mut self) {
        self.game = None;
        let mut all = Vec::new();
        while !self.seats.is_empty() {
            all.push(self.seats.remove(HOST));
        }
        all.retain(|s| s.tx.is_some() || s.bot);
        all.sort_by_key(|s| (s.bot, s.returned)); // stable: people in the order they came back, then the bots
        for mut seat in all {
            seat.returned = None;
            self.seats.push(seat);
        }
    }

    /// Send the lobby to these seats (see `update_lobby` for what a seat is sent).
    fn send_lobby(&mut self, ids: &[PlayerId]) {
        let order = self.lobby_order();
        let players: Vec<LobbyPlayer> = order
            .iter()
            .map(|&i| {
                let s = &self.seats[i];
                LobbyPlayer { name: s.name.clone(), color: s.color.to_string(), connected: s.tx.is_some() || s.bot, bot: s.bot }
            })
            .collect();
        for &i in ids {
            // A seat that isn't listed (it hasn't come back yet) is sent the game, not this.
            let Some(you) = order.iter().position(|&o| o == i) else { continue };
            let seat = &mut self.seats[i];
            // Whatever game comes next starts with a whole view, board and all.
            seat.synced = None;
            let view = LobbyView { you: PlayerId::new(you), players: &players, timer: self.timer, settings: self.settings, map: &self.map, setting_specs: NUM_SETTINGS };
            update_lobby(seat, view);
        }
    }

    /// Tell everyone how the table stands: the lobby, or the game (see `update_seat` and `update_lobby` for what a
    /// seat is sent). After a game, those who have come back are sent the lobby and the rest still the finished game.
    fn broadcast(&mut self) {
        let ids: Vec<PlayerId> = self.seats.entries().map(|(i, _)| i).collect();
        if self.game.is_none() {
            return self.send_lobby(&ids);
        }
        let (lobby_ids, game_ids): (Vec<PlayerId>, Vec<PlayerId>) = ids.into_iter().partition(|&i| self.in_lobby(i));
        if !lobby_ids.is_empty() {
            self.send_lobby(&lobby_ids);
        }
        for &i in &game_ids {
            // Whatever lobby comes next starts with a whole message.
            self.seats[i].lobby = None;
        }
        self.send_game(&game_ids);
    }

    /// Send the game to these seats (see `update_seat` for what a seat is sent). Only a seat with a connection is sent
    /// anything, so a bot's seat, or one whose person has dropped out, has no view built; and the part of the view that
    /// is the same for every seat is built once for all of them (see `Round`).
    fn send_game(&mut self, ids: &[PlayerId]) {
        let live: Vec<PlayerId> = ids.iter().copied().filter(|&i| self.seats[i].tx.is_some()).collect();
        if live.is_empty() {
            return;
        }
        let Some(g) = &self.game else { return };
        let connected = self.connected();
        // Longest road is the same in every seat's view and costly to compute, so do it once here.
        let road_lens = g.longest_roads();
        let Some(mut round) = Round::new(g, &connected, &road_lens) else { return };
        for i in live {
            update_seat(&mut self.seats[i], i, &mut round);
        }
    }

    /// Send one seat everything it holds again, and no one else anything: the whole view in a game, the maps and the
    /// whole lobby in the lobby.
    fn resend(&mut self, me: PlayerId) {
        if self.in_lobby(me) {
            if let Some(tx) = self.seats[me].tx.clone() {
                self.send_maps(&tx);
            }
            self.seats[me].lobby = None;
            return self.send_lobby(&[me]);
        }
        self.seats[me].synced = None;
        self.send_game(&[me]);
    }

    fn handle(&mut self, tx: &Tx, token: &mut Option<String>, msg: ClientMsg) {
        if self.closed {
            return send(tx, &ServerMsg::Error { message: NO_SUCH_ROOM.into(), code: Some("no_such_room") });
        }
        match msg {
            ClientMsg::Control(Control::CreateRoom { .. }) => error(tx, "You are already in a room"),
            ClientMsg::Control(Control::Join { name, color, token: old, delta }) => {
                if token.is_some() {
                    return;
                }
                // Reconnect to an existing seat? (Whatever it was sent before went to the old connection, so
                // the new one starts from a whole view.)
                if let Some(i) = old.as_deref().and_then(|t| self.seat_of(t)) {
                    self.seats[i].tx = Some(tx.clone());
                    self.seats[i].delta = delta;
                    self.seats[i].synced = None;
                    self.seats[i].lobby = None;
                    *token = Some(self.seats[i].token.clone());
                    send(tx, &ServerMsg::Welcome { token: &self.seats[i].token });
                    self.send_maps(tx);
                    self.send_specs(tx);
                    self.broadcast();
                    return;
                }
                if self.game.is_some() || self.starting.is_some() {
                    return error(tx, "A game is already in progress");
                }
                if self.seats.len() >= MAX_PLAYERS {
                    return error(tx, format!("The table is full ({MAX_PLAYERS} players)"));
                }
                // Use the requested color if it is on the palette and free. With no request
                // (older clients) take the first free one; a bad or taken request is refused.
                let color = match color.as_deref() {
                    None => PALETTE.iter().copied().find(|c| !self.color_taken(c)),
                    Some(c) => match palette_color(c) {
                        Some(c) if !self.color_taken(c) => Some(c),
                        Some(_) => {
                            return send(
                                tx,
                                &ServerMsg::Error {
                                    message: "That color was just taken. Pick another.".into(),
                                    code: Some("color_taken"),
                                },
                            )
                        }
                        None => return error(tx, "Unknown color"),
                    },
                };
                let Some(color) = color else {
                    return error(tx, "No colors left");
                };
                let mut name: String = name.trim().chars().take(16).collect();
                if name.is_empty() {
                    name = format!("Player {}", self.seats.len() + 1);
                }
                let t = new_token();
                self.seats.push(Seat::human(name, color, t.clone(), tx.clone(), delta));
                send(tx, &ServerMsg::Welcome { token: &t });
                self.send_maps(tx);
                self.send_specs(tx);
                *token = Some(t);
                self.broadcast();
            }
            // Everything else is for a person who has a seat.
            msg => {
                let Some(me) = token.as_deref().and_then(|t| self.seat_of(t)) else {
                    return error(tx, "Join the table first");
                };
                self.handle_seated(tx, me, msg)
            }
        }
    }

    /// What a message from the person in seat `me` does, for every message but `create_room` and `join` (which have no
    /// seat to look up).
    fn handle_seated(&mut self, tx: &Tx, me: PlayerId, msg: ClientMsg) {
        match msg {
            ClientMsg::Control(Control::Resync) => {
                self.resend(me);
            }
            // The server takes `start` in `start_game`, which builds the game off the lock. This does the same in one go.
            ClientMsg::Control(Control::Start) => {
                if let Some(job) = self.begin_start(tx, me) {
                    let ticket = job.ticket;
                    self.finish_start(tx, ticket, job.build());
                }
            }
            ClientMsg::Control(Control::SetTimer { mode }) => {
                if let Err(e) = self.host_job(me, "change the timer") {
                    return error(tx, e);
                }
                self.timer = mode;
                self.broadcast();
            }
            ClientMsg::Control(Control::SetMap { map }) => {
                if let Err(e) = self.host_job(me, "change the map") {
                    return error(tx, e);
                }
                if maps::find(&self.maps, &map).is_none() {
                    // Say what was asked for, but not all of an enormous id.
                    let asked: String = map.chars().take(40).collect();
                    return error(tx, format!("There is no map called `{asked}`"));
                }
                self.map = map;
                self.broadcast();
            }
            ClientMsg::Control(Control::AddBot) => {
                if let Err(e) = self.host_job(me, "add a bot") {
                    return error(tx, e);
                }
                if self.game.is_some() {
                    return error(tx, "Seats can't change until everyone has left the results screen");
                }
                // Bots sit at the same table as everyone, so they count toward the limit.
                if self.seats.len() >= MAX_PLAYERS {
                    return error(tx, format!("The table is full ({MAX_PLAYERS} players, bots included)"));
                }
                let Some(color) = PALETTE.iter().copied().find(|c| !self.color_taken(c)) else {
                    return error(tx, "No colors left");
                };
                let name = bot::bot_name(self.seats.iter().map(|s| s.name.as_str()), &mut rand::thread_rng());
                // Nobody is ever given this token; it only has to be unlike anyone else's.
                self.seats.push(Seat::bot(name, color, new_token()));
                self.broadcast();
            }
            ClientMsg::Control(Control::RemoveBot { seat }) => {
                if let Err(e) = self.host_job(me, "remove a bot") {
                    return error(tx, e);
                }
                if self.game.is_some() {
                    return error(tx, "Seats can't change until everyone has left the results screen");
                }
                let at = PlayerId::new(seat);
                if !self.seats.get(at).map_or(false, |s| s.bot) {
                    return error(tx, "There is no bot in that seat");
                }
                self.seats.remove(at);
                self.broadcast();
            }
            ClientMsg::Control(Control::SetSettings { settings }) => {
                if let Err(e) = self.host_job(me, "change the game settings") {
                    return error(tx, e);
                }
                if let Err(e) = settings.validate() {
                    // Tell everyone the real values again so the host's form snaps back. A seat that is sent patches
                    // would hear nothing (the lobby is as it was) and keep the refused value in its form, so it is
                    // sent the whole lobby: the lobby has no check of its own that could have caught this first.
                    error(tx, e);
                    self.seats[me].lobby = None;
                    return self.broadcast();
                }
                self.settings = settings;
                self.broadcast();
            }
            ClientMsg::Control(Control::Reset) => {
                if !self.game_over() {
                    return error(tx, "The game isn't over yet");
                }
                // Only the sender goes to the lobby; everyone else stays at the results until they choose to leave too.
                // (Asking twice changes nothing.)
                if self.seats[me].returned.is_none() {
                    let came_back = self.seats.iter().filter(|s| s.returned.is_some()).count();
                    self.seats[me].returned = Some(came_back);
                    // Sent a whole lobby, whatever it held before.
                    self.seats[me].lobby = None;
                    if self.all_back() {
                        self.finish_game();
                    }
                }
                self.broadcast();
            }
            ClientMsg::Action(action) => {
                let Some(g) = self.game.as_mut() else {
                    return error(tx, "The game hasn't started yet");
                };
                match g.apply(me, action) {
                    Ok(()) => self.broadcast(),
                    Err(e) => error(tx, e),
                }
            }
            // `handle` deals with these before it looks for a seat.
            ClientMsg::Control(Control::CreateRoom { .. } | Control::Join { .. }) => {}
        }
    }

    /// The first half of `start`: check that seat `me` may start a game now, and copy out what it is made from.
    /// `None` if it can't be started, after telling the sender why. Every `Some` must be followed by `finish_start`.
    fn begin_start(&mut self, tx: &Tx, me: PlayerId) -> Option<StartJob> {
        if let Err(e) = self.host_job(me, "start the game") {
            error(tx, e);
            return None;
        }
        if self.game.is_some() {
            // The last game is held until everyone has left its results screen; a new one waits for them.
            let waiting: Vec<&str> = self.seats.iter().filter(|s| !s.bot && s.tx.is_some() && s.returned.is_none()).map(|s| s.name.as_str()).collect();
            if !waiting.is_empty() {
                error(tx, format!("Waiting for {} to leave the results screen", waiting.join(", ")));
                return None;
            }
            self.finish_game();
        }
        if self.seats.len() < 2 {
            error(tx, "You need at least 2 players");
            return None;
        }
        if let Err(e) = self.settings.check_players(self.seats.len()) {
            error(tx, e);
            return None;
        }
        // Random draft/turn order, with the timer mode, rules and map the host picked.
        // A map that can't be built (or isn't for this many players) leaves the table in the
        // lobby, and only the host who pressed Start is told why.
        let Some(def) = maps::find(&self.maps, &self.map) else {
            error(tx, "Can't start: the chosen map is no longer available. Pick another.");
            return None;
        };
        self.starts += 1;
        self.starting = Some(self.starts);
        Some(StartJob {
            ticket: self.starts,
            names: self.seats.iter().map(|s| s.name.clone()).collect(),
            colors: self.seats.iter().map(|s| s.color.to_string()).collect(),
            timer: self.timer,
            settings: self.settings,
            map: self.map.clone(),
            def,
        })
    }

    /// The second half of `start`: put the game that was built on the table, or say why there is none.
    fn finish_start(&mut self, tx: &Tx, ticket: u64, built: Result<Game, String>) {
        // Everyone left while it was being built: there is no table to put it on.
        if self.closed || self.starting != Some(ticket) {
            return;
        }
        self.starting = None;
        match built {
            Ok(game) => {
                self.game = Some(game);
                // The bots' first move comes a moment after the game appears on everyone's screen.
                self.bots = bot::Driver::new(Instant::now(), &mut rand::thread_rng());
                self.broadcast();
            }
            Err(e) => {
                error(tx, e);
                // Whoever dropped out meanwhile kept their seat for the game. There is none, so they lose it.
                let mut all = Vec::new();
                while !self.seats.is_empty() {
                    all.push(self.seats.remove(HOST));
                }
                let before = all.len();
                all.retain(|s| s.tx.is_some() || s.bot);
                let dropped = all.len() != before;
                for seat in all {
                    self.seats.push(seat);
                }
                if dropped {
                    self.humans_first();
                    self.broadcast();
                }
            }
        }
    }

    /// Fire any countdown that has run out, let a bot move if one has something to do, and tell everyone if the
    /// game changed.
    fn tick(&mut self) {
        self.tick_at(Instant::now());
    }

    /// `tick` at a given moment (so tests can make time pass).
    fn tick_at(&mut self, now: Instant) {
        let Some(g) = self.game.as_mut() else { return };
        let mut changed = g.tick(now);
        if self.seats.iter().any(|s| s.bot) {
            let is_bot: Vec<bool> = self.seats.iter().map(|s| s.bot).collect();
            changed |= self.bots.step(g, |p| is_bot[p.index()], now, &mut rand::thread_rng());
        }
        if changed {
            self.broadcast();
        }
    }

    fn disconnect(&mut self, token: &str, tx: &Tx) {
        let Some(i) = self.seat_of(token) else { return };
        // Ignore if this seat has already been taken over by a newer connection.
        match &self.seats[i].tx {
            Some(cur) if cur.same_channel(tx) => {}
            _ => return,
        }
        // (A game that is being built was made for these seats, so they keep their places: see `finish_start`.)
        if self.game.is_some() || self.starting.is_some() {
            self.seats[i].tx = None;
        } else {
            self.seats.remove(i);
        }
        if self.is_abandoned() {
            // Everyone left: forget the game entirely. (The connection that left last then takes the room off the list:
            // see `handle_socket`.)
            self.seats.clear();
            self.game = None;
            self.starting = None;
            self.timer = TimerMode::default();
            self.settings = Settings::default();
            self.map = builtin::DEFAULT_MAP.to_string();
        } else {
            // The last person still at the results screen may be the one who went.
            if self.game_over() && self.all_back() {
                self.finish_game();
            }
            // If the host was the one to go, the next person is host now (see `humans_first`).
            self.humans_first();
            self.broadcast();
        }
    }
}

/// Which colors are already taken, so the join screen can grey them out before connecting.
#[derive(Serialize)]
struct LobbyInfo {
    taken: Vec<&'static str>,
}

/// One lobby that is open to join, as `GET /api/rooms` lists it.
#[derive(Serialize)]
struct OpenRoom {
    code: String,
    /// The name of the person in seat 0, the host.
    host: String,
    /// Seats filled, computer players included.
    players: usize,
    max_players: usize,
    /// The name of the map the host has chosen so far.
    map: String,
    /// The color of each seat, in seat order.
    colors: Vec<&'static str>,
}

/// The answer to `GET /api/rooms`.
#[derive(Serialize)]
struct OpenRooms {
    rooms: Vec<OpenRoom>,
}

/// Which room an HTTP request or a WebSocket is about: `?room=ABCD`.
#[derive(Deserialize, Default)]
struct RoomQuery {
    room: Option<String>,
}

/// Everything the handlers share: the open rooms, and the maps that a new room starts from.
#[derive(Clone)]
struct AppState {
    rooms: Rooms,
    /// The built-in maps and those from the maps folder, as read at startup. Nobody plays on this registry: each new room
    /// is given a copy of it (`maps::fork`), so what is uploaded to a room stays in that room.
    maps: SharedMaps,
}

impl AppState {
    fn new(maps: SharedMaps) -> AppState {
        AppState { rooms: Rooms::default(), maps }
    }

    /// The room with this code (as a person typed it), if it is open.
    fn room(&self, code: &str) -> Option<(RoomCode, Shared)> {
        let code = RoomCode::parse(code)?;
        let room = self.rooms.get(&code)?;
        Some((code, room))
    }

    /// Open an empty room under a new random code, and start its clock. Needs a running tokio runtime.
    fn open_room(&self) -> Result<(RoomCode, Shared), CreateError> {
        let room = Room::new(maps::fork(&self.maps));
        let (code, room) = self.rooms.create(room, || RoomCode::random(|n| rand::thread_rng().gen_range(0..n)))?;
        spawn_clock(room.clone());
        Ok((code, room))
    }
}

/// Turn timers are enforced here, not in the browser, so a closed tab or a disconnected player is auto-played when their
/// time runs out. Each room has a clock of its own, which stops when its room is closed, so a room that is slow to answer
/// holds up nobody else's countdowns.
fn spawn_clock(room: Shared) {
    tokio::spawn(async move {
        let mut every = tokio::time::interval(Duration::from_millis(200));
        loop {
            every.tick().await;
            let mut table = room.lock().unwrap();
            if table.closed {
                break;
            }
            table.tick();
        }
    });
}

/// The answer for a request about a room that isn't open.
fn no_such_room() -> Response {
    refuse(StatusCode::NOT_FOUND, vec![NO_SUCH_ROOM.to_string()])
}

/// `GET /api/lobby?room=ABCD`: the colors taken in that room, answered `404` if it isn't open. With no `room` nothing is
/// taken (that is what a page that hasn't picked a room yet needs, and it keeps the answer `200` for the health check).
async fn lobby_info(State(app): State<AppState>, Query(query): Query<RoomQuery>) -> Response {
    let Some(code) = query.room.as_deref() else {
        return Json(LobbyInfo { taken: Vec::new() }).into_response();
    };
    let Some((_, room)) = app.room(code) else { return no_such_room() };
    let taken: Vec<&'static str> = room.lock().unwrap().seats.iter().map(|s| s.color).collect();
    Json(LobbyInfo { taken }).into_response()
}

/// `GET /api/rooms`: the lobbies a person could sit down in, newest first. A room is listed while its game hasn't started
/// and it has a free seat; one that is full, playing or closing is left out. Each room is locked on its own and only
/// for as long as it takes to read it, so listing never holds up a game.
async fn open_rooms(State(app): State<AppState>) -> Response {
    let mut open: Vec<(Instant, OpenRoom)> = Vec::new();
    for (code, room) in app.rooms.snapshot() {
        let (opened, host, colors, map_id, maps) = {
            let table = room.lock().unwrap();
            if table.closed || table.game.is_some() || table.starting.is_some() || table.seats.len() >= MAX_PLAYERS {
                continue;
            }
            let host = table.seats.iter().next().map(|s| s.name.clone()).unwrap_or_default();
            let colors: Vec<&'static str> = table.seats.iter().map(|s| s.color).collect();
            (table.opened, host, colors, table.map.clone(), table.maps.clone())
        };
        let map = maps::info(&maps, &map_id).map(|m| m.name).unwrap_or(map_id);
        open.push((opened, OpenRoom { code: code.as_str().to_string(), host, players: colors.len(), max_players: MAX_PLAYERS, map, colors }));
    }
    open.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.code.cmp(&b.1.code)));
    Json(OpenRooms { rooms: open.into_iter().map(|(_, room)| room).collect() }).into_response()
}

/// The most bytes `POST /api/maps` reads: the size of the biggest map file the server accepts anywhere.
const MAX_UPLOAD_BYTES: usize = map_def::MAX_MAP_BYTES;

/// Every way `POST /api/maps` can fail answers with `{"issues": [..]}`, so a client has one thing to show.
fn refuse(status: StatusCode, issues: Vec<String>) -> Response {
    (status, Json(serde_json::json!({ "issues": issues }))).into_response()
}

/// The token in `Authorization: Bearer <token>`.
fn bearer_token(headers: &HeaderMap) -> Option<&str> {
    let value = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let (scheme, token) = value.split_once(' ')?;
    if scheme.eq_ignore_ascii_case("bearer") {
        Some(token.trim())
    } else {
        None
    }
}

/// `POST /api/maps?room=ABCD`: the host of that room uploads a map (the body is the map's JSON, at most
/// `MAX_UPLOAD_BYTES`). The map is added to that room's list and no other's. A request that names no room is `400`, one
/// that names a room that isn't open is `404`.
///
/// The host is the seat holder `seat_of` finds for the token in `Authorization: Bearer <token>` (the token the
/// server gave them in `welcome`), and it has to be seat 0, as it does for every other host-only message.
/// A good map is added to the lobby's list at once (under a number if its name or id is taken) and answered
/// with `201` and `{"id", "name", "warnings"}`; everyone at the table is sent a `map_added` message with it.
/// Anything else is answered with `{"issues": [..]}` and a status: 401 no known token, 403 not the host,
/// 413 too big, 422 not a good map (every issue is listed), 409 the upload limit is reached.
/// Uploaded maps are kept in memory only.
async fn upload_map(State(app): State<AppState>, Query(query): Query<RoomQuery>, headers: HeaderMap, body: Result<Bytes, BytesRejection>) -> Response {
    let Some(code) = query.room.as_deref() else {
        return refuse(StatusCode::BAD_REQUEST, vec!["Say which room the map is for: `POST /api/maps?room=CODE`".to_string()]);
    };
    let Some((_, room)) = app.room(code) else { return no_such_room() };
    upload_map_to(room, headers, body).await
}

/// `upload_map`, once the room is known.
async fn upload_map_to(room: Shared, headers: HeaderMap, body: Result<Bytes, BytesRejection>) -> Response {
    // Who is asking? The room's lock is held for this lookup and let go before anything slow happens.
    let maps = {
        let room = room.lock().unwrap();
        match bearer_token(&headers).and_then(|token| room.seat_of(token)) {
            None => return refuse(StatusCode::UNAUTHORIZED, vec!["Send the host's seat token as `Authorization: Bearer <token>`".to_string()]),
            Some(HOST) => {}
            Some(_) => return refuse(StatusCode::FORBIDDEN, vec!["Only the host can upload a map".to_string()]),
        }
        room.maps.clone()
    };

    let bytes = match body {
        Ok(bytes) => bytes,
        Err(rejection) => {
            // `DefaultBodyLimit` makes an oversized body one of these (413).
            let status = rejection.into_response().status();
            let why = if status == StatusCode::PAYLOAD_TOO_LARGE {
                format!("The map is too big: the limit is {MAX_UPLOAD_BYTES} bytes")
            } else {
                "The request body couldn't be read".to_string()
            };
            return refuse(status, vec![why]);
        }
    };
    if maps::uploads_full(&maps) {
        return refuse(StatusCode::CONFLICT, vec![maps::RegistryError::TooManyUploads.to_string()]);
    }
    let Ok(text) = String::from_utf8(bytes.to_vec()) else {
        return refuse(StatusCode::UNPROCESSABLE_ENTITY, vec!["The map is not UTF-8 text".to_string()]);
    };

    // Checking a map can take a moment (it deals trial boards), so it happens off the async threads that
    // serve everyone else.
    let checked = tokio::task::spawn_blocking(move || map_loader::check_and_add(&maps, &text, maps::MapSource::Upload, None)).await;
    let added = match checked {
        Ok(Ok(added)) => added,
        Ok(Err(map_loader::AddError::Invalid(issues))) => return refuse(StatusCode::UNPROCESSABLE_ENTITY, issues),
        Ok(Err(map_loader::AddError::Full(why))) => return refuse(StatusCode::CONFLICT, vec![why]),
        Ok(Err(map_loader::AddError::Internal(why))) => return refuse(StatusCode::INTERNAL_SERVER_ERROR, vec![why]),
        Err(_) => return refuse(StatusCode::INTERNAL_SERVER_ERROR, vec!["Something went wrong while checking the map".to_string()]),
    };

    // Everyone at the table is told of the new map, and only of it: the lobby isn't sent again.
    {
        let room = room.lock().unwrap();
        if let Some(info) = maps::info(&room.maps, &added.id) {
            room.announce_map(&info);
        }
    }
    (StatusCode::CREATED, Json(serde_json::json!({ "id": added.id, "name": added.name, "warnings": added.warnings }))).into_response()
}

/// `GET /api/played?room=ABCD`: the map and rules of the finished game in that room, as `{"map": .., "settings": ..}`,
/// for the download buttons on the results screen. Any seat may ask (`Authorization: Bearer <token>`), but only once the
/// game is over, because the map says what is under the mist: `401` without a seat's token, `409` if there is no
/// finished game.
async fn played_game(State(app): State<AppState>, Query(query): Query<RoomQuery>, headers: HeaderMap) -> Response {
    let Some(code) = query.room.as_deref() else {
        return refuse(StatusCode::BAD_REQUEST, vec!["Say which room you mean: `GET /api/played?room=CODE`".to_string()]);
    };
    let Some((_, room)) = app.room(code) else { return no_such_room() };
    played_game_of(room, headers)
}

/// `played_game`, once the room is known.
fn played_game_of(room: Shared, headers: HeaderMap) -> Response {
    let played = {
        let room = room.lock().unwrap();
        if bearer_token(&headers).and_then(|token| room.seat_of(token)).is_none() {
            return refuse(StatusCode::UNAUTHORIZED, vec!["Send your seat token as `Authorization: Bearer <token>`".to_string()]);
        }
        room.game.as_ref().and_then(Game::played)
    };
    match played {
        Some(played) => ([(header::CACHE_CONTROL, "no-store")], Json(played)).into_response(),
        None => refuse(StatusCode::CONFLICT, vec!["There is no finished game to download".to_string()]),
    }
}

/// `GET /api/replay?room=ABCD`: the replay of the finished game in that room, as a file for the replay page (the format
/// is in docs/Protocol.md). Who may ask, and when, is as for `GET /api/played`: it shows every hand.
async fn replay(State(app): State<AppState>, Query(query): Query<RoomQuery>, headers: HeaderMap) -> Response {
    let Some(code) = query.room.as_deref() else {
        return refuse(StatusCode::BAD_REQUEST, vec!["Say which room you mean: `GET /api/replay?room=CODE`".to_string()]);
    };
    let Some((_, room)) = app.room(code) else { return no_such_room() };
    replay_of(room, headers).await
}

/// `replay`, once the room is known.
async fn replay_of(room: Shared, headers: HeaderMap) -> Response {
    let record = {
        let room = room.lock().unwrap();
        if bearer_token(&headers).and_then(|token| room.seat_of(token)).is_none() {
            return refuse(StatusCode::UNAUTHORIZED, vec!["Send your seat token as `Authorization: Bearer <token>`".to_string()]);
        }
        room.game.as_ref().and_then(Game::replay)
    };
    let Some(record) = record else {
        return refuse(StatusCode::CONFLICT, vec!["There is no finished game to download".to_string()]);
    };
    // Compressing takes a moment for a long game: not under the room's lock, and off the async threads.
    match tokio::task::spawn_blocking(move || game::pack_replay(&record)).await {
        Ok(Ok(file)) => ([(header::CONTENT_TYPE, "application/octet-stream"), (header::CACHE_CONTROL, "no-store")], file).into_response(),
        _ => refuse(StatusCode::INTERNAL_SERVER_ERROR, vec!["The replay could not be made".to_string()]),
    }
}

/// `GET /ws?room=ABCD` joins that room's table. `GET /ws` with no room is for a connection that is about to open one:
/// its first message is `create_room`.
async fn ws_handler(ws: WebSocketUpgrade, State(app): State<AppState>, Query(query): Query<RoomQuery>) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_socket(socket, app, query.room))
}

/// `create_room`: open a room and seat this connection in it as the host, answering `room_created` first. Returns the
/// room, or `None` (after telling the connection why) if there is none: nothing is opened for a color that isn't on the
/// palette, so a refused request leaves nothing behind.
fn create_room(app: &AppState, tx: &Tx, token: &mut Option<String>, name: String, color: Option<String>, delta: bool) -> Option<(RoomCode, Shared)> {
    if color.as_deref().is_some_and(|c| palette_color(c).is_none()) {
        error(tx, "Unknown color");
        return None;
    }
    let (code, room) = match app.open_room() {
        Ok(opened) => opened,
        Err(_) => {
            error(tx, "The server is hosting as many games as it can. Try again in a little while.");
            return None;
        }
    };
    send(tx, &ServerMsg::RoomCreated { code: code.as_str() });
    // A new table has no one in it, so this takes seat 0: the creator is the host. (Nobody else can have the code yet.)
    room.lock().unwrap().handle(tx, token, ClientMsg::Control(Control::Join { name, color, token: None, delta }));
    Some((code, room))
}

/// `start`, from a socket. Building the game (dealing the board above all) can take long enough on a big map to hold up
/// everything else on the thread, so it runs on a blocking thread, and the room is not locked while it does.
async fn start_game(room: &Shared, tx: &Tx, token: Option<&str>) {
    let job = {
        let mut table = room.lock().unwrap();
        match token.and_then(|t| table.seat_of(t)) {
            _ if table.closed => return send(tx, &ServerMsg::Error { message: NO_SUCH_ROOM.into(), code: Some("no_such_room") }),
            Some(me) => table.begin_start(tx, me),
            None => return error(tx, "Join the table first"),
        }
    };
    let Some(job) = job else { return };
    let ticket = job.ticket;
    let built = tokio::task::spawn_blocking(move || job.build())
        .await
        .unwrap_or_else(|_| Err("Something went wrong while setting up the game".to_string()));
    room.lock().unwrap().finish_start(tx, ticket, built);
}

async fn handle_socket(mut socket: WebSocket, app: AppState, asked: Option<String>) {
    // Which room is this connection for? One that came as `?room=CODE` is attached to that room before it says anything.
    // Without a room it belongs to none yet, and `create_room` gives it one. Either way it never changes rooms.
    let mut attached: Option<(RoomCode, Shared)> = None;
    if let Some(code) = asked.as_deref() {
        attached = app.room(code);
        if attached.is_none() {
            // Tell it why, then hang up: a browser can't read the status of a refused upgrade, only that it failed.
            let refusal = ServerMsg::Error { message: NO_SUCH_ROOM.into(), code: Some("no_such_room") };
            if let Ok(text) = serde_json::to_string(&refusal) {
                let _ = socket.send(Message::Text(text)).await;
            }
            let _ = socket.send(Message::Close(None)).await;
            return;
        }
    }

    let (mut sink, mut stream) = socket.split();
    let (tx, mut rx) = unbounded_channel::<Outgoing>();
    // The writer turns what the room has put on the channel into text where that has not been done yet (see `Outgoing`),
    // so the room's lock is not held for it. It sends in the order the room queued, which keeps a seat's `seq`s in order.
    let writer = tokio::spawn(async move {
        while let Some(m) = rx.recv().await {
            let Some(text) = m.into_text() else { continue };
            if sink.send(Message::Text(text)).await.is_err() {
                break;
            }
        }
    });

    let mut token: Option<String> = None;
    while let Some(Ok(msg)) = stream.next().await {
        match msg {
            Message::Text(text) => match serde_json::from_str::<ClientMsg>(&text) {
                Ok(ClientMsg::Control(Control::CreateRoom { name, color, delta })) if attached.is_none() => {
                    attached = create_room(&app, &tx, &mut token, name, color, delta);
                }
                // (Waited for here, so what this connection says next is heard after the game is on the table.)
                // Only this room's lock is taken: another room's game is not waited for.
                Ok(m) => match &attached {
                    // (Waited for here, so what this connection says next is heard after the game is on the table.)
                    Some((_, room)) if matches!(m, ClientMsg::Control(Control::Start)) => start_game(room, &tx, token.as_deref()).await,
                    Some((_, room)) => room.lock().unwrap().handle(&tx, &mut token, m),
                    None => send(&tx, &ServerMsg::Error { message: "Create a room or join one first".into(), code: Some("no_room") }),
                },
                Err(_) => error(&tx, "Unrecognised message"),
            },
            Message::Close(_) => break,
            _ => {}
        }
    }
    if let Some((code, room)) = attached {
        if let Some(t) = token {
            room.lock().unwrap().disconnect(&t, &tx);
        }
        // The last person to leave closes the room. (A connection that never took a seat can end up here too: it only
        // closes a room that is empty.)
        app.rooms.close_if_abandoned(&code, &room);
    }
    writer.abort();
}

/// Best-effort LAN address, found without sending any packets.
fn lan_ip() -> Option<String> {
    let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("192.0.2.1:9").ok()?;
    Some(s.local_addr().ok()?.ip().to_string())
}

/// What the browser may keep of a file in `/assets`. Vite names each of those after a hash of its contents, so a
/// name never changes meaning: a year is as good as forever, and `immutable` stops the browser asking again.
const HASHED_ASSET_CACHE: &str = "public, max-age=31536000, immutable";

/// What the browser may keep of `index.html` and the other files outside `/assets` (the favicon). `no-cache` is "ask
/// first": the browser keeps a copy but checks it is current on every use, which costs a small `304` when it is. That
/// matters for `index.html`, which names this build's hashed files, so a new build must be seen at once.
const PAGE_CACHE: &str = "no-cache";

/// Give a good answer from the static files a cache policy, and say that its encoding depends on what the browser
/// accepts (`Vary`), so a shared cache doesn't hand a brotli body to a client that can't read it. An error (a missing
/// file, say) is left alone: it must not be remembered for a year.
fn with_cache_policy(mut res: Response, policy: &'static str) -> Response {
    if res.status().is_success() || res.status() == StatusCode::NOT_MODIFIED {
        let headers = res.headers_mut();
        headers.insert(header::CACHE_CONTROL, HeaderValue::from_static(policy));
        headers.entry(header::VARY).or_insert(HeaderValue::from_static("accept-encoding"));
    }
    res
}

async fn hashed_asset_headers(res: Response) -> Response {
    with_cache_policy(res, HASHED_ASSET_CACHE)
}

async fn page_headers(res: Response) -> Response {
    with_cache_policy(res, PAGE_CACHE)
}

/// Every route the server has, serving the frontend from `static_dir` for anything else.
///
/// The files are sent as the build left them: `npm run build` writes a `.br` and a `.gz` beside every text file
/// (`web/scripts/precompress.mjs`), and the server sends whichever one the browser accepts, brotli first. A file with
/// no compressed copy (the fonts, the images) is sent as it is, and so is everything if the build didn't compress.
fn router(app: AppState, static_dir: &str) -> Router {
    // `/assets` is only ever hashed files, so a name that isn't there is a plain 404, not the page: the browser must not
    // be given HTML where it asked for a script.
    let assets = Router::new()
        .fallback_service(ServeDir::new(format!("{static_dir}/assets")).precompressed_br().precompressed_gzip())
        .layer(middleware::map_response(hashed_asset_headers));
    // Anything else is a file of the build (`index.html`, the favicon) or one of the app's own addresses
    // (`/changelog`, `/map-editor`, and `/r/ABCD` for a room), which `index.html` answers.
    let pages = Router::new()
        .fallback_service(
            ServeDir::new(static_dir)
                .precompressed_br()
                .precompressed_gzip()
                .fallback(ServeFile::new(format!("{static_dir}/index.html")).precompressed_br().precompressed_gzip()),
        )
        .layer(middleware::map_response(page_headers));
    Router::new()
        .route("/ws", get(ws_handler))
        .route("/api/lobby", get(lobby_info))
        .route("/api/rooms", get(open_rooms))
        .route("/api/played", get(played_game))
        .route("/api/replay", get(replay))
        // A map is small, so this route takes far less than axum's 2 MB default.
        .route("/api/maps", post(upload_map).layer(DefaultBodyLimit::max(MAX_UPLOAD_BYTES)))
        .nest_service("/assets", assets)
        .fallback_service(pages)
        .with_state(app)
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("validate") {
        std::process::exit(validate::run_cli(&args[1..], &mut std::io::stdout(), &mut std::io::stderr()));
    }

    let port: u16 = std::env::var("PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(3000);
    let static_dir = std::env::var("STATIC_DIR").unwrap_or_else(|_| "web/dist".to_string());

    // Built-in maps first, then every good `*.json` in the maps folder. A bad file is logged and skipped.
    let maps_dir = std::env::var("MAPS_DIR").unwrap_or_else(|_| map_loader::DEFAULT_MAPS_DIR.to_string());
    let maps = maps::shared_with_builtins();
    let folder = map_loader::load_dir(std::path::Path::new(&maps_dir), &maps);
    let folder_summary = folder.summary(std::path::Path::new(&maps_dir));
    // Rooms are opened by the people who connect (`create_room`), each with its own copy of these maps and its own clock
    // (see `AppState::open_room`).
    let app = router(AppState::new(maps.clone()), &static_dir);

    let listener = tokio::net::TcpListener::bind(("0.0.0.0", port))
        .await
        .unwrap_or_else(|e| panic!("could not listen on port {port}: {e}"));

    println!("Settoria LAN server running");
    println!("  Maps:           {}", maps::ids(&maps).join(", "));
    println!("  Maps folder:    {maps_dir}: {folder_summary}");
    println!("  This computer:  http://localhost:{port}");
    // Inside a container the address found by `lan_ip` is the container's own, so `ADVERTISE_HOST` can name the real one.
    let advertised = std::env::var("ADVERTISE_HOST").ok().map(|h| h.trim().to_string()).filter(|h| !h.is_empty());
    if let Some(ip) = advertised.or_else(lan_ip) {
        println!("  Other devices:  http://{ip}:{port}");
    }
    if !std::path::Path::new(&static_dir).join("index.html").exists() {
        println!("  (!) No frontend found in '{static_dir}'. Run: cd web && npm install && npm run build");
    }
    axum::serve(listener, app).await.unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map_def::{MapDef, PlayerRange};
    use crate::maps::MapSource;
    use serde_json::{json, Value};
    use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};

    /// A browser at the table: what the server sends it, and its seat token. Messages go through
    /// `Room::handle` exactly as they do from a socket, parsed from JSON the way the socket parses them.
    struct Client {
        tx: Tx,
        rx: UnboundedReceiver<Outgoing>,
        token: Option<String>,
    }

    impl Client {
        fn new() -> Client {
            let (tx, rx) = unbounded_channel();
            Client { tx, rx, token: None }
        }

        fn say(&mut self, room: &mut Room, msg: Value) {
            let msg: ClientMsg = serde_json::from_str(&msg.to_string()).expect("a message the server understands");
            room.handle(&self.tx, &mut self.token, msg);
        }

        /// `say`, to a room that is shared: only its own lock is taken, as `handle_socket` does.
        fn say_in(&mut self, room: &Shared, msg: Value) {
            self.say(&mut room.lock().unwrap(), msg);
        }

        /// Everything the server has sent since the last time, oldest first.
        fn heard(&mut self) -> Vec<Value> {
            let mut out = vec![];
            while let Ok(m) = self.rx.try_recv() {
                // What the writer task would send: text, or what the room left it to write.
                let text = m.into_text().expect("a message that can be written");
                out.push(serde_json::from_str(&text).expect("the server sends JSON"));
            }
            out
        }

        /// The error messages the server has sent since the last time.
        fn errors(&mut self) -> Vec<String> {
            self.heard().iter().filter(|m| m["type"] == "error").map(|m| m["message"].as_str().unwrap().to_string()).collect()
        }

        /// The most recent message of this type since the last time.
        fn latest(&mut self, kind: &str) -> Option<Value> {
            self.heard().into_iter().rev().find(|m| m["type"] == kind)
        }
    }

    /// A room with these players seated, the first being the host. Whatever they heard while joining is dropped.
    fn table(names: &[&str]) -> (Room, Vec<Client>) {
        let mut room = Room::default();
        let mut clients = vec![];
        for name in names {
            let mut c = Client::new();
            c.say(&mut room, json!({ "type": "join", "name": name }));
            clients.push(c);
        }
        for c in &mut clients {
            c.heard();
        }
        (room, clients)
    }

    fn add_map(room: &Room, id: &str, def: MapDef) {
        room.maps.write().unwrap().insert(id, MapSource::Upload, def).expect("a fresh id");
    }

    fn trio() -> MapDef {
        let mut def = builtin::flower();
        def.name = "Trio".into();
        def.players = PlayerRange { min: 3, max: 4 };
        def
    }

    fn ids(maps: &Value) -> Vec<&str> {
        maps.as_array().unwrap().iter().map(|m| m["id"].as_str().unwrap()).collect()
    }

    /// Where the first map added after the built-in ones sits in the lobby's list.
    const FIRST_ADDED: usize = builtin::BUILTIN_MAPS.len();

    /// What a client that joins hears, in order: its token, the maps, the lobby.
    fn join_and_hear(room: &mut Room, name: &str, delta: bool) -> (Client, Vec<Value>) {
        let mut client = Client::new();
        client.say(room, json!({ "type": "join", "name": name, "delta": delta }));
        let heard = client.heard();
        (client, heard)
    }

    fn kinds(heard: &[Value]) -> Vec<&str> {
        heard.iter().map(|m| m["type"].as_str().unwrap()).collect()
    }

    #[test]
    fn the_maps_are_sent_once_when_a_player_joins_and_the_lobby_does_not_carry_them() {
        let mut room = Room::default();
        let (mut ada, heard) = join_and_hear(&mut room, "Ada", false);
        assert_eq!(kinds(&heard), ["welcome", "maps", "setting_specs", "terrain_specs", "lobby"]);
        let maps = &heard[1]["maps"];
        assert_eq!(ids(maps), builtin::ids_then(&[]));
        let earth = &maps[1];
        assert_eq!(earth["name"], "Earth");
        assert_eq!((earth["hexes"].as_u64(), earth["players_min"].as_u64(), earth["players_max"].as_u64()), (Some(81), Some(2), Some(15)));
        assert_eq!(earth["builtin"], true);
        assert!(earth.get("recommended_settings").is_none());
        let usa = &maps[2];
        assert_eq!(usa["name"], "USA");
        assert_eq!((usa["hexes"].as_u64(), usa["players_min"].as_u64(), usa["players_max"].as_u64()), (Some(140), Some(2), Some(15)));
        assert_eq!(usa["builtin"], true);
        let lobby = &heard[4];
        assert_eq!(lobby["map"], "standard");
        assert_eq!(lobby["setting_specs"], heard[2]["specs"], "the lobby carries the same table the seat was sent after welcome");
        assert!(lobby.get("terrain_specs").is_none(), "the table of terrains is sent once, apart from the lobby");
        assert_eq!(heard[3]["specs"], serde_json::to_value(TERRAIN_SPECS).unwrap());
        assert!(lobby.get("maps").is_none(), "the lobby names the chosen map and nothing more of them");

        // Every change to the lobby after that is sent without them, to a seat that asks for patches and to one that doesn't.
        let (mut bo, heard) = join_and_hear(&mut room, "Bo", true);
        assert_eq!(kinds(&heard), ["welcome", "maps", "setting_specs", "terrain_specs", "lobby"], "a seat that asks for patches is sent the maps, the table of settings and a whole lobby to begin with");
        ada.heard();
        for message in [json!({ "type": "set_timer", "mode": "fast" }), json!({ "type": "set_map", "map": "earth" }), json!({ "type": "add_bot" })] {
            ada.say(&mut room, message);
            for heard in [ada.heard(), bo.heard()] {
                assert!(!heard.is_empty());
                assert!(heard.iter().all(|m| m["type"] != "maps" && m.get("maps").is_none()), "{heard:?}");
            }
        }
    }

    #[test]
    fn a_player_who_rejoins_is_sent_the_maps_again() {
        let (mut room, c) = table_with_patches(&["Ada", "Bo"], &["Ada", "Bo"]);
        let token = c[1].token.clone().unwrap();
        let mut again = Client::new();
        again.say(&mut room, json!({ "type": "join", "name": "Bo", "token": token, "delta": true }));
        assert_eq!(kinds(&again.heard()), ["welcome", "maps", "setting_specs", "terrain_specs", "lobby"]);
    }

    #[test]
    fn a_player_who_rejoins_a_game_in_progress_is_sent_the_table_of_settings_though_no_lobby_follows() {
        let (mut room, mut c) = table_with_patches(&["Ada", "Bo"], &["Ada", "Bo"]);
        c[0].say(&mut room, json!({ "type": "start" }));
        let token = c[1].token.clone().unwrap();
        let mut again = Client::new();
        again.say(&mut room, json!({ "type": "join", "name": "Bo", "token": token, "delta": true }));
        let heard = again.heard();
        assert_eq!(kinds(&heard), ["welcome", "maps", "setting_specs", "terrain_specs", "game"], "{heard:?}");
        let specs = heard[2]["specs"].as_array().expect("the table");
        assert_eq!(specs.len(), game::NUM_SETTINGS.len());
        assert_eq!(specs[0], json!({ "key": "points_to_win", "label": "Points to win", "default": 15, "min": 3, "max": 99, "group": "Winning" }));
        // ... and the table of terrains, which the board is drawn from, one row for each.
        let terrains = heard[3]["specs"].as_array().expect("the table of terrains");
        assert_eq!(terrains.len(), terrain::Terrain::ALL.len());
        let desert = terrains.iter().find(|t| t["key"] == "desert").expect("a row for the desert");
        assert_eq!((&desert["has_number"], &desert["resource"], &desert["article_name"]), (&json!(false), &Value::Null, &json!("a desert")));
        assert_eq!(terrains.iter().find(|t| t["key"] == "hills").unwrap()["resource"], 0);
    }

    /// What a client that asks for patches does with a lobby message (web/src/useGame.ts does the same).
    fn apply_lobby(held: &mut Value, msg: &Value) {
        match msg["type"].as_str() {
            Some("lobby") => *held = msg.clone(),
            Some("lobby_patch") => patch::apply(held, msg["ops"].as_array().expect("a patch has ops")),
            _ => {}
        }
    }

    /// The parts of a lobby that every seat sees alike (`you` is each seat's own).
    fn shared_lobby(lobby: &Value) -> Value {
        json!({ "players": lobby["players"], "timer": lobby["timer"], "settings": lobby["settings"], "map": lobby["map"] })
    }

    /// Ada asks for patches and Bo doesn't. After something changed: what Ada was sent, which is checked to leave
    /// her lobby, kept up with patches alone, the same as the whole lobby that Bo is sent.
    fn lobby_after(ada: &mut Client, bo: &mut Client, held: &mut Value) -> Vec<Value> {
        let heard = ada.heard();
        for m in &heard {
            apply_lobby(held, m);
        }
        let whole = bo.latest("lobby").expect("a seat that doesn't ask is sent the whole lobby every time");
        assert_eq!(shared_lobby(held), shared_lobby(&whole), "Ada's lobby is not the real one");
        heard
    }

    #[test]
    fn a_seat_that_asks_for_patches_is_sent_what_changed_in_the_lobby_and_no_more() {
        let mut room = Room::default();
        let (mut ada, heard) = join_and_hear(&mut room, "Ada", true);
        let mut held = heard.iter().find(|m| m["type"] == "lobby").expect("a whole lobby to begin with").clone();
        let mut bo = Client::new();
        bo.say(&mut room, json!({ "type": "join", "name": "Bo" }));

        // Bo sits down: the list of seats got longer, so it is sent whole
        let heard = lobby_after(&mut ada, &mut bo, &mut held);
        assert_eq!(kinds(&heard), ["lobby_patch"], "{heard:?}");
        assert_eq!(heard[0]["ops"].as_array().unwrap().len(), 1, "{heard:?}");
        assert_eq!(heard[0]["ops"][0][0], json!(["players"]));

        // one thing changes: one op, and the seat that doesn't ask is sent the whole lobby as ever
        ada.say(&mut room, json!({ "type": "set_timer", "mode": "fast" }));
        let heard = lobby_after(&mut ada, &mut bo, &mut held);
        assert_eq!(kinds(&heard), ["lobby_patch"]);
        assert_eq!(heard[0]["ops"], json!([[["timer"], "fast"]]));

        // a change that changes nothing says nothing to Ada
        ada.say(&mut room, json!({ "type": "set_timer", "mode": "fast" }));
        assert!(lobby_after(&mut ada, &mut bo, &mut held).is_empty());

        // a rule: only the field that moved
        let mut rules = Settings::default();
        rules.points_to_win = 10;
        ada.say(&mut room, json!({ "type": "set_settings", "settings": serde_json::to_value(rules).unwrap() }));
        let heard = lobby_after(&mut ada, &mut bo, &mut held);
        assert_eq!(heard[0]["ops"], json!([[["settings", "points_to_win"], 10]]));

        // a rule the server refuses (one number against another): the error, and the whole lobby again to the host
        // even when it asks for patches, so its form goes back to the values that stand
        let mut refused = rules;
        refused.starting_settlements = 3;
        refused.max_settlements = 2;
        ada.say(&mut room, json!({ "type": "set_settings", "settings": serde_json::to_value(refused).unwrap() }));
        let heard = ada.heard();
        assert_eq!(kinds(&heard), ["error", "lobby"], "{heard:?}");
        assert_eq!(heard[1]["settings"]["max_settlements"], 5);
        bo.heard();
        held = heard[1].clone();

        ada.say(&mut room, json!({ "type": "set_map", "map": "earth" }));
        let heard = lobby_after(&mut ada, &mut bo, &mut held);
        assert_eq!(heard[0]["ops"], json!([[["map"], "earth"]]));

        ada.say(&mut room, json!({ "type": "add_bot" }));
        let heard = lobby_after(&mut ada, &mut bo, &mut held);
        assert_eq!(kinds(&heard), ["lobby_patch"]);
        assert_eq!(held["players"].as_array().unwrap().len(), 3);

        // a game in between: the lobby that comes after it is sent whole, not as a change to the one before it
        ada.say(&mut room, json!({ "type": "start" }));
        assert!(room.game.is_some(), "{:?}", ada.errors());
        ada.heard();
        bo.heard();
        room.game.as_mut().unwrap().phase = Phase::GameOver;
        ada.say(&mut room, json!({ "type": "reset" }));
        let heard = ada.heard();
        assert_eq!(kinds(&heard), ["lobby"], "{heard:?}");
    }

    #[test]
    fn the_host_can_choose_any_map_the_server_has_and_everyone_sees_it() {
        let (mut room, mut c) = table(&["Ada", "Bo"]);
        add_map(&room, "user:trio", trio());
        c[0].say(&mut room, json!({ "type": "set_map", "map": "user:trio" }));
        for client in &mut c {
            let lobby = client.latest("lobby").expect("everyone is told");
            assert_eq!(lobby["map"], "user:trio");
        }
        // a map added later is listed for whoever joins after it
        let (_late, heard) = join_and_hear(&mut room, "Cy", false);
        let maps = &heard.iter().find(|m| m["type"] == "maps").expect("the maps")["maps"];
        assert_eq!(ids(maps), builtin::ids_then(&["user:trio"]));
        let trio = &maps[FIRST_ADDED];
        assert_eq!((trio["name"].as_str(), trio["builtin"].as_bool(), trio["players_min"].as_u64()), (Some("Trio"), Some(false), Some(3)));
        // and a built-in one again
        c[0].say(&mut room, json!({ "type": "set_map", "map": "earth" }));
        assert_eq!(c[1].latest("lobby").unwrap()["map"], "earth");
    }

    #[test]
    fn an_unknown_map_is_refused_with_a_message_and_nothing_changes() {
        let (mut room, mut c) = table(&["Ada", "Bo"]);
        for bad in ["atlantis", "Earth", "", " earth", "user:trio", "../maps/earth"] {
            c[0].say(&mut room, json!({ "type": "set_map", "map": bad }));
            let errors = c[0].errors();
            assert_eq!(errors.len(), 1, "{bad:?}: {errors:?}");
            assert!(errors[0].contains("There is no map called"), "{bad:?}: {errors:?}");
            assert_eq!(room.map, "standard", "{bad:?}");
            assert!(c[1].heard().is_empty(), "{bad:?}: the others needn't be told about a refused request");
        }
        // an enormous id isn't echoed back in full
        c[0].say(&mut room, json!({ "type": "set_map", "map": "x".repeat(100_000) }));
        let errors = c[0].errors();
        assert!(errors.len() == 1 && errors[0].len() < 120, "{}", errors[0].len());
    }

    #[test]
    fn only_the_host_chooses_the_map_and_only_before_the_game_starts() {
        let (mut room, mut c) = table(&["Ada", "Bo"]);
        // a guest is told off for the host's job whether or not the map exists (so it can't be used to probe)
        for map in ["earth", "atlantis"] {
            c[1].say(&mut room, json!({ "type": "set_map", "map": map }));
            let errors = c[1].errors();
            assert!(errors.len() == 1 && errors[0].contains("host"), "{map}: {errors:?}");
        }
        assert_eq!(room.map, "standard");
        // someone who hasn't joined at all
        let mut stranger = Client::new();
        stranger.say(&mut room, json!({ "type": "set_map", "map": "earth" }));
        assert!(stranger.errors()[0].contains("Join the table first"));

        c[0].say(&mut room, json!({ "type": "start" }));
        assert!(room.game.is_some());
        c[0].heard();
        c[0].say(&mut room, json!({ "type": "set_map", "map": "earth" }));
        assert!(c[0].errors()[0].contains("already started"));
        assert_eq!(room.map, "standard");
    }

    #[test]
    fn fifteen_players_can_sit_and_a_sixteenth_is_turned_away() {
        let (mut room, mut c) =
            table(&["Ada", "Bo", "Cy", "Di", "Ed", "Flo", "Gus", "Hal", "Ivy", "Jo", "Kai", "Lu", "Mo", "Ned", "Oz"]);
        assert_eq!(room.seats.len(), 15);
        let colors: std::collections::HashSet<_> = room.seats.iter().map(|s| s.color).collect();
        assert_eq!(colors.len(), 15, "everyone gets a color of their own");

        let mut late = Client::new();
        late.say(&mut room, json!({ "type": "join", "name": "Late" }));
        let errors = late.errors();
        assert!(errors.len() == 1 && errors[0].contains("table is full") && errors[0].contains("15"), "{errors:?}");
        assert_eq!(room.seats.len(), 15);

        // Standard is a 2 to 4 player board, so the host has to choose a bigger map first
        c[0].say(&mut room, json!({ "type": "start" }));
        let errors = c[0].errors();
        assert!(errors.len() == 1 && errors[0].contains("for 2 to 4 players") && errors[0].contains("15 are seated"), "{errors:?}");
        assert!(room.game.is_none(), "still in the lobby");

        c[0].say(&mut room, json!({ "type": "set_map", "map": "earth" }));
        c[0].heard();
        c[0].say(&mut room, json!({ "type": "start" }));
        assert!(room.game.is_some(), "started with 15 on Earth");
        let view = c[0].latest("game").expect("a game message")["view"].clone();
        assert_eq!(view["players"].as_array().unwrap().len(), 15);
        assert_eq!(view["order"].as_array().unwrap().len(), 15);
        assert_eq!(view["bank"], json!([54, 54, 54, 54, 54]), "the bank grows with the table");
        assert_eq!(view["deck_left"], 72);
    }

    #[test]
    fn a_map_is_only_started_for_the_players_it_is_meant_for() {
        let (mut room, mut c) = table(&["Ada", "Bo"]);
        add_map(&room, "user:trio", trio());
        c[0].say(&mut room, json!({ "type": "set_map", "map": "user:trio" }));
        c[0].heard();
        c[1].heard();

        c[0].say(&mut room, json!({ "type": "start" }));
        let errors = c[0].errors();
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].contains("for 3 to 4 players") && errors[0].contains("2 are seated"), "{}", errors[0]);
        assert!(room.game.is_none(), "still in the lobby");
        assert_eq!(room.seats.len(), 2);
        assert!(c[1].heard().is_empty(), "only the host who pressed Start is told");

        // a third player makes it playable
        let mut third = Client::new();
        third.say(&mut room, json!({ "type": "join", "name": "Cy" }));
        c[0].heard();
        c[0].say(&mut room, json!({ "type": "start" }));
        assert!(room.game.is_some(), "started with 3");
        let view = c[0].latest("game").expect("a game message")["view"].clone();
        assert_eq!(view["board"]["map"], "user:trio");
        assert_eq!(view["board"]["hexes"].as_array().unwrap().len(), 7);
        assert!(view["log"].as_array().unwrap().iter().any(|e| e == &json!({ "type": "map_chosen", "map": "user:trio", "name": "Trio" })));
    }

    #[test]
    fn a_suggested_rule_set_is_offered_to_everyone_and_applied_to_no_one() {
        let (mut room, mut c) = table(&["Ada", "Bo"]);
        let mut def = builtin::flower();
        def.name = "Quick".into();
        let mut suggested = Settings::default();
        suggested.points_to_win = 8;
        suggested.friendly_robber = true;
        def.recommended_settings = Some(suggested);
        add_map(&room, "user:quick", def);

        c[0].say(&mut room, json!({ "type": "set_map", "map": "user:quick" }));
        let lobby = c[1].latest("lobby").unwrap();
        assert_eq!(lobby["settings"]["points_to_win"], 15, "choosing the map did not change the rules");
        // the suggestion is in the map's entry in the list, which is what a player joining now is sent
        let (_late, heard) = join_and_hear(&mut room, "Cy", false);
        let maps = &heard.iter().find(|m| m["type"] == "maps").expect("the maps")["maps"];
        let offered = &maps[FIRST_ADDED]["recommended_settings"];
        assert_eq!((offered["points_to_win"].as_u64(), offered["friendly_robber"].as_bool()), (Some(8), Some(true)));
        assert!(maps[0].get("recommended_settings").is_none());

        c[0].heard();
        c[0].say(&mut room, json!({ "type": "start" }));
        let view = c[0].latest("game").unwrap()["view"].clone();
        assert_eq!(view["settings"]["points_to_win"], 15, "the game is played on the host's rules, not the map's");

        // the host can apply them the ordinary way: by sending them as the settings
        let (mut room, mut c) = table(&["Ada", "Bo"]);
        c[0].say(&mut room, json!({ "type": "set_settings", "settings": serde_json::to_value(suggested).unwrap() }));
        assert_eq!(c[1].latest("lobby").unwrap()["settings"]["points_to_win"], 8);
    }

    #[test]
    fn a_game_on_the_standard_map_does_not_announce_it_and_one_on_earth_does() {
        let (mut room, mut c) = table(&["Ada", "Bo"]);
        c[0].say(&mut room, json!({ "type": "start" }));
        let view = c[0].latest("game").unwrap()["view"].clone();
        assert_eq!(view["board"]["map"], "standard");
        assert!(view["board"].get("kind").is_none(), "the old field is gone");
        assert!(!view["log"].as_array().unwrap().iter().any(|e| e["type"] == "map_chosen"));

        let (mut room, mut c) = table(&["Ada", "Bo"]);
        c[0].say(&mut room, json!({ "type": "set_map", "map": "earth" }));
        c[0].say(&mut room, json!({ "type": "start" }));
        let view = c[0].latest("game").unwrap()["view"].clone();
        assert_eq!(view["board"]["map"], "earth");
        assert_eq!(view["board"]["hexes"].as_array().unwrap().len(), 81);
        assert!(view["log"].as_array().unwrap().iter().any(|e| e == &json!({ "type": "map_chosen", "map": "earth", "name": "Earth" })));
    }

    #[test]
    fn the_table_forgets_its_map_when_everyone_leaves() {
        let (mut room, mut c) = table(&["Ada", "Bo"]);
        c[0].say(&mut room, json!({ "type": "set_map", "map": "earth" }));
        assert_eq!(room.map, "earth");
        for client in &mut c {
            let token = client.token.clone().unwrap();
            room.disconnect(&token, &client.tx);
        }
        assert!(room.seats.is_empty());
        assert_eq!(room.map, "standard");
    }

    #[test]
    fn a_rematch_keeps_the_table_on_the_map_it_chose() {
        let (mut room, mut c) = table(&["Ada", "Bo"]);
        c[0].say(&mut room, json!({ "type": "set_map", "map": "earth" }));
        c[0].say(&mut room, json!({ "type": "start" }));
        assert!(room.game.is_some());
        // end the game the way a finished one looks, then both go back to the lobby for a rematch
        room.game.as_mut().unwrap().phase = Phase::GameOver;
        c[0].heard();
        c[0].say(&mut room, json!({ "type": "reset" }));
        c[1].say(&mut room, json!({ "type": "reset" }));
        assert!(room.game.is_none());
        let lobby = c[1].latest("lobby").unwrap();
        assert_eq!(lobby["map"], "earth");
    }

    /// Ada (host), Bo and Cy at a finished game.
    fn finished_game_of_three() -> (Room, Vec<Client>) {
        let (mut room, mut c) = table(&["Ada", "Bo", "Cy"]);
        c[0].say(&mut room, json!({ "type": "start" }));
        assert!(room.game.is_some(), "{:?}", c[0].errors());
        room.game.as_mut().unwrap().phase = Phase::GameOver;
        room.broadcast();
        for client in &mut c {
            client.heard();
        }
        (room, c)
    }

    #[tokio::test]
    async fn anyone_at_the_table_can_download_a_finished_game_and_nobody_else_can() {
        let (room, _c) = finished_game_of_three();
        let guest = room.seats[PlayerId::new(1)].token.clone();
        let room = shared(room);
        for headers in [HeaderMap::new(), bearer("not-a-token")] {
            assert_eq!(answer(played_game_of(room.clone(), headers)).await.0, StatusCode::UNAUTHORIZED);
        }
        let (status, body) = answer(played_game_of(room.clone(), bearer(&guest))).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["map"]["hexes"].as_array().unwrap().len(), 19);
        assert_eq!(body["settings"]["points_to_win"], 15);
    }

    #[tokio::test]
    async fn a_game_still_being_played_cannot_be_downloaded() {
        let (mut room, mut c) = table(&["Ada", "Bo"]);
        c[0].say(&mut room, json!({ "type": "start" }));
        let token = room.seats[HOST].token.clone();
        let (status, body) = answer(played_game_of(shared(room), bearer(&token))).await;
        assert_eq!(status, StatusCode::CONFLICT, "{body}");
    }

    #[tokio::test]
    async fn anyone_at_the_table_can_download_the_replay_of_a_finished_game_and_nobody_else_can() {
        let (room, _clients) = finished_game_of_three();
        let guest = room.seats[PlayerId::new(1)].token.clone();
        let room = shared(room);
        for headers in [HeaderMap::new(), bearer("0123456789abcdef")] {
            assert_eq!(answer(replay_of(room.clone(), headers).await).await.0, StatusCode::UNAUTHORIZED);
        }
        let response = replay_of(room.clone(), bearer(&guest)).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()[header::CONTENT_TYPE], "application/octet-stream");
        let body = axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap();
        assert_eq!(&body[..4], b"STRP");
    }

    #[tokio::test]
    async fn the_replay_of_a_game_still_being_played_cannot_be_downloaded() {
        let (mut room, mut c) = table(&["Ada", "Bo"]);
        c[0].say(&mut room, json!({ "type": "start" }));
        let token = room.seats[HOST].token.clone();
        let (status, body) = answer(replay_of(shared(room), bearer(&token)).await).await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert!(body["issues"].is_array(), "{body}");
    }

    #[test]
    fn going_back_to_the_lobby_moves_only_the_one_who_asked() {
        let (mut room, mut c) = finished_game_of_three();
        c[1].say(&mut room, json!({ "type": "reset" }));
        let heard = c[1].heard();
        assert!(heard.iter().all(|m| m["type"] != "error"), "{heard:?}");
        assert!(room.game.is_some(), "the game is kept for those still at the results");
        let lobby = heard.iter().rev().find(|m| m["type"] == "lobby").expect("Bo is in the lobby").clone();
        assert_eq!((lobby["you"].as_u64(), lobby_names(&lobby)), (Some(0), vec!["Bo".to_string()]));
        assert!(c[0].latest("lobby").is_none(), "Ada is not moved");
        assert!(c[2].latest("lobby").is_none(), "Cy is not moved");
        assert!(room.seats.iter().all(|s| s.tx.is_some()), "nobody loses a seat");

        // Asking again changes nothing.
        c[1].say(&mut room, json!({ "type": "reset" }));
        assert!(c[1].errors().is_empty());
        assert!(room.game.is_some());

        // Ada comes back and joins Bo, who is host because he came first.
        c[0].say(&mut room, json!({ "type": "reset" }));
        let lobby = c[0].latest("lobby").expect("Ada is in the lobby");
        assert_eq!((lobby["you"].as_u64(), lobby_names(&lobby)), (Some(1), vec!["Bo".to_string(), "Ada".to_string()]));
        let lobby = c[1].latest("lobby").expect("Bo sees Ada arrive");
        assert_eq!(lobby_names(&lobby), ["Bo", "Ada"]);
        assert!(c[2].latest("lobby").is_none());

        // Cy is the last: now the table is a lobby for all three, in the order they came back.
        c[2].say(&mut room, json!({ "type": "reset" }));
        assert!(room.game.is_none());
        assert_eq!(seat_names(&room), ["Bo", "Ada", "Cy"]);
        for (client, you) in c.iter_mut().zip([1, 0, 2]) {
            let lobby = client.latest("lobby").expect("everyone is in the lobby");
            assert_eq!((lobby["you"].as_u64(), lobby_names(&lobby)), (Some(you), vec!["Bo".to_string(), "Ada".to_string(), "Cy".to_string()]));
        }
    }

    #[test]
    fn those_at_the_results_stay_there_while_others_use_the_lobby() {
        let (mut room, mut c) = finished_game_of_three();
        c[1].say(&mut room, json!({ "type": "reset" }));
        c[0].heard();
        c[2].heard();

        // Bo is host of the lobby and can change what it holds; Ada and Cy still hear only of the game.
        c[1].say(&mut room, json!({ "type": "set_map", "map": "earth" }));
        assert!(c[1].errors().is_empty());
        assert_eq!(room.map, "earth");
        assert!(c[0].latest("lobby").is_none() && c[2].latest("lobby").is_none());

        // Someone still at the results can't do the host's things, and a new game waits for them.
        c[0].say(&mut room, json!({ "type": "set_map", "map": "standard" }));
        assert!(c[0].errors()[0].contains("lobby"));
        assert_eq!(room.map, "earth");
        c[1].say(&mut room, json!({ "type": "start" }));
        let errors = c[1].errors();
        assert!(errors.len() == 1 && errors[0].contains("Ada") && errors[0].contains("Cy"), "{errors:?}");
        assert!(room.game_over());

        // Seats can't change while the game is held.
        c[1].say(&mut room, json!({ "type": "add_bot" }));
        assert_eq!(c[1].errors().len(), 1);
        assert_eq!(room.seats.len(), 3);
    }

    #[test]
    fn the_table_becomes_a_lobby_when_the_last_one_still_at_the_results_leaves() {
        let (mut room, mut c) = finished_game_of_three();
        c[0].say(&mut room, json!({ "type": "reset" }));
        c[1].say(&mut room, json!({ "type": "reset" }));
        assert!(room.game.is_some());
        // Cy closes the page instead of going back.
        room.disconnect(c[2].token.as_deref().unwrap(), &c[2].tx);
        assert!(room.game.is_none());
        assert_eq!(seat_names(&room), ["Ada", "Bo"]);
        let lobby = c[1].latest("lobby").expect("Bo is told");
        assert_eq!(lobby_names(&lobby), ["Ada", "Bo"]);
    }

    #[test]
    fn a_host_who_goes_back_first_hosts_the_next_game_and_can_start_it_once_all_are_back() {
        let (mut room, mut c) = finished_game_of_three();
        c[2].say(&mut room, json!({ "type": "reset" }));
        c[0].say(&mut room, json!({ "type": "reset" }));
        c[1].say(&mut room, json!({ "type": "reset" }));
        assert!(room.game.is_none());
        // Cy came back first, so Cy is the host now.
        c[0].say(&mut room, json!({ "type": "start" }));
        assert!(c[0].errors()[0].contains("Only the host"));
        c[2].say(&mut room, json!({ "type": "start" }));
        assert!(c[2].errors().is_empty());
        assert!(room.game.is_some());
        assert!(!room.game_over());
    }

    #[test]
    fn a_game_that_is_not_over_cannot_be_left() {
        let (mut room, mut c) = table(&["Ada", "Bo"]);
        c[0].say(&mut room, json!({ "type": "start" }));
        c[0].heard();
        c[0].say(&mut room, json!({ "type": "reset" }));
        assert!(c[0].errors()[0].contains("isn't over"));
        assert!(room.game.is_some());
    }

    #[test]
    fn the_old_map_names_still_work_as_ids_on_the_wire() {
        // A browser that predates the map list sends the same strings it always did.
        let (mut room, mut c) = table(&["Ada", "Bo"]);
        for map in ["earth", "standard"] {
            c[0].say(&mut room, json!({ "type": "set_map", "map": map }));
            assert_eq!(room.map, map);
        }
    }

    #[test]
    fn a_map_that_vanishes_before_start_is_a_message_not_a_crash() {
        // (nothing removes maps yet; this is the guard for when something does)
        let (mut room, mut c) = table(&["Ada", "Bo"]);
        room.map = "gone".into();
        c[0].say(&mut room, json!({ "type": "start" }));
        assert!(c[0].errors()[0].contains("no longer available"));
        assert!(room.game.is_none());
    }

    // ---------------- POST /api/maps ----------------

    /// A map that is good as it stands: the example in `examples/maps/archipelago.json`.
    const GOOD_MAP: &str = include_str!("../examples/maps/archipelago.json");

    /// The example map with its name changed.
    fn good_map_named(name: &str) -> String {
        let mut v: Value = serde_json::from_str(GOOD_MAP).unwrap();
        v["name"] = json!(name);
        v.to_string()
    }

    fn shared(room: Room) -> Shared {
        Arc::new(Mutex::new(room))
    }

    fn bearer(token: &str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(header::AUTHORIZATION, format!("Bearer {token}").parse().unwrap());
        headers
    }

    /// Call the upload handler the way the router does, and read its answer.
    async fn post_map(room: &Shared, headers: HeaderMap, body: impl Into<Bytes>) -> (StatusCode, Value) {
        answer(upload_map_to(room.clone(), headers, Ok(body.into())).await).await
    }

    /// An answer from a handler: its status and its JSON body.
    async fn answer(response: Response) -> (StatusCode, Value) {
        let status = response.status();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).expect("every answer is JSON"))
    }

    fn map_ids(room: &Shared) -> Vec<String> {
        let maps = room.lock().unwrap().maps.clone();
        maps::ids(&maps)
    }

    #[test]
    fn the_router_can_be_built() {
        // axum panics when a router is put together wrongly (overlapping routes, say), so build it once
        let _ = router(AppState::new(maps::shared_with_builtins()), "web/dist");
    }

    #[test]
    fn the_upload_limit_is_the_size_of_a_map_file() {
        assert_eq!(MAX_UPLOAD_BYTES, 256 * 1024);
    }

    #[tokio::test]
    async fn the_host_can_upload_a_map_and_the_lobby_shows_it_at_once() {
        let (room, mut c) = table(&["Ada", "Bo"]);
        let tokens: Vec<String> = c.iter().map(|c| c.token.clone().unwrap()).collect();
        let room = shared(room);

        let (status, body) = post_map(&room, bearer(&tokens[0]), GOOD_MAP).await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
        assert_eq!((body["id"].as_str(), body["name"].as_str()), (Some("archipelago"), Some("Archipelago")));
        assert!(body["warnings"].is_array());
        assert_eq!(map_ids(&room), builtin::ids_then(&["archipelago"]));

        // everyone at the table is sent the new map, and only it: not the lobby, and not the list again
        for client in &mut c {
            let heard = client.heard();
            assert_eq!(kinds(&heard), ["map_added"], "{heard:?}");
            let added = &heard[0]["map"];
            assert_eq!((added["id"].as_str(), added["name"].as_str(), added["builtin"].as_bool()), (Some("archipelago"), Some("Archipelago"), Some(false)));
            assert_eq!(added["hexes"], 14);
        }

        // and whoever joins after it is sent it with the others, at the end of the list
        let mut room = room.lock().unwrap();
        let (_late, heard) = join_and_hear(&mut room, "Cy", false);
        let maps = &heard.iter().find(|m| m["type"] == "maps").expect("the maps")["maps"];
        assert_eq!(ids(maps), builtin::ids_then(&["archipelago"]));
        assert_eq!(maps[FIRST_ADDED]["builtin"], false);
    }

    #[tokio::test]
    async fn an_uploaded_map_can_be_chosen_and_played() {
        let (room, mut c) = table(&["Ada", "Bo"]);
        let token = c[0].token.clone().unwrap();
        let room = shared(room);
        let (status, _) = post_map(&room, bearer(&token), GOOD_MAP).await;
        assert_eq!(status, StatusCode::CREATED);
        {
            let mut guard = room.lock().unwrap();
            c[0].say(&mut guard, json!({ "type": "set_map", "map": "archipelago" }));
            c[0].say(&mut guard, json!({ "type": "start" }));
            assert!(guard.game.is_some(), "{:?}", c[0].errors());
        }
        let view = c[0].latest("game").expect("a game message")["view"].clone();
        assert_eq!(view["board"]["map"], "archipelago");
        assert_eq!(view["board"]["hexes"].as_array().unwrap().len(), 14);
    }

    #[tokio::test]
    async fn only_the_host_can_upload() {
        let (room, c) = table(&["Ada", "Bo"]);
        let tokens: Vec<String> = c.iter().map(|c| c.token.clone().unwrap()).collect();
        let room = shared(room);

        // a guest: known, but not the host
        let (status, body) = post_map(&room, bearer(&tokens[1]), GOOD_MAP).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert!(body["issues"][0].as_str().unwrap().contains("host"), "{body}");

        // nobody, or a token the server never gave out, or the wrong kind of header
        let mut basic = HeaderMap::new();
        basic.insert(header::AUTHORIZATION, format!("Basic {}", tokens[0]).parse().unwrap());
        let mut bare = HeaderMap::new();
        bare.insert(header::AUTHORIZATION, tokens[0].parse().unwrap());
        for headers in [HeaderMap::new(), bearer("0000000000000000"), bearer(""), basic, bare] {
            let (status, body) = post_map(&room, headers, GOOD_MAP).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
            assert!(body["issues"].as_array().unwrap().len() == 1);
        }
        assert_eq!(map_ids(&room), builtin::ids_then(&[]), "none of them added anything");

        // the word `Bearer` can be written in any case
        let mut lower = HeaderMap::new();
        lower.insert(header::AUTHORIZATION, format!("bearer {}", tokens[0]).parse().unwrap());
        assert_eq!(post_map(&room, lower, GOOD_MAP).await.0, StatusCode::CREATED);
    }

    #[tokio::test]
    async fn whoever_is_host_now_is_the_host_who_can_upload() {
        // when the host leaves the lobby the next player becomes seat 0, as for every host-only message
        let (mut room, mut c) = table(&["Ada", "Bo"]);
        let tokens: Vec<String> = c.iter().map(|c| c.token.clone().unwrap()).collect();
        room.disconnect(&tokens[0], &c[0].tx);
        c[1].heard();
        let room = shared(room);
        assert_eq!(post_map(&room, bearer(&tokens[0]), GOOD_MAP).await.0, StatusCode::UNAUTHORIZED, "Ada is gone");
        assert_eq!(post_map(&room, bearer(&tokens[1]), GOOD_MAP).await.0, StatusCode::CREATED, "Bo is the host now");
    }

    #[tokio::test]
    async fn a_bad_map_gets_the_list_of_issues_and_adds_nothing() {
        let (room, c) = table(&["Ada"]);
        let token = c[0].token.clone().unwrap();
        let room = shared(room);

        let (status, body) = post_map(&room, bearer(&token), good_map_named(&"n".repeat(100))).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        let issues: Vec<&str> = body["issues"].as_array().unwrap().iter().map(|i| i.as_str().unwrap()).collect();
        assert!(issues.iter().any(|i| i.contains("100 characters")), "{issues:?}");

        // several problems at once are all listed
        let mut v: Value = serde_json::from_str(GOOD_MAP).unwrap();
        v["name"] = json!("two\nlines");
        v["players"] = json!({ "min": 1, "max": 9 });
        let (status, body) = post_map(&room, bearer(&token), v.to_string()).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert!(body["issues"].as_array().unwrap().len() >= 2, "{body}");

        // not a map at all: JSON that doesn't fit, text that isn't JSON, bytes that aren't text
        for junk in [&b"{ nope"[..], b"", b"[]", b"{\"version\":1,\"name\":\"x\",\"hexs\":[]}", &[0xFF, 0xFE, 0x00][..]] {
            let (status, body) = post_map(&room, bearer(&token), junk.to_vec()).await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{junk:?}: {body}");
            assert!(!body["issues"].as_array().unwrap().is_empty(), "{junk:?}");
        }
        assert_eq!(map_ids(&room), builtin::ids_then(&[]));
    }

    #[tokio::test]
    async fn a_map_over_the_size_limit_is_refused_even_if_the_layer_let_it_through() {
        let (room, c) = table(&["Ada"]);
        let token = c[0].token.clone().unwrap();
        let room = shared(room);
        let big = format!("{{\"version\":1,\"name\":\"x\",\"hexes\":[],\"pad\":\"{}\"}}", "x".repeat(MAX_UPLOAD_BYTES));
        let (status, body) = post_map(&room, bearer(&token), big).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert!(body["issues"][0].as_str().unwrap().contains("limited to"), "{body}");
    }

    #[tokio::test]
    async fn a_name_or_id_that_is_taken_gets_a_number() {
        let (room, c) = table(&["Ada"]);
        let token = c[0].token.clone().unwrap();
        let room = shared(room);
        let (_, first) = post_map(&room, bearer(&token), GOOD_MAP).await;
        let (status, second) = post_map(&room, bearer(&token), GOOD_MAP).await;
        assert_eq!(status, StatusCode::CREATED);
        assert_eq!((first["id"].as_str(), first["name"].as_str()), (Some("archipelago"), Some("Archipelago")));
        assert_eq!((second["id"].as_str(), second["name"].as_str()), (Some("archipelago-2"), Some("Archipelago (2)")));
        // a map called Earth doesn't replace Earth
        let (status, third) = post_map(&room, bearer(&token), good_map_named("Earth")).await;
        assert_eq!(status, StatusCode::CREATED);
        assert_eq!((third["id"].as_str(), third["name"].as_str()), (Some("earth-2"), Some("Earth (2)")));
        let maps = room.lock().unwrap().maps.clone();
        assert_eq!(maps::find(&maps, "earth").unwrap().hexes.len(), 81);
    }

    #[tokio::test]
    async fn no_more_than_ten_maps_can_be_uploaded() {
        let (room, c) = table(&["Ada"]);
        let token = c[0].token.clone().unwrap();
        let room = shared(room);
        for i in 0..maps::MAX_UPLOADS {
            let (status, body) = post_map(&room, bearer(&token), good_map_named(&format!("Map {i}"))).await;
            assert_eq!(status, StatusCode::CREATED, "{i}: {body}");
        }
        let (status, body) = post_map(&room, bearer(&token), good_map_named("One too many")).await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert!(body["issues"][0].as_str().unwrap().contains("10"), "{body}");
        assert_eq!(map_ids(&room).len(), builtin::BUILTIN_MAPS.len() + maps::MAX_UPLOADS);
    }

    #[tokio::test]
    async fn an_upload_during_a_game_is_kept_and_does_not_disturb_it() {
        let (mut room, mut c) = table(&["Ada", "Bo"]);
        let token = c[0].token.clone().unwrap();
        c[0].say(&mut room, json!({ "type": "start" }));
        assert!(room.game.is_some());
        c[0].heard();
        c[1].heard();
        let room = shared(room);
        let (status, _) = post_map(&room, bearer(&token), GOOD_MAP).await;
        assert_eq!(status, StatusCode::CREATED);
        assert_eq!(map_ids(&room), builtin::ids_then(&["archipelago"]));
        // the table is told of the map (it is the lobby after the game that lists it), and of nothing else
        for client in &mut c {
            let heard = client.heard();
            assert_eq!(kinds(&heard), ["map_added"], "the game itself is not sent again: {heard:?}");
        }
    }

    // ---- patches -------------------------------------------------------------------------------------

    /// Like `table`, but the players named in `patched` ask for patches when they join.
    fn table_with_patches(names: &[&str], patched: &[&str]) -> (Room, Vec<Client>) {
        let mut room = Room::default();
        let mut clients = vec![];
        for name in names {
            let mut c = Client::new();
            c.say(&mut room, json!({ "type": "join", "name": name, "delta": patched.contains(name) }));
            clients.push(c);
        }
        for c in &mut clients {
            c.heard();
        }
        (room, clients)
    }

    /// What a client that asks for patches does with what it is sent (web/src/patch.ts does the same).
    fn apply_to(view: &mut Value, msg: &Value) {
        match msg["type"].as_str() {
            Some("game") => *view = msg["view"].clone(),
            Some("patch") => {
                patch::apply(view, msg["ops"].as_array().expect("a patch has ops"));
                if let Some(events) = msg["log"].as_array() {
                    let held = view["log_start"].as_u64().unwrap() as usize + view["log"].as_array().unwrap().len();
                    assert_eq!(msg["log_from"].as_u64().unwrap() as usize, held, "the new events follow on from the ones held");
                    let log = view["log"].as_array_mut().unwrap();
                    log.extend(events.iter().cloned());
                    let dropped = log.len().saturating_sub(game::LOG_WINDOW);
                    log.drain(..dropped);
                    let start = view["log_start"].as_u64().unwrap() + dropped as u64;
                    view["log_start"] = json!(start);
                }
            }
            _ => {}
        }
    }

    /// A view with its countdown's `remaining_ms` zeroed and its `sent` count dropped: those are the only things a
    /// patched client's copy may differ in (see `steady_timer` and `stamp_timer`).
    fn without_clock(mut view: Value) -> Value {
        if let Some(clock) = view.get_mut("timer").and_then(Value::as_object_mut) {
            clock.insert("remaining_ms".to_string(), json!(0));
            clock.remove("sent");
        }
        view
    }

    /// The whole view of this seat as the server would build it now.
    fn truth(room: &Room, seat: usize) -> Value {
        let g = room.game.as_ref().expect("a game");
        serde_json::to_value(g.view(PlayerId::new(seat), &room.connected(), &g.longest_roads())).unwrap()
    }

    /// The next move of whoever's turn it is, for as long as it is one this test can make without looking: placing
    /// the opening pieces, rolling and ending the turn. `None` once a roll leads somewhere else (a 7, a volcano).
    fn next_move(room: &Room) -> Option<(usize, Value)> {
        let g = room.game.as_ref()?;
        let me = g.current;
        let legal = g.legal(me);
        let action = match g.phase {
            Phase::Setup => match legal.settlements.first() {
                Some(&vertex) => json!({ "type": "build_settlement", "vertex": vertex }),
                None => json!({ "type": "build_road", "edge": legal.roads[0] }),
            },
            Phase::Roll => json!({ "type": "roll" }),
            Phase::Main | Phase::SpecialBuild => json!({ "type": "end_turn" }),
            _ => return None,
        };
        Some((me.index(), action))
    }

    /// Start the game and play it with `next_move`. The first `patched` clients ask for patches and the rest
    /// don't. After every move each patched client's copy of its view, kept up with patches alone, must be the
    /// view the server would build, and the others must be sent whole views as always.
    /// Returns the size of the first whole view and of the biggest patch.
    fn play_and_compare(room: &mut Room, c: &mut [Client], patched: usize, max_moves: usize) -> (usize, usize) {
        c[0].say(room, json!({ "type": "start" }));
        assert!(room.game.is_some(), "{:?}", c[0].errors());
        let first: Vec<Value> = c.iter_mut().map(|x| x.latest("game").expect("a game message")).collect();
        for (i, m) in first.iter().enumerate() {
            assert!(m["view"]["board"]["hexes"].is_array(), "seat {i} is sent the board to begin with");
            assert_eq!(m.get("seq").is_some(), i < patched, "only seats that ask for patches are numbered");
            if i < patched {
                assert_eq!(m["seq"], 0);
            }
        }
        let whole = first[0].to_string().len();
        let mut views: Vec<Value> = first[..patched].iter().map(|m| m["view"].clone()).collect();
        let mut biggest = 0;
        let mut moves = 0;
        while let Some((who, action)) = next_move(room) {
            c[who].say(room, action);
            let heard: Vec<Vec<Value>> = c.iter_mut().map(|x| x.heard()).collect();
            for m in heard.iter().flatten() {
                assert_ne!(m["type"], "error", "{m}");
            }
            for (i, messages) in heard.iter().enumerate() {
                for m in messages {
                    if i < patched {
                        if m["type"] == "patch" {
                            biggest = biggest.max(m.to_string().len());
                            for op in m["ops"].as_array().unwrap() {
                                assert_ne!(op[0][0], "board", "the board is never patched");
                            }
                            assert!(m.get("view").is_none());
                        }
                        apply_to(&mut views[i], m);
                    } else {
                        assert_eq!(m["type"], "game");
                        assert!(m["view"]["board"].is_object(), "a seat that doesn't ask for patches is sent the board each time");
                        assert!(m.get("seq").is_none());
                    }
                }
            }
            for i in 0..patched {
                assert_eq!(
                    without_clock(views[i].clone()),
                    without_clock(truth(room, i)),
                    "after move {moves}: seat {i}'s patched view is not the real one"
                );
            }
            moves += 1;
            if moves == max_moves {
                break;
            }
        }
        assert!(moves >= 12, "the opening alone is a dozen moves, only {moves} were played");
        (whole, biggest)
    }

    #[test]
    fn a_patched_seat_always_holds_the_real_view_and_a_seat_that_never_asked_is_sent_whole_ones() {
        let (mut room, mut c) = table_with_patches(&["Ada", "Bo", "Cy"], &["Ada", "Bo"]);
        let (whole, biggest) = play_and_compare(&mut room, &mut c, 2, 40);
        assert!(biggest * 4 < whole, "a patch is at most {biggest} bytes, a whole view {whole}");
    }

    #[test]
    fn patches_are_a_small_fraction_of_a_whole_view_on_a_big_map() {
        let (mut room, mut c) = table_with_patches(&["Ada", "Bo", "Cy", "Di"], &["Ada", "Bo", "Cy", "Di"]);
        c[0].say(&mut room, json!({ "type": "set_map", "map": "earth" }));
        c[0].heard();
        let (whole, biggest) = play_and_compare(&mut room, &mut c, 4, 40);
        // A whole view got smaller when the board went over the wire in its short form, and smaller again when it
        // stopped carrying where each player may build (the browser works that out), so what is asked is that
        // a patch is under a fifth of it. (A setup placement used to send the next player's whole list of free
        // corners, some 250 on Earth: that was the biggest patch of the opening.)
        assert!(biggest * 5 < whole, "a patch is at most {biggest} bytes, a whole view {whole}");
    }

    #[test]
    fn an_update_with_nothing_new_says_nothing_to_a_patched_seat() {
        let (mut room, mut c) = table_with_patches(&["Ada", "Bo", "Cy"], &["Ada", "Bo"]);
        c[0].say(&mut room, json!({ "type": "start" }));
        for x in &mut c {
            x.heard();
        }
        room.broadcast();
        assert!(c[0].heard().is_empty() && c[1].heard().is_empty(), "nothing changed, so nothing is sent");
        assert_eq!(c[2].heard().len(), 1, "a seat that didn't ask is sent the view regardless");
    }

    #[test]
    fn a_patched_seat_is_sent_the_whole_view_again_when_it_resyncs_reconnects_or_a_new_game_starts() {
        let (mut room, mut c) = table_with_patches(&["Ada", "Bo"], &["Ada", "Bo"]);
        c[0].say(&mut room, json!({ "type": "start" }));
        for x in &mut c {
            x.heard();
        }

        // it asks, and only it is sent anything
        c[0].say(&mut room, json!({ "type": "resync" }));
        let heard = c[0].heard();
        assert_eq!(heard.len(), 1, "{heard:?}");
        assert_eq!(heard[0]["type"], "game");
        assert_eq!(heard[0]["seq"], 0);
        assert!(heard[0]["view"]["board"].is_object());
        assert!(c[1].heard().is_empty());
        // and the patches after it count on from there
        let (who, action) = next_move(&room).unwrap();
        c[who].say(&mut room, action);
        assert_eq!(c[0].latest("patch").expect("a patch")["seq"], 1);

        // it reconnects (a new connection with the seat's token)
        let token = c[0].token.clone().unwrap();
        let mut again = Client::new();
        again.say(&mut room, json!({ "type": "join", "name": "Ada", "token": token, "delta": true }));
        let heard = again.heard();
        let whole = heard.iter().find(|m| m["type"] == "game").expect("a whole view");
        assert_eq!(whole["seq"], 0);
        assert!(whole["view"]["board"].is_object());

        // the game ends and the next one starts
        c[1].heard();
        room.game = None;
        room.broadcast();
        assert!(again.latest("lobby").is_some() && c[1].latest("lobby").is_some());
        again.say(&mut room, json!({ "type": "start" }));
        for client in [&mut again, &mut c[1]] {
            let m = client.latest("game").expect("a game message");
            assert_eq!(m["seq"], 0);
            assert!(m["view"]["board"].is_object(), "a new game is sent with its board");
        }
    }

    #[test]
    fn resync_before_joining_is_refused_and_in_the_lobby_sends_the_lobby_again() {
        let mut room = Room::default();
        let mut stranger = Client::new();
        stranger.say(&mut room, json!({ "type": "resync" }));
        assert_eq!(stranger.errors(), vec!["Join the table first".to_string()]);
        // (in the lobby, a seat that asks is sent the maps and the whole lobby again, and no one else anything)
        let (mut room, mut c) = table_with_patches(&["Ada", "Bo"], &["Ada", "Bo"]);
        c[0].say(&mut room, json!({ "type": "resync" }));
        let heard = c[0].heard();
        assert_eq!(kinds(&heard), ["maps", "lobby"], "{heard:?}");
        assert!(c[1].heard().is_empty());
    }

    #[test]
    fn the_log_goes_out_by_number_and_a_long_game_keeps_the_same_window_as_a_whole_view() {
        let (mut room, mut c) = table_with_patches(&["Ada", "Bo"], &["Ada", "Bo"]);
        c[0].say(&mut room, json!({ "type": "start" }));
        let mut view = c[0].latest("game").unwrap()["view"].clone();
        c[1].heard();
        // a few hundred events, a few at a time, pushes events off the front of the window
        for round in 0..120 {
            let g = room.game.as_mut().unwrap();
            for _ in 0..(1 + round % 4) {
                g.push_log_for_test(LogEvent::LongestRoadLost);
            }
            room.broadcast();
            for m in c[0].heard() {
                apply_to(&mut view, &m);
            }
            c[1].heard();
        }
        let real = truth(&room, 0);
        assert_eq!(view["log"], real["log"]);
        assert_eq!(view["log_start"], real["log_start"]);
        assert_eq!(view["log"].as_array().unwrap().len(), game::LOG_WINDOW);
        assert!(view["log_start"].as_u64().unwrap() > 0, "the window has slid");
    }

    #[test]
    fn a_countdown_that_runs_as_the_client_expects_is_not_sent_again() {
        let clock = |remaining_ms: u64, player: u64| json!({ "timer": { "kind": "turn", "player": player, "remaining_ms": remaining_ms, "total_ms": 90_000 } });
        let sent_at = Instant::now();
        let now = sent_at + Duration::from_millis(10_000);

        // 10 s later it has 80 s left, which is where the client has counted to: not sent, and the baseline stays
        let mut next = clock(80_100, 1);
        assert_eq!(steady_timer(&clock(90_000, 1), &mut next, sent_at, now), sent_at);
        assert_eq!(next, clock(90_000, 1));
        let mut ops = vec![];
        patch::diff(&clock(90_000, 1), &next, &mut ops);
        assert!(ops.is_empty());

        // a bonus put time back on it: sent
        let mut next = clock(85_000, 1);
        assert_eq!(steady_timer(&clock(90_000, 1), &mut next, sent_at, now), now);
        assert_eq!(next, clock(85_000, 1));

        // someone else's clock, or one that started or stopped: sent
        let mut next = clock(80_000, 2);
        assert_eq!(steady_timer(&clock(90_000, 1), &mut next, sent_at, now), now);
        assert_eq!(next, clock(80_000, 2));
        let mut next = json!({ "timer": null });
        assert_eq!(steady_timer(&clock(90_000, 1), &mut next, sent_at, now), now);
        assert_eq!(next, json!({ "timer": null }));
        let mut next = clock(90_000, 1);
        assert_eq!(steady_timer(&json!({ "timer": null }), &mut next, sent_at, now), now);
        assert_eq!(next, clock(90_000, 1));
    }

    #[test]
    fn a_countdown_that_starts_again_at_the_same_time_is_still_sent() {
        // Speed mode: the roll countdown starts again at the same time after every roll, so what the client is told is the same
        // number each time. It must still be told something, or its clock runs down to 00:00 and stays there.
        let clock = |remaining_ms: u64| json!({ "timer": { "kind": "auto_roll", "player": 0, "remaining_ms": remaining_ms, "total_ms": 10_000 } });
        let t0 = Instant::now();
        let mut synced = Synced { shared: Arc::new(json!({})), own: clock(9_999), seq: 1, log_end: 0, timer_at: t0, timer_sent: 0 };

        // a build 5 s in: the client has counted to there by itself, so nothing is said about the timer
        let mut next = clock(5_000);
        let (at, sent) = sync_timer(&synced, &mut next, t0 + Duration::from_millis(5_000));
        let mut ops = vec![];
        patch::diff(&synced.own, &next, &mut ops);
        assert!(ops.is_empty(), "{ops:?}");
        assert_eq!((at, sent), (t0, 0));

        // every roll after that: the same 9 999 ms, and the client has to restart its countdown
        for round in 1..=3u64 {
            let now = t0 + Duration::from_millis(10_000 * round);
            let mut next = clock(9_999);
            let (at, sent) = sync_timer(&synced, &mut next, now);
            let mut ops = vec![];
            patch::diff(&synced.own, &next, &mut ops);
            assert_eq!(ops, vec![json!([["timer", "sent"], round])], "roll {round}");
            synced.own = next;
            synced.timer_at = at;
            synced.timer_sent = sent;
        }

        // and a clock that has gone has nothing to stamp
        let mut next = json!({ "timer": null });
        let (_, sent) = sync_timer(&synced, &mut next, t0 + Duration::from_millis(90_000));
        assert_eq!((next, sent), (json!({ "timer": null }), 3));
    }

    /// One move by whoever has to act, at random among the legal ones, and now and then cards from the bank into the
    /// current hand so that games get somewhere. It is what `play_random` does in the rules' own tests (private to
    /// them), a little shorter: the point here is to put the game in many different states.
    fn random_step(g: &mut Game, rng: &mut impl Rng) {
        use rand::seq::SliceRandom;
        use types::{Res, Resource};
        let p = g.current;
        match g.phase {
            Phase::GameOver => {}
            Phase::Setup => {
                let l = g.legal(p);
                let action = if g.setup_vertex.is_some() {
                    Action::BuildRoad { edge: *l.roads.choose(rng).unwrap() }
                } else if let Some(&vertex) = l.cities.choose(rng) {
                    Action::BuildCity { vertex }
                } else {
                    Action::BuildSettlement { vertex: *l.settlements.choose(rng).unwrap() }
                };
                g.apply(p, action).unwrap();
            }
            Phase::Roll => {
                for _ in 0..3 {
                    let r = *Resource::ALL.choose(rng).unwrap();
                    if g.bank[r] > 0 {
                        g.bank[r] -= 1;
                        g.players[p].hand[r] += 1;
                    }
                }
                g.apply(p, Action::Roll).unwrap();
            }
            Phase::Discard => {
                for (q, k) in g.discards.clone() {
                    let (mut cards, mut left) = (Res::ZERO, k);
                    while left > 0 {
                        let r = *Resource::ALL.choose(rng).unwrap();
                        if g.players[q].hand[r] > cards[r] {
                            cards[r] += 1;
                            left -= 1;
                        }
                    }
                    g.apply(q, Action::Discard { cards }).unwrap();
                }
            }
            Phase::MoveRobber => {
                let hex = *g.legal(p).hexes.choose(rng).unwrap();
                g.apply(p, Action::MoveRobber { hex }).unwrap();
            }
            Phase::VolcanoPick => {
                let q = g.next_picker().unwrap();
                let open: Vec<Resource> = Resource::ALL.iter().copied().filter(|&r| g.bank[r] > 0).collect();
                g.apply(q, Action::VolcanoPick { resource: *open.choose(rng).unwrap() }).unwrap();
            }
            Phase::Steal => {
                let victim = *g.steal_candidates.choose(rng).unwrap();
                g.apply(p, Action::Steal { victim }).unwrap();
            }
            Phase::RoadBuilding => {
                let edge = *g.legal(p).roads.choose(rng).unwrap();
                g.apply(p, Action::BuildRoad { edge }).unwrap();
            }
            // (a mini-turn in the Special Build Phase, which tables of 5 or more have: this one is simply ended)
            Phase::SpecialBuild => g.apply(p, Action::EndTurn).unwrap(),
            Phase::Main => {
                let l = g.legal(p);
                let r = *Resource::ALL.choose(rng).unwrap();
                let s = *Resource::ALL.choose(rng).unwrap();
                // (an action that turns out to be illegal is simply refused, which changes nothing and sends nothing)
                let action = match rng.gen_range(0..16) {
                    0 => l.cities.choose(rng).map(|&vertex| Action::BuildCity { vertex }),
                    1 => l.walls.choose(rng).map(|&vertex| Action::BuildWall { vertex }),
                    2..=3 => l.settlements.choose(rng).map(|&vertex| Action::BuildSettlement { vertex }),
                    4..=5 => l.roads.choose(rng).map(|&edge| Action::BuildRoad { edge }),
                    6 => l.bridges.choose(rng).map(|&edge| Action::BuildBridge { edge }),
                    7 => Some(Action::BuyDev),
                    8 => Some(Action::PlayKnight),
                    9 => Some(Action::PlayRoadBuilding),
                    10 => Some(Action::PlayYearOfPlenty { a: r, b: s }),
                    11 => Some(Action::PlayMonopoly { resource: r }),
                    12 => Some(Action::BankTrade { give: r, get: s }),
                    13 => {
                        let (mut give, mut want) = (Res::ZERO, Res::ZERO);
                        give[r] = 1;
                        want[s] = 1;
                        Some(Action::OfferTrade { give, want })
                    }
                    _ => Some(Action::EndTurn),
                };
                if let Some(action) = action {
                    let _ = g.apply(p, action);
                }
                // Whoever else has an offer to answer answers it, now yes and now no, and the offerer sometimes goes through with a yes.
                for t in g.trades.clone() {
                    for q in PlayerId::range(g.n).filter(|&q| q != p) {
                        let _ = g.apply(q, Action::RespondTrade { id: t.id, accept: rng.gen_bool(0.5) });
                    }
                    let _ = g.apply(p, if rng.gen_bool(0.5) { Action::ConfirmTrade { id: t.id, with: PlayerId::new(rng.gen_range(0..g.n)) } } else { Action::CancelTrade { id: t.id } });
                }
            }
        }
    }

    /// Whole games played at random through a room, with people who ask for patches, one who doesn't, one who drops out
    /// and comes back, and a bot (which has no connection, so no view is built for it). After every move every
    /// connected seat must hold the real view: patched ones by patches alone, the other by being sent it whole.
    #[test]
    fn patched_seats_hold_the_real_view_through_whole_random_games() {
        let mut rng = rand::thread_rng();
        let (mut finished, mut moves_total) = (0, 0);
        for game_no in 0..24 {
            let (mut room, mut c) = table_with_patches(&["Ada", "Bo", "Cy"], &["Ada", "Bo"]);
            c[0].say(&mut room, json!({ "type": "add_bot" }));
            room.timer = TimerMode::VeryFast;
            room.settings = Settings { points_to_win: 5 + game_no as u8 % 4, bridges: game_no % 2 == 0, harbourmaster: game_no % 3 == 0, city_walls: game_no % 4 == 0, friendly_robber: game_no % 2 == 1, ..Settings::default() };
            if game_no % 5 == 0 {
                room.map = "earth".to_string();
            }
            c[0].say(&mut room, json!({ "type": "start" }));
            assert!(room.game.is_some(), "{:?}", c[0].errors());
            // what each client holds: the patched ones (seats 0 and 1) from the first whole view on, by patches alone
            let mut views: Vec<Option<Value>> = c.iter_mut().map(|x| x.latest("game").map(|m| m["view"].clone())).collect();
            let mut last_seq: Vec<u64> = vec![0; 3];
            let base = Instant::now();
            let mut fake = 0u64;
            let mut dropped: Option<(usize, usize)> = None;
            for step in 0..800 {
                let g = room.game.as_mut().unwrap();
                if g.phase == Phase::GameOver {
                    finished += 1;
                    break;
                }
                // a seat drops out for a while and a new connection takes it back (it is sent the whole view again)
                if step == 60 {
                    let token = c[1].token.clone().unwrap();
                    room.disconnect(&token, &c[1].tx);
                    dropped = Some((1, step + 25));
                }
                if let Some((seat, back)) = dropped {
                    if step == back {
                        let token = c[seat].token.clone().unwrap();
                        c[seat] = Client::new();
                        c[seat].say(&mut room, json!({ "type": "join", "name": "Bo", "token": token, "delta": true }));
                        views[seat] = c[seat].latest("game").map(|m| m["view"].clone());
                        last_seq[seat] = 0;
                        dropped = None;
                    }
                }
                let g = room.game.as_mut().unwrap();
                if rng.gen_bool(0.04) {
                    fake += 1500;
                    room.tick_at(base + Duration::from_secs(fake));
                } else if rng.gen_bool(0.01) {
                    c[0].say(&mut room, json!({ "type": "resync" }));
                    views[0] = c[0].latest("game").map(|m| m["view"].clone());
                    last_seq[0] = 0;
                } else {
                    random_step(g, &mut rng);
                    room.broadcast();
                }
                moves_total += 1;
                for i in 0..3 {
                    let connected = room.seats[PlayerId::new(i)].tx.is_some();
                    // (a step can broadcast more than once, so it is the last whole view that is the real one)
                    let mut whole_seen: Option<Value> = None;
                    for m in c[i].heard() {
                        assert!(connected || m["type"] != "patch", "seat {i} is away and was sent {m}");
                        match (i != 2, m["type"].as_str()) {
                            (true, Some("patch")) => {
                                assert_eq!(m["seq"].as_u64().unwrap(), last_seq[i] + 1, "seat {i}: patches arrive in order, none skipped");
                                last_seq[i] += 1;
                            }
                            (true, Some("game")) => last_seq[i] = m["seq"].as_u64().unwrap(),
                            (false, Some("game")) => {
                                assert!(m.get("seq").is_none() && m["view"]["board"].is_object());
                                whole_seen = Some(m["view"].clone());
                            }
                            _ => {}
                        }
                        if i != 2 {
                            if let Some(view) = views[i].as_mut() {
                                apply_to(view, &m);
                            }
                        }
                    }
                    if let Some(view) = whole_seen {
                        assert!(without_clock(view) == without_clock(truth(&room, i)), "game {game_no}, step {step}: seat {i}'s whole view is not the real one");
                    }
                    if connected && i != 2 {
                        let held = without_clock(views[i].clone().expect("a whole view first"));
                        assert!(held == without_clock(truth(&room, i)), "game {game_no}, step {step}: seat {i}'s patched view is not the real one");
                    }
                }
            }
        }
        assert!(moves_total > 24 * 100, "the games were short: {moves_total} moves in all");
        assert!(finished > 0, "no game was played to the end");
    }

    #[test]
    fn a_seat_is_sent_its_own_cards_and_only_its_own_whoever_else_is_at_the_table() {
        // What every seat shares is built and diffed once, but each seat must be sent what it would be if it were alone:
        // its own hand and cards, in a view that is one flat object, as it has always been.
        let (mut room, mut c) = table_with_patches(&["Ada", "Bo", "Cy"], &["Ada", "Bo", "Cy"]);
        c[0].say(&mut room, json!({ "type": "start" }));
        for (i, client) in c.iter_mut().enumerate() {
            let view = client.latest("game").expect("a game message")["view"].clone();
            assert_eq!(view["you"], i);
            assert!(view == truth(&room, i), "seat {i} is sent the real view, whole");
            for field in ["hand", "dev", "dev_new", "vp_you", "dev_played", "ratios", "harbours", "monopoly_locked", "road_building_left", "timer", "board", "log", "log_start"] {
                assert!(view.get(field).is_some(), "{field} is in seat {i}'s view");
            }
            // nothing of how the view is built is on the wire
            for built_from in ["public", "private", "own", "shared"] {
                assert!(view.get(built_from).is_none(), "{built_from}");
            }
        }
    }

    #[test]
    fn a_seat_with_no_connection_is_sent_nothing_and_the_others_carry_on() {
        let (mut room, mut c) = table_with_patches(&["Ada", "Bo", "Cy"], &["Ada", "Bo", "Cy"]);
        c[0].say(&mut room, json!({ "type": "start" }));
        for x in &mut c {
            x.heard();
        }
        let token = c[1].token.clone().unwrap();
        room.disconnect(&token, &c[1].tx);
        assert!(room.seats[PlayerId::new(1)].tx.is_none());
        let told = |c: &mut Client| c.heard().iter().any(|m| m["type"] == "patch");
        assert!(told(&mut c[0]) && told(&mut c[2]), "the others hear that Bo has gone");
        let (who, action) = next_move(&room).expect("a move to make");
        if who != 1 {
            c[who].say(&mut room, action);
            assert!(c[1].heard().is_empty(), "an absent seat is sent nothing");
            assert!(told(&mut c[0]) || told(&mut c[2]));
        }
    }



    // ------------------------------------------------------------------
    // Bots at the table
    // ------------------------------------------------------------------

    fn lobby_names(lobby: &Value) -> Vec<String> {
        lobby["players"].as_array().unwrap().iter().map(|p| p["name"].as_str().unwrap().to_string()).collect()
    }

    fn seat_names(room: &Room) -> Vec<&str> {
        room.seats.iter().map(|s| s.name.as_str()).collect()
    }

    /// The names of the bots at the table, in seat order.
    fn bot_names(room: &Room) -> Vec<&str> {
        room.seats.iter().filter(|s| s.bot).map(|s| s.name.as_str()).collect()
    }

    /// Whether every one of these names is on the bots' list and none is there twice.
    fn from_the_list_once(names: &[&str]) -> bool {
        let distinct: std::collections::HashSet<&&str> = names.iter().collect();
        names.iter().all(|n| bot::NAMES.contains(n)) && distinct.len() == names.len()
    }

    #[test]
    fn the_host_adds_bots_and_the_lobby_shows_them() {
        let (mut room, mut c) = table(&["Ada", "Bo"]);
        c[0].say(&mut room, json!({ "type": "add_bot" }));
        c[0].say(&mut room, json!({ "type": "add_bot" }));
        assert!(c[0].errors().is_empty());

        let lobby = c[1].latest("lobby").expect("everyone is told");
        let names = lobby_names(&lobby);
        assert_eq!(names[..2], ["Ada", "Bo"]);
        let bots: Vec<&str> = names[2..].iter().map(String::as_str).collect();
        assert_eq!(bots.len(), 2);
        assert!(from_the_list_once(&bots), "bots are named from the list, each once: {bots:?}");
        let flags: Vec<(bool, bool)> =
            lobby["players"].as_array().unwrap().iter().map(|p| (p["bot"].as_bool().unwrap(), p["connected"].as_bool().unwrap())).collect();
        assert_eq!(flags, [(false, true), (false, true), (true, true), (true, true)], "a bot is a bot, and is never away");
        let colors: std::collections::HashSet<&str> = lobby["players"].as_array().unwrap().iter().map(|p| p["color"].as_str().unwrap()).collect();
        assert_eq!(colors.len(), 4, "every bot gets a color of its own");
        assert_eq!(lobby["you"], 1);
        assert_eq!(room.seats.len(), 4);
    }

    #[test]
    fn only_the_host_adds_and_removes_bots_and_only_before_the_game() {
        let (mut room, mut c) = table(&["Ada", "Bo"]);
        c[1].say(&mut room, json!({ "type": "add_bot" }));
        let errors = c[1].errors();
        assert!(errors.len() == 1 && errors[0].contains("host"), "{errors:?}");
        let mut stranger = Client::new();
        stranger.say(&mut room, json!({ "type": "add_bot" }));
        assert!(stranger.errors()[0].contains("Join the table first"));
        assert_eq!(room.seats.len(), 2);

        c[0].say(&mut room, json!({ "type": "add_bot" }));
        c[0].heard();
        c[1].heard();
        c[1].say(&mut room, json!({ "type": "remove_bot", "seat": 2 }));
        let errors = c[1].errors();
        assert!(errors.len() == 1 && errors[0].contains("host"), "{errors:?}");
        stranger.say(&mut room, json!({ "type": "remove_bot", "seat": 2 }));
        assert!(stranger.errors()[0].contains("Join the table first"));
        assert_eq!(room.seats.len(), 3);

        // Only a bot can be taken away: not the host, not another person, not a seat that isn't there.
        for seat in [0, 1, 3, 99] {
            c[0].say(&mut room, json!({ "type": "remove_bot", "seat": seat }));
            let errors = c[0].errors();
            assert!(errors.len() == 1 && errors[0].contains("no bot"), "seat {seat}: {errors:?}");
        }
        assert_eq!(seat_names(&room)[..2], ["Ada", "Bo"]);
        assert_eq!(bot_names(&room).len(), 1);

        c[0].say(&mut room, json!({ "type": "start" }));
        assert!(room.game.is_some(), "two people and a bot make a game");
        c[0].heard();
        c[0].say(&mut room, json!({ "type": "add_bot" }));
        assert!(c[0].errors()[0].contains("already started"));
        c[0].say(&mut room, json!({ "type": "remove_bot", "seat": 2 }));
        assert!(c[0].errors()[0].contains("already started"));
        assert_eq!(room.seats.len(), 3);
    }

    #[test]
    fn bots_count_toward_the_fifteen_seats_and_come_and_go() {
        let (mut room, mut c) = table(&["Ada", "Bo", "Cy"]);
        for _ in 0..12 {
            c[0].say(&mut room, json!({ "type": "add_bot" }));
        }
        assert!(c[0].errors().is_empty());
        assert_eq!(room.seats.len(), 15);
        assert!(from_the_list_once(&bot_names(&room)));
        let colors: std::collections::HashSet<_> = room.seats.iter().map(|s| s.color).collect();
        assert_eq!(colors.len(), 15, "everyone, bots included, has a color of their own");

        c[0].say(&mut room, json!({ "type": "add_bot" }));
        let errors = c[0].errors();
        assert!(errors.len() == 1 && errors[0].contains("full") && errors[0].contains("15"), "{errors:?}");
        let mut late = Client::new();
        late.say(&mut room, json!({ "type": "join", "name": "Late" }));
        let errors = late.errors();
        assert!(errors.len() == 1 && errors[0].contains("table is full"), "{errors:?}");
        assert_eq!(room.seats.len(), 15);

        // Take a bot away from the middle of the table: the seats after it move up, and another bot can sit down.
        c[0].say(&mut room, json!({ "type": "remove_bot", "seat": 5 }));
        assert_eq!(room.seats.len(), 14);
        assert_eq!(bot_names(&room).len(), 11);
        assert!(from_the_list_once(&bot_names(&room)));
        c[0].say(&mut room, json!({ "type": "add_bot" }));
        assert_eq!(room.seats.len(), 15);
        assert!(from_the_list_once(&bot_names(&room)));
        assert_eq!(c[2].latest("lobby").unwrap()["players"].as_array().unwrap().len(), 15);
    }

    #[test]
    fn a_table_of_bots_uses_every_name_once_and_a_name_that_is_freed_comes_back() {
        let (mut room, mut c) = table(&["Ada"]);
        for _ in 0..12 {
            c[0].say(&mut room, json!({ "type": "add_bot" }));
        }
        assert!(c[0].errors().is_empty());
        assert_eq!(room.seats.len(), 13);
        // Twelve bots use twelve of the thirteen names, each once; one name is never drawn.
        let drawn = bot_names(&room);
        assert_eq!(drawn.len(), 12);
        assert!(from_the_list_once(&drawn), "{drawn:?}");
        let spare: Vec<&str> = bot::NAMES.iter().copied().filter(|n| !drawn.contains(n)).collect();
        assert_eq!(spare.len(), 1);

        // Take one away: its name is free again. Only it and the spare name are free, so the next bot has one of them.
        let gone = room.seats[PlayerId::new(3)].name.clone();
        c[0].say(&mut room, json!({ "type": "remove_bot", "seat": 3 }));
        assert!(!seat_names(&room).contains(&gone.as_str()));
        c[0].say(&mut room, json!({ "type": "add_bot" }));
        let next = room.seats[PlayerId::new(12)].name.as_str();
        assert!(next == gone || next == spare[0], "{next}");
    }

    #[test]
    fn a_full_table_of_bots_runs_out_of_names_and_numbers_the_rest() {
        let (mut room, mut c) = table(&["Ada"]);
        for _ in 0..14 {
            c[0].say(&mut room, json!({ "type": "add_bot" }));
        }
        assert!(c[0].errors().is_empty());
        assert_eq!(room.seats.len(), 15);
        // Fourteen bots: all thirteen names (TARS among them), each once, and one numbered bot.
        let bots = bot_names(&room);
        assert_eq!(bots.len(), 14);
        let listed: Vec<&str> = bots.iter().copied().filter(|n| bot::NAMES.contains(n)).collect();
        assert_eq!(listed.len(), 13, "{bots:?}");
        assert!(from_the_list_once(&listed), "{bots:?}");
        assert!(bots.contains(&"TARS"), "{bots:?}");
        assert!(bots.contains(&"Bot 1"), "{bots:?}");
    }

    #[test]
    fn a_bot_never_takes_a_name_a_person_has() {
        let (mut room, mut c) = table(&["Ada", "hal 9000"]);
        for _ in 0..10 {
            c[0].say(&mut room, json!({ "type": "add_bot" }));
        }
        assert!(c[0].errors().is_empty());
        assert_eq!(room.seats.len(), 12);
        let bots = bot_names(&room);
        assert!(from_the_list_once(&bots), "{bots:?}");
        assert!(bots.iter().all(|n| !n.eq_ignore_ascii_case("hal 9000")), "{bots:?}");
    }

    #[test]
    fn a_game_with_bots_lists_them_as_present() {
        let (mut room, mut c) = table(&["Ada"]);
        for _ in 0..3 {
            c[0].say(&mut room, json!({ "type": "add_bot" }));
        }
        c[0].say(&mut room, json!({ "type": "start" }));
        assert!(room.game.is_some());
        let view = c[0].latest("game").expect("a game message")["view"].clone();
        let players = view["players"].as_array().unwrap();
        assert_eq!(players.len(), 4);
        assert!(players.iter().all(|p| p["connected"] == true), "{players:?}");
    }

    #[test]
    fn the_host_is_always_a_person() {
        // Seats: Ada (host), a bot, Bo.
        let (mut room, mut c) = table(&["Ada"]);
        c[0].say(&mut room, json!({ "type": "add_bot" }));
        let mut bo = Client::new();
        bo.say(&mut room, json!({ "type": "join", "name": "Bo" }));
        bo.heard();
        let bot = room.seats[PlayerId::new(1)].name.clone();
        assert_eq!(seat_names(&room), ["Ada", bot.as_str(), "Bo"]);

        // The host leaves: Bo, not the bot, is first now.
        room.disconnect(c[0].token.as_deref().unwrap(), &c[0].tx);
        assert_eq!(seat_names(&room), ["Bo", bot.as_str()]);
        let lobby = bo.latest("lobby").expect("Bo is told");
        assert_eq!(lobby["you"], 0);
        assert_eq!(lobby_names(&lobby), ["Bo", bot.as_str()]);

        // And Bo can do the host's things.
        bo.say(&mut room, json!({ "type": "add_bot" }));
        bo.say(&mut room, json!({ "type": "start" }));
        assert!(bo.errors().is_empty());
        assert!(room.game.is_some());
    }

    #[test]
    fn a_table_with_no_people_left_is_forgotten_bots_and_all() {
        let (mut room, mut c) = table(&["Ada"]);
        c[0].say(&mut room, json!({ "type": "add_bot" }));
        c[0].say(&mut room, json!({ "type": "add_bot" }));
        room.disconnect(c[0].token.as_deref().unwrap(), &c[0].tx);
        assert!(room.seats.is_empty());
        assert!(room.game.is_none());

        // The next person to sit down finds an empty table and is the host.
        let mut bo = Client::new();
        bo.say(&mut room, json!({ "type": "join", "name": "Bo" }));
        let lobby = bo.latest("lobby").unwrap();
        assert_eq!((lobby["you"].as_u64(), lobby_names(&lobby)), (Some(0), vec!["Bo".to_string()]));
    }

    #[test]
    fn the_bots_stay_for_the_next_game_and_the_people_who_left_do_not() {
        // Seats: Ada (host), a bot, Bo.
        let (mut room, mut c) = table(&["Ada"]);
        c[0].say(&mut room, json!({ "type": "add_bot" }));
        let mut bo = Client::new();
        bo.say(&mut room, json!({ "type": "join", "name": "Bo" }));
        let bot = room.seats[PlayerId::new(1)].name.clone();
        c[0].say(&mut room, json!({ "type": "start" }));
        assert!(room.game.is_some());

        // The host drops out mid-game: the seat is kept for them, as for any player.
        room.disconnect(c[0].token.as_deref().unwrap(), &c[0].tx);
        assert_eq!(seat_names(&room), ["Ada", bot.as_str(), "Bo"]);

        // The game ends and Bo takes everyone back to the lobby.
        room.game.as_mut().unwrap().phase = Phase::GameOver;
        bo.heard();
        bo.say(&mut room, json!({ "type": "reset" }));
        assert!(room.game.is_none());
        assert_eq!(seat_names(&room), ["Bo", bot.as_str()], "Ada's seat is gone and Bo, a person, is first, and the bot kept its name");
        let lobby = bo.latest("lobby").expect("Bo is back in the lobby");
        assert_eq!(lobby["you"], 0);
        assert_eq!(lobby["players"][1]["bot"], true);
    }

    #[test]
    fn a_bot_plays_its_turns_when_the_clock_ticks() {
        use rand::rngs::StdRng;
        use rand::SeedableRng;

        let (mut room, mut c) = table(&["Ada"]);
        c[0].say(&mut room, json!({ "type": "add_bot" }));
        c[0].say(&mut room, json!({ "type": "start" }));
        assert!(room.game.is_some());
        c[0].heard();

        // Ada plays her own turns (with the bot's brain, for want of a person) and the server clock plays the bot's.
        let bot_seat = PlayerId::new(1);
        let mut rng = StdRng::seed_from_u64(3);
        let mut now = Instant::now();
        let mut acted = 0;
        for _ in 0..600 {
            now += Duration::from_secs(1);
            let g = room.game.as_mut().unwrap();
            if g.phase == Phase::GameOver {
                break;
            }
            if g.current != HOST {
                acted = 0;
            }
            match bot::choose(g, HOST, acted, &mut rng) {
                Some(action) => {
                    let (ends, on_turn) = (matches!(action, Action::EndTurn), g.current == HOST);
                    g.apply_at(HOST, action, now).expect("a legal move");
                    acted = if ends { 0 } else { acted + u32::from(on_turn) };
                    room.broadcast();
                }
                None => room.tick_at(now),
            }
        }
        let g = room.game.as_ref().unwrap();
        let bot_buildings = g.buildings.iter().flatten().filter(|b| b.owner == bot_seat).count();
        assert!(bot_buildings >= 2, "the bot placed its starting settlements");
        assert!(g.roads.iter().flatten().filter(|&&r| r == bot_seat).count() >= 2, "and its starting roads");
        let rolls: u32 = g.roll_counts.iter().sum();
        assert!(g.phase == Phase::GameOver || rolls >= 5, "the game went on ({rolls} rolls)");
        assert!(c[0].latest("game").is_some(), "the person at the table was sent the game as it changed");
    }

    #[test]
    fn a_bot_never_moves_for_a_person() {
        let (mut room, mut c) = table(&["Ada"]);
        c[0].say(&mut room, json!({ "type": "add_bot" }));
        c[0].say(&mut room, json!({ "type": "start" }));
        assert!(room.game.is_some());
        // Whoever is first, the bot can place its own settlement and road and then it has to wait for Ada.
        let mut now = Instant::now();
        for _ in 0..40 {
            now += Duration::from_secs(1);
            room.tick_at(now);
        }
        let g = room.game.as_ref().unwrap();
        assert_eq!(g.current, HOST, "it is Ada's move, and nobody makes it for her");
        assert!(g.buildings.iter().flatten().all(|b| b.owner != HOST));
        assert!(g.roads.iter().flatten().all(|&r| r != HOST));
        assert!(g.buildings.iter().flatten().count() <= 1);
    }

    // ---------------- rooms ----------------

    fn app() -> AppState {
        AppState::new(maps::shared_with_builtins())
    }

    /// Someone who sends `create_room`, as `handle_socket` answers it: their client, the code and the room.
    fn open(app: &AppState, name: &str) -> (Client, RoomCode, Shared) {
        let mut client = Client::new();
        let (code, room) = create_room(app, &client.tx, &mut client.token, name.to_string(), None, false).expect("a room");
        (client, code, room)
    }

    fn join_room(room: &Shared, name: &str) -> Client {
        let mut client = Client::new();
        client.say_in(room, json!({ "type": "join", "name": name }));
        client
    }

    #[tokio::test]
    async fn creating_a_room_answers_with_its_code_and_seats_the_creator_as_host() {
        let app = app();
        let (mut ada, code, room) = open(&app, "Ada");
        let heard = ada.heard();
        assert_eq!(kinds(&heard), ["room_created", "welcome", "maps", "setting_specs", "terrain_specs", "lobby"], "{heard:?}");
        assert_eq!(heard[0]["code"], code.as_str());
        assert_eq!(heard[5]["you"], 0, "whoever creates the room is the host");
        assert_eq!(code.as_str().len(), 4);
        assert_eq!(room.lock().unwrap().seats.len(), 1);
        // anyone with the code finds it, however it was typed
        for typed in [code.as_str().to_string(), code.as_str().to_lowercase(), format!(" {} ", code)] {
            let (found, _) = app.room(&typed).unwrap_or_else(|| panic!("{typed:?}"));
            assert_eq!(found, code);
        }
        assert!(app.room("").is_none() && app.room("ABCDE").is_none());
    }

    #[tokio::test]
    async fn a_room_that_is_refused_is_not_opened() {
        let app = app();
        let mut c = Client::new();
        assert!(create_room(&app, &c.tx, &mut c.token, "Ada".into(), Some("#123456".into()), false).is_none());
        assert_eq!(c.errors(), vec!["Unknown color".to_string()]);
        assert_eq!(app.rooms.len(), 0, "nothing is left behind");
        assert!(c.token.is_none());
    }

    #[tokio::test]
    async fn a_second_person_joins_the_room_by_its_code_and_is_not_the_host() {
        let app = app();
        let (mut ada, code, _) = open(&app, "Ada");
        ada.heard();
        let (_, room) = app.room(code.as_str()).expect("the room");
        let mut bo = join_room(&room, "Bo");
        let lobby = bo.latest("lobby").expect("a lobby");
        assert_eq!(lobby["you"], 1);
        assert_eq!(lobby["players"].as_array().unwrap().len(), 2);
        assert_eq!(ada.latest("lobby").unwrap()["players"].as_array().unwrap().len(), 2, "the host sees them arrive");
    }

    #[tokio::test]
    async fn two_rooms_are_two_separate_tables() {
        let app = app();
        let (mut ada, a, room_a) = open(&app, "Ada");
        let (mut bo, b, room_b) = open(&app, "Bo");
        assert_ne!(a, b);
        let mut cy = join_room(&room_a, "Cy");
        for c in [&mut ada, &mut bo, &mut cy] {
            c.heard();
        }

        // Ada's choices are Ada's table's: Bo, host of the other one, hears nothing and keeps the old timer
        ada.say_in(&room_a, json!({ "type": "set_timer", "mode": "fast" }));
        assert_eq!(ada.latest("lobby").unwrap()["timer"], "fast");
        assert!(bo.heard().is_empty());
        assert_eq!((room_a.lock().unwrap().seats.len(), room_b.lock().unwrap().seats.len()), (2, 1));

        // Cy has a seat in room A only: Cy's token means nothing in B
        cy.say_in(&room_b, json!({ "type": "set_timer", "mode": "slow" }));
        assert!(cy.errors()[0].contains("Join the table first"));

        // each room starts its own game
        ada.say_in(&room_a, json!({ "type": "start" }));
        assert!(room_a.lock().unwrap().game.is_some());
        assert!(room_b.lock().unwrap().game.is_none());
        bo.say_in(&room_b, json!({ "type": "add_bot" }));
        bo.say_in(&room_b, json!({ "type": "start" }));
        assert!(room_b.lock().unwrap().game.is_some());
    }

    #[tokio::test]
    async fn a_game_in_progress_does_not_keep_another_room_waiting() {
        let app = app();
        let (_ada, a, room_a) = open(&app, "Ada");
        let (_bo, b, room_b) = open(&app, "Bo");
        let _busy = room_a.lock().unwrap();
        assert!(room_b.try_lock().is_ok(), "a room has a lock of its own");
        // looking rooms up, even the busy one, and opening another, needs only the list
        assert!(app.room(a.as_str()).is_some() && app.room(b.as_str()).is_some());
        assert!(app.open_room().is_ok());
    }

    #[tokio::test]
    async fn a_room_is_removed_when_its_last_person_disconnects_and_not_before() {
        let app = app();
        let (ada, code, room) = open(&app, "Ada");
        let bo = join_room(&room, "Bo");

        let token = ada.token.clone().unwrap();
        room.lock().unwrap().disconnect(&token, &ada.tx);
        assert!(!app.rooms.close_if_abandoned(&code, &room), "Bo is still there");
        assert!(app.room(code.as_str()).is_some());

        let token = bo.token.clone().unwrap();
        room.lock().unwrap().disconnect(&token, &bo.tx);
        assert!(app.rooms.close_if_abandoned(&code, &room));
        assert!(app.room(code.as_str()).is_none(), "the code leads nowhere now");
        assert_eq!(app.rooms.len(), 0);
    }

    #[tokio::test]
    async fn a_room_whose_people_have_all_gone_is_removed_even_in_the_middle_of_a_game() {
        let app = app();
        let (mut ada, code, room) = open(&app, "Ada");
        ada.say_in(&room, json!({ "type": "add_bot" }));
        ada.say_in(&room, json!({ "type": "start" }));
        assert!(room.lock().unwrap().game.is_some());
        // the bot doesn't keep the table going for nobody
        let token = ada.token.clone().unwrap();
        room.lock().unwrap().disconnect(&token, &ada.tx);
        assert!(app.rooms.close_if_abandoned(&code, &room));
        assert!(app.room(code.as_str()).is_none());
    }

    #[tokio::test]
    async fn someone_who_still_holds_a_closed_room_cannot_sit_in_it() {
        let app = app();
        let (ada, code, room) = open(&app, "Ada");
        let token = ada.token.clone().unwrap();
        room.lock().unwrap().disconnect(&token, &ada.tx);
        assert!(app.rooms.close_if_abandoned(&code, &room));

        // a connection that looked the room up a moment before it closed
        let mut late = Client::new();
        late.say_in(&room, json!({ "type": "join", "name": "Late" }));
        let heard = late.heard();
        assert_eq!(heard.len(), 1, "{heard:?}");
        assert_eq!((heard[0]["type"].as_str(), heard[0]["code"].as_str()), (Some("error"), Some("no_such_room")));
        assert!(late.token.is_none());
        assert!(room.lock().unwrap().seats.is_empty());
    }

    #[tokio::test]
    async fn a_connection_that_is_in_a_room_cannot_open_another() {
        let app = app();
        let (mut ada, _, room) = open(&app, "Ada");
        ada.heard();
        ada.say_in(&room, json!({ "type": "create_room", "name": "Ada again" }));
        assert_eq!(ada.errors(), vec!["You are already in a room".to_string()]);
        assert_eq!(app.rooms.len(), 1);
    }

    #[tokio::test]
    async fn only_so_many_rooms_can_be_open() {
        let app = app();
        for _ in 0..rooms::MAX_ROOMS {
            app.open_room().expect("a room under the limit");
        }
        assert!(matches!(app.open_room(), Err(CreateError::Full)));
        let mut c = Client::new();
        assert!(create_room(&app, &c.tx, &mut c.token, "Ada".into(), None, false).is_none());
        assert!(c.errors()[0].contains("as many games as it can"));
    }

    #[tokio::test]
    async fn a_map_uploaded_to_one_room_is_listed_in_that_room_only() {
        let app = app();
        let (ada, _, room_a) = open(&app, "Ada");
        let (_bo, _, room_b) = open(&app, "Bo");
        let token = ada.token.clone().unwrap();

        let (status, body) = post_map(&room_a, bearer(&token), GOOD_MAP).await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
        assert_eq!(map_ids(&room_a), builtin::ids_then(&["archipelago"]));
        assert_eq!(map_ids(&room_b), builtin::ids_then(&[]), "the other room is not told, and has the map's name free");
        // and the token that is the host's in A means nothing to B
        let (status, _) = post_map(&room_b, bearer(&token), GOOD_MAP).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn the_open_lobbies_are_listed_until_their_game_starts() {
        let app = app();
        let (status, body) = answer(open_rooms(State(app.clone())).await).await;
        assert_eq!((status, body), (StatusCode::OK, json!({ "rooms": [] })), "no room is open yet");
        let (mut ada, code_a, room_a) = open(&app, "Ada");
        std::thread::sleep(Duration::from_millis(5)); // so the two rooms have different opening times
        let (_bo, code_b, _room_b) = open(&app, "Bo");
        let (status, body) = answer(open_rooms(State(app.clone())).await).await;
        assert_eq!(status, StatusCode::OK);
        let listed: Vec<&str> = body["rooms"].as_array().unwrap().iter().map(|r| r["code"].as_str().unwrap()).collect();
        assert_eq!(listed, [code_b.as_str(), code_a.as_str()], "the newest room is first: {body}");
        let first = &body["rooms"][0];
        assert_eq!((first["host"].as_str(), first["players"].as_u64(), first["max_players"].as_u64()), (Some("Bo"), Some(1), Some(15)));
        assert_eq!(first["map"], "Standard");
        assert_eq!(first["colors"].as_array().map(Vec::len), Some(1));

        // a game that starts takes its room off the list
        ada.say_in(&room_a, json!({ "type": "add_bot" }));
        ada.say_in(&room_a, json!({ "type": "start" }));
        assert!(room_a.lock().unwrap().game.is_some());
        let (_, body) = answer(open_rooms(State(app.clone())).await).await;
        let listed: Vec<&str> = body["rooms"].as_array().unwrap().iter().map(|r| r["code"].as_str().unwrap()).collect();
        assert_eq!(listed, [code_b.as_str()]);
    }

    #[tokio::test]
    async fn the_http_routes_say_which_room_they_mean() {
        let app = app();
        let (ada, code, _) = open(&app, "Ada");
        let token = ada.token.clone().unwrap();
        let ask = |room: Option<&str>| Query(RoomQuery { room: room.map(str::to_string) });

        // colors taken: in the room named, none with no room, and a 404 for a room that isn't there
        let (status, body) = answer(lobby_info(State(app.clone()), ask(Some(code.as_str()))).await).await;
        assert_eq!((status, body["taken"].as_array().map(Vec::len)), (StatusCode::OK, Some(1)));
        let (status, body) = answer(lobby_info(State(app.clone()), ask(None)).await).await;
        assert_eq!((status, body), (StatusCode::OK, json!({ "taken": [] })));
        let (status, body) = answer(lobby_info(State(app.clone()), ask(Some("ZZZZ"))).await).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert!(body["issues"][0].as_str().unwrap().contains("no room"), "{body}");

        // an upload names its room too
        let upload = |room: Option<&str>| upload_map(State(app.clone()), ask(room), bearer(&token), Ok(Bytes::from(GOOD_MAP)));
        assert_eq!(answer(upload(None).await).await.0, StatusCode::BAD_REQUEST);
        assert_eq!(answer(upload(Some("ZZZZ")).await).await.0, StatusCode::NOT_FOUND);
        assert_eq!(answer(upload(Some(code.as_str())).await).await.0, StatusCode::CREATED);
    }

    // ---- a game being built off the room's lock ----

    #[test]
    fn while_a_game_is_being_built_the_table_is_left_as_it_was_dealt_for() {
        let (mut room, mut c) = table(&["Ada", "Bo"]);
        let tx = c[0].tx.clone();
        let job = room.begin_start(&tx, HOST).expect("a game to build");

        c[0].say(&mut room, json!({ "type": "start" }));
        assert_eq!(c[0].errors(), ["The game has already started"]);
        c[0].say(&mut room, json!({ "type": "add_bot" }));
        assert_eq!(c[0].errors(), ["The game has already started"]);
        let mut late = Client::new();
        late.say(&mut room, json!({ "type": "join", "name": "Cy" }));
        assert_eq!(late.errors(), ["A game is already in progress"]);
        // someone who drops out keeps the seat the game is being made for
        room.disconnect(c[1].token.as_deref().unwrap(), &c[1].tx);
        assert_eq!(room.seats.len(), 2);

        let ticket = job.ticket;
        room.finish_start(&tx, ticket, job.build());
        assert!(room.starting.is_none());
        assert!(room.game.is_some());
        assert!(c[0].latest("game").is_some());
    }

    #[test]
    fn a_game_that_cannot_be_built_leaves_the_table_open() {
        let (mut room, mut c) = table(&["Ada", "Bo", "Cy"]);
        let tx = c[0].tx.clone();
        let ticket = room.begin_start(&tx, HOST).expect("a game to build").ticket;
        room.disconnect(c[2].token.as_deref().unwrap(), &c[2].tx);
        room.finish_start(&tx, ticket, Err("no luck".to_string()));
        assert_eq!(c[0].errors(), ["no luck"]);
        assert!(room.starting.is_none() && room.game.is_none());
        assert_eq!(room.seats.len(), 2, "the one who left gives up the seat");
        c[0].say(&mut room, json!({ "type": "add_bot" }));
        assert!(c[0].errors().is_empty());
    }

    #[test]
    fn a_game_built_for_a_table_everyone_has_left_is_dropped() {
        let (mut room, c) = table(&["Ada", "Bo"]);
        let tx = c[0].tx.clone();
        let job = room.begin_start(&tx, HOST).expect("a game to build");
        for client in &c {
            room.disconnect(client.token.as_deref().unwrap(), &client.tx);
        }
        let ticket = job.ticket;
        room.finish_start(&tx, ticket, job.build());
        assert!(room.game.is_none() && room.starting.is_none());
        assert_eq!(room.seats.len(), 0);
    }

    #[tokio::test]
    async fn start_from_a_socket_builds_the_game_on_a_blocking_thread() {
        let (room, mut c) = table(&["Ada", "Bo"]);
        let room: Shared = Arc::new(Mutex::new(room));
        start_game(&room, &c[1].tx, c[1].token.as_deref()).await;
        assert_eq!(c[1].errors(), ["Only the host can start the game"]);
        start_game(&room, &c[0].tx, c[0].token.as_deref()).await;
        assert!(room.lock().unwrap().game.is_some(), "{:?}", c[0].errors());
        assert!(c[0].latest("game").is_some());
    }
}
