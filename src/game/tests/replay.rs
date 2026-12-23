//! Replays (`replay.rs`): after every step of a game, what a reader rebuilds from the record is what the players were
//! sent. Also the sample file that keeps the browser's reader (web/src/replay.ts) in step with this writer.

use crate::board::Terrain;
use crate::bot;
use crate::game::{pack_replay, Action, Game, Phase, Settings, TimerMode, PALETTE};
use crate::map_def::MapDef;
use crate::patch;
use crate::types::{PlayerId, Res, Resource};
use flate2::read::GzDecoder;
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::io::Read;
use std::time::{Duration, Instant};
use super::support::{all_connected, names, random_resource, P0, P1, P2};

/// The reading side, kept as plain as it can be. It takes the record piece by piece, so that a game can be checked as
/// it is played.
struct Reader {
    at: usize,
    strings: Vec<String>,
    paths: Vec<Value>,
    state: Value,
    log: Vec<Value>,
    frames: u64,
    ms: u64,
}

impl Reader {
    fn byte(&mut self, data: &[u8]) -> u8 {
        self.at += 1;
        data[self.at - 1]
    }

    fn uint(&mut self, data: &[u8]) -> u64 {
        let (mut v, mut shift) = (0, 0);
        loop {
            let b = self.byte(data);
            v |= u64::from(b & 0x7f) << shift;
            shift += 7;
            if b < 0x80 {
                return v;
            }
        }
    }

    fn take(&mut self, data: &[u8], n: usize) -> Vec<u8> {
        self.at += n;
        data[self.at - n..self.at].to_vec()
    }

    fn string(&mut self, data: &[u8]) -> String {
        let id = self.uint(data) as usize;
        if id == self.strings.len() {
            let n = self.uint(data) as usize;
            let s = String::from_utf8(self.take(data, n)).unwrap();
            self.strings.push(s);
        }
        self.strings[id].clone()
    }

    fn path(&mut self, data: &[u8]) -> Value {
        let id = self.uint(data) as usize;
        if id == self.paths.len() {
            let steps = (0..self.uint(data))
                .map(|_| match self.uint(data) {
                    0 => Value::from(self.string(data)),
                    _ => Value::from(self.uint(data)),
                })
                .collect();
            self.paths.push(Value::Array(steps));
        }
        self.paths[id].clone()
    }

    /// `None` is the tag for "removed".
    fn value(&mut self, data: &[u8]) -> Option<Value> {
        Some(match self.byte(data) {
            0 => Value::Null,
            1 => Value::Bool(false),
            2 => Value::Bool(true),
            3 => {
                let z = self.uint(data);
                Value::from((z >> 1) as i64 ^ -((z & 1) as i64))
            }
            4 => Value::from(f64::from_le_bytes(self.take(data, 8).try_into().unwrap())),
            5 => Value::from(self.string(data)),
            6 => Value::Array((0..self.uint(data)).map(|_| self.value(data).unwrap()).collect()),
            7 => Value::Object((0..self.uint(data)).map(|_| (self.string(data), self.value(data).unwrap())).collect()),
            8 => return None,
            tag => panic!("unknown tag {tag}"),
        })
    }

    /// Start on a record: the header and the first snapshot.
    fn new(raw: &[u8]) -> (Value, Reader) {
        let mut r = Reader { at: 0, strings: vec![], paths: vec![], state: Value::Null, log: vec![], frames: 0, ms: 0 };
        let n = r.uint(raw) as usize;
        let header: Value = serde_json::from_slice(&r.take(raw, n)).unwrap();
        r.state = r.value(raw).unwrap();
        // (positions from here on are counted from the end of the header, whose length changes as the game goes on)
        r.at -= header_len(raw);
        (header, r)
    }

    /// Read every frame written since the last call.
    fn catch_up(&mut self, raw: &[u8]) {
        let data = &raw[header_len(raw)..];
        while self.at < data.len() {
            self.ms += self.uint(data);
            let ops: Vec<Value> = (0..self.uint(data))
                .map(|_| {
                    let path = self.path(data);
                    match self.value(data) {
                        Some(value) => json!([path, value]),
                        None => json!([path]),
                    }
                })
                .collect();
            patch::apply(&mut self.state, &ops);
            for _ in 0..self.uint(data) {
                let event = self.value(data).unwrap();
                self.log.push(event);
            }
            self.frames += 1;
        }
    }
}

/// How many bytes of a record are its header (the length and the JSON).
fn header_len(raw: &[u8]) -> usize {
    let (mut n, mut shift, mut i) = (0usize, 0, 0);
    loop {
        n |= usize::from(raw[i] & 0x7f) << shift;
        shift += 7;
        i += 1;
        if raw[i - 1] < 0x80 {
            return i + n;
        }
    }
}

/// What seat `p` is sent right now, apart from the three things a replay carries differently (the board, once; the log,
/// event by event) or not at all (the countdown).
fn real_view(g: &Game, p: PlayerId) -> Value {
    let mut view = serde_json::to_value(g.view(p, &all_connected(g.n), &g.longest_roads())).unwrap();
    let fields = view.as_object_mut().unwrap();
    for skipped in ["board", "log", "log_start", "timer"] {
        fields.remove(skipped);
    }
    view
}

/// The same, out of a rebuilt snapshot.
fn rebuilt_view(state: &Value, p: usize) -> Value {
    let mut view = state.clone();
    let seats = view.as_object_mut().unwrap().remove("seats").unwrap();
    for (key, value) in seats[p].as_object().unwrap() {
        view[key] = value.clone();
    }
    view
}

/// The reader holds the game as it is: every seat's view, and the log.
fn check(g: &Game, r: &mut Reader, when: &str) {
    r.catch_up(&g.replay_so_far().unwrap());
    for p in PlayerId::range(g.n) {
        let (rebuilt, real) = (rebuilt_view(&r.state, p.index()), real_view(g, p));
        if rebuilt != real {
            let mut ops = Vec::new();
            patch::diff(&rebuilt, &real, &mut ops);
            panic!("{when}: seat {}'s rebuilt state differs from the real one by {ops:?}", p.index());
        }
    }
    // The record holds every event; the game keeps only the newest.
    let real_log = serde_json::to_value(&g.log).unwrap();
    let kept = real_log.as_array().unwrap();
    assert_eq!(&r.log[r.log.len() - kept.len()..], &kept[..], "{when}: the log differs");
}

fn colors(n: usize) -> Vec<String> {
    PALETTE.iter().take(n).map(|c| c.to_string()).collect()
}

/// One step of a random game: a countdown running out, a trade, or whatever a bot would do. Cards are slipped from the
/// bank into hands now and then so that games get somewhere (which the next frame records like any other change).
/// Returns the kind of countdown that ran out, if one did.
fn random_step(g: &mut Game, rng: &mut StdRng, now: &mut Instant) -> Option<String> {
    *now += Duration::from_millis(rng.gen_range(10..3000));
    if rng.gen_bool(0.3) && matches!(g.phase, Phase::Main | Phase::SpecialBuild | Phase::Roll) {
        let p = g.current;
        for _ in 0..3 {
            let r = random_resource(rng);
            if g.bank[r] > 0 {
                g.bank[r] -= 1;
                g.players[p].hand[r] += 1;
            }
        }
        // (Outside the rules, so it is noted by hand: the game itself only changes in `apply_at` and `tick`.)
        g.record(*now);
    }
    if rng.gen_bool(0.08) {
        // Long enough for any countdown to be over.
        *now += Duration::from_secs(600);
        let kind = serde_json::to_value(g.view(P0, &all_connected(g.n), &g.longest_roads())).unwrap()["timer"]["kind"].clone();
        return g.tick(*now).then(|| kind.as_str().unwrap_or("?").to_string());
    }
    // Speed mode's dice are the server's: let its countdown run now and then.
    if g.settings.speed && g.phase == Phase::Main && rng.gen_bool(0.15) {
        *now += Duration::from_secs(60);
        return g.tick(*now).then(|| "auto_roll".to_string());
    }
    if g.phase == Phase::Main && rng.gen_bool(0.2) {
        let p = g.current;
        if let Some(t) = g.trades.first().map(|t| (t.id, t.from)) {
            let from = t.1;
            if rng.gen_bool(0.3) {
                let _ = g.apply_at(from, Action::CancelTrade { id: t.0 }, *now);
                return None;
            }
            // See it through: somebody who has the cards accepts, and the proposer confirms.
            let other = PlayerId::new((from.index() + rng.gen_range(1..g.n)) % g.n);
            let want = g.trades[0].want;
            for r in Resource::ALL {
                if g.players[other].hand[r] < want[r] && g.bank[r] >= want[r] {
                    g.bank[r] -= want[r];
                    g.players[other].hand[r] += want[r];
                }
            }
            g.record(*now);
            let _ = g.apply_at(other, Action::RespondTrade { id: t.0, accept: true }, *now);
            let _ = g.apply_at(from, Action::ConfirmTrade { id: t.0, with: other }, *now);
        } else {
            let (mut give, mut want) = (Res::ZERO, Res::ZERO);
            give[random_resource(rng)] = 1;
            want[random_resource(rng)] = 1;
            let _ = g.apply_at(p, Action::OfferTrade { give, want }, *now);
        }
        return None;
    }
    // Ask everyone, starting anywhere (in Speed mode, and for discards, it need not be `current`).
    let start = rng.gen_range(0..g.n);
    for k in 0..g.n {
        let p = PlayerId::new((start + k) % g.n);
        if let Some(action) = bot::choose(g, p, 0, rng) {
            let _ = g.apply_at(p, action, *now);
            break;
        }
    }
    None
}

fn map(json: &str) -> MapDef {
    serde_json::from_str(json).unwrap()
}

/// Play a game at random, checking the record after every step.
fn play_and_check(mut g: Game, seed: u64, steps: usize, timeouts: &mut BTreeSet<String>, events: &mut BTreeSet<String>) -> Game {
    let mut rng = StdRng::seed_from_u64(seed);
    let mut now = Instant::now();
    let (header, mut r) = Reader::new(&g.replay_so_far().unwrap());
    assert_eq!(header["board"], serde_json::to_value(&g.board).unwrap());
    check(&g, &mut r, "at the start");
    for step in 0..steps {
        if g.phase == Phase::GameOver {
            break;
        }
        timeouts.extend(random_step(&mut g, &mut rng, &mut now));
        check(&g, &mut r, &format!("seed {seed}, step {step}, {:?}", g.phase));
    }
    let (header, _) = Reader::new(&g.replay_so_far().unwrap());
    assert_eq!(header["frames"], r.frames - 1, "every frame but the opening one");
    assert_eq!(header["truncated"], false);
    events.extend(r.log.iter().map(|e| e["type"].as_str().unwrap().to_string()));
    g
}

#[test]
fn the_rebuilt_state_matches_the_real_one_after_every_step_of_random_games() {
    let everything = Settings {
        bridges: true,
        harbourmaster: true,
        city_walls: true,
        alchemist: true,
        points_to_win: 8,
        ..Settings::default()
    };
    let mut timeouts = BTreeSet::new();
    let mut events = BTreeSet::new();
    let mut finished = 0;
    let mut games = Vec::new();
    for (seed, n) in [(1, 2), (2, 3), (3, 4)] {
        games.push((seed, Game::try_with_options(names(n), colors(n), TimerMode::Fast, everything, "standard").unwrap(), 1500));
    }
    // Speed mode, the Special Build Phase with a big table, and mist.
    let speed = Settings { speed: true, ..everything };
    games.push((4, Game::try_with_options(names(4), colors(4), TimerMode::Fast, speed, "standard").unwrap(), 800));
    games.push((5, Game::try_with_options(names(6), colors(6), TimerMode::Slow, everything, "earth").unwrap(), 600));
    games.push((6, Game::try_with_options(names(15), colors(15), TimerMode::Normal, everything, "usa").unwrap(), 400));
    let fog = map(include_str!("../../../examples/maps/fog-isles.json"));
    let players = fog.players.min;
    games.push((7, Game::try_with_def(names(players), colors(players), TimerMode::Normal, everything, "fog-isles", &fog).unwrap(), 1200));
    for (seed, game, steps) in games {
        let g = play_and_check(game, seed, steps, &mut timeouts, &mut events);
        if g.phase == Phase::GameOver {
            finished += 1;
            assert!(g.replay().is_some());
        } else {
            assert!(g.replay().is_none(), "a game still being played has no replay to hand out");
        }
    }
    // Volcanoes, gold, diamond mines and ranches: no built-in map has them, so they are put on the standard board. As many
    // such games as it takes for each to have come up, because which do depends on where the boards deal the numbers.
    let wanted = ["lava_flow", "mist_lifted", "gold_picked", "ranch_picked", "diamonds_collected", "trade_completed", "stole", "discarded", "dice_rolled", "won"];
    for seed in 100..130 {
        if wanted.iter().all(|&w| events.contains(w)) {
            break;
        }
        let mut odd = Game::try_with_options(names(3), colors(3), TimerMode::Normal, everything, "standard").unwrap();
        let numbered: Vec<usize> = (0..odd.board.hexes.len()).filter(|&i| odd.board.hexes[i].number.is_some()).collect();
        for (k, terrain) in [Terrain::Volcano, Terrain::Gold, Terrain::DiamondMine, Terrain::Ranch].into_iter().cycle().take(14).enumerate() {
            odd.board.hexes[numbered[k]].terrain = terrain;
        }
        play_and_check(odd, seed, 1200, &mut timeouts, &mut events);
    }
    for w in wanted {
        assert!(events.contains(w), "no game had a `{w}`, so it went unchecked: {events:?}");
    }
    assert!(finished >= 2, "only {finished} games were played to the end");
    assert!(timeouts.len() >= 6, "too few kinds of countdown ran out: {timeouts:?}");
}

#[test]
fn a_record_that_reaches_its_limit_stops_there_and_says_so() {
    let mut g = Game::new(names(2));
    g.limit_replay_for_test(400);
    let mut rng = StdRng::seed_from_u64(9);
    let mut now = Instant::now();
    for _ in 0..200 {
        random_step(&mut g, &mut rng, &mut now);
    }
    let raw = g.replay_so_far().unwrap();
    let (header, mut r) = Reader::new(&raw);
    r.catch_up(&raw);
    assert_eq!(header["truncated"], true);
    assert!(r.frames > 1 && header["frames"] == r.frames - 1, "what was written before the limit can still be read");
}

#[test]
fn an_action_that_is_refused_adds_nothing() {
    let mut g = Game::new(names(2));
    let before = g.replay_so_far().unwrap();
    assert!(g.apply(P1, Action::Roll).is_err());
    assert!(!g.tick(Instant::now()));
    assert_eq!(g.replay_so_far().unwrap(), before);
}

/// The file is what it says, and a long game at a full table stays small. Run with `--nocapture` to see the size.
#[test]
fn a_long_game_at_a_full_table_makes_a_small_file() {
    // Out of reach, so that the game goes on for as long as it is played.
    let settings = Settings { points_to_win: 60, ..Settings::default() };
    let mut g = Game::try_with_options(names(15), colors(15), TimerMode::Fast, settings, "usa").unwrap();
    let mut rng = StdRng::seed_from_u64(11);
    let mut now = Instant::now();
    for _ in 0..10_000 {
        random_step(&mut g, &mut rng, &mut now);
    }
    let raw = g.replay_so_far().unwrap();
    let file = pack_replay(&raw).unwrap();
    let (header, mut r) = Reader::new(&raw);
    r.catch_up(&raw);
    println!("{} frames: {} bytes recorded, {} bytes as a file", r.frames, raw.len(), file.len());
    assert_eq!(&file[..5], b"STRP\x01");
    let mut unpacked = Vec::new();
    GzDecoder::new(&file[5..]).read_to_end(&mut unpacked).unwrap();
    assert_eq!(unpacked, raw);
    assert_eq!(header["truncated"], false);
    assert!(file.len() < 40 * r.frames as usize, "more than 40 bytes a frame: {} for {}", file.len(), r.frames);
}

// ---- the sample shared with the browser's reader ------------------------------------------------

const SAMPLE_FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/web/scripts/replay-golden.strp");
const SAMPLE_JSON: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/web/scripts/replay-golden.json");

/// A small map with nothing left to chance, with a volcano, a gold field, a ranch and a hex under mist.
const SAMPLE_MAP: &str = r#"{
  "version": 1, "name": "Sample Île", "players": { "min": 2, "max": 4 },
  "hexes": [
    { "q": 0, "r": 0, "terrain": "desert" },
    { "q": 1, "r": 0, "terrain": "forest", "number": 8 },
    { "q": -1, "r": 0, "terrain": "hills", "number": 4 },
    { "q": 0, "r": 1, "terrain": "fields", "number": 5 },
    { "q": 0, "r": -1, "terrain": "pasture", "number": 10 },
    { "q": 1, "r": -1, "terrain": "mountains", "number": 9 },
    { "q": -1, "r": 1, "terrain": "volcano", "number": 3 },
    { "q": 2, "r": 0, "terrain": "gold", "number": 11, "mist": true },
    { "q": -2, "r": 0, "terrain": "ranch", "number": 12 }
  ],
  "ports": { "mode": "fixed", "spots": [ { "q": -2, "r": 0, "side": 3, "kind": "any" } ] },
  "robber_start": { "q": 0, "r": 0 }
}"#;

/// A short game in which nothing is left to chance, so that the sample is the same every time. The states it passes
/// through are taken from the views the players are sent, not from the reader above.
fn sample_game() -> (Game, Value) {
    let def = map(SAMPLE_MAP);
    let settings = Settings { points_to_win: 4, harbourmaster: true, city_walls: true, ..Settings::default() };
    let t0 = Instant::now();
    let names = vec!["Ada".to_string(), "Zoë".to_string(), "李".to_string()];
    let mut g = Game::try_build(names, colors(3), TimerMode::Normal, settings, "sample", &def, false, t0).unwrap();
    let mut ms = 0;
    let mut states = vec![sample_state(&g, 0)];
    // Note down the state after a step that should have added exactly one frame.
    macro_rules! step {
        ($wait:expr, |$now:ident| $body:expr) => {{
            ms += $wait;
            let $now = t0 + Duration::from_millis(ms);
            $body;
            let next = sample_state(&g, ms);
            assert_ne!(next["state"], states.last().unwrap()["state"], "line {}: nothing changed", line!());
            states.push(next);
        }};
    }
    macro_rules! act {
        ($p:expr, $action:expr) => {
            step!(700, |now| g.apply_at($p, $action, now).unwrap())
        };
    }

    // Setup: everyone takes the first place open to them.
    // (A starting road reaches the hex under mist, which turns out to be gold, so there is a free pick on the way.)
    while matches!(g.phase, Phase::Setup | Phase::VolcanoPick) {
        let p = g.current;
        let legal = g.legal(p);
        if g.phase == Phase::VolcanoPick {
            act!(g.volcano_picks[0].0, Action::VolcanoPick { resource: Resource::Grain });
        } else if g.setup_vertex.is_some() {
            act!(p, Action::BuildRoad { edge: legal.roads[0] });
        } else {
            act!(p, Action::BuildSettlement { vertex: legal.settlements[0] });
        }
    }
    // A roll (with dice that are named rather than thrown), and a handful of cards for what follows.
    step!(1500, |now| {
        g.roll_dice_as((4, 4));
        g.record(now)
    });
    step!(200, |now| {
        for p in [P0, P1] {
            for r in Resource::ALL {
                g.bank[r] -= 6;
                g.players[p].hand[r] += 6;
            }
        }
        g.record(now)
    });
    let mut give = Res::ZERO;
    give[Resource::Ore] = 1;
    let mut want = Res::ZERO;
    want[Resource::Wool] = 1;
    act!(P0, Action::OfferTrade { give, want });
    let id = g.trades[0].id;
    act!(P1, Action::RespondTrade { id, accept: true });
    act!(P0, Action::ConfirmTrade { id, with: P1 });
    act!(P0, Action::BankTrade { give: Resource::Brick, get: Resource::Grain });
    let edge = g.legal(P0).roads[0];
    act!(P0, Action::BuildRoad { edge });
    // Lava down a corner with a settlement on it.
    step!(2500, |now| {
        let vertex = g.board.hexes[6].vertices[0];
        g.buildings[vertex] = Some(crate::game::Building { owner: P2, city: true });
        g.erupt_with(6, 1);
        g.record(now)
    });
    let vertex = (0..g.buildings.len()).find(|&v| g.buildings[v].is_some_and(|b| b.owner == P0 && !b.city)).unwrap();
    act!(P0, Action::BuildCity { vertex });
    // The city may already have been the winning point.
    if g.phase != Phase::GameOver {
        act!(P0, Action::BuildWall { vertex });
    }
    assert_eq!(g.phase, Phase::GameOver, "the sample should end with a winner, so that it shows the final figures");

    let log = serde_json::to_value(&g.log).unwrap();
    let expected = json!({ "names": ["Ada", "Zoë", "李"], "states": states, "log": log });
    (g, expected)
}

/// One moment of the sample: when, how many events had been logged, and the state as a reader should hold it.
fn sample_state(g: &Game, ms: u64) -> Value {
    let mut state = real_view(g, P0);
    let fields = state.as_object_mut().unwrap();
    for private in ["you", "hand", "dev", "dev_new", "vp_you", "dev_played", "ratios", "harbours", "monopoly_locked", "road_building_left"] {
        fields.remove(private);
    }
    let seats: Vec<Value> = PlayerId::range(g.n).map(|p| serde_json::to_value(g.private_view(p)).unwrap()).collect();
    state["seats"] = Value::Array(seats);
    json!({ "ms": ms, "events": g.log.len(), "state": state })
}

/// The sample files are up to date. After changing the format or what a view holds, write them again with
/// `UPDATE_GOLDEN=1 cargo test replay`, and then run `node scripts/replay-test.mjs` in web/.
#[test]
fn the_sample_the_browser_reads_is_up_to_date() {
    let (g, expected) = sample_game();
    let raw = g.replay().unwrap();
    let (_, mut r) = Reader::new(&raw);
    r.catch_up(&raw);
    let states = expected["states"].as_array().unwrap();
    assert_eq!(r.frames as usize, states.len(), "the opening frame, and one for each step");
    assert_eq!(r.state, states.last().unwrap()["state"]);

    let text = serde_json::to_string(&expected).unwrap() + "\n";
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        std::fs::write(SAMPLE_FILE, pack_replay(&raw).unwrap()).unwrap();
        std::fs::write(SAMPLE_JSON, &text).unwrap();
        return;
    }
    let stale = "the replay sample is out of date: run `UPDATE_GOLDEN=1 cargo test replay`";
    let file = std::fs::read(SAMPLE_FILE).expect(stale);
    let mut written = Vec::new();
    GzDecoder::new(&file[5..]).read_to_end(&mut written).expect(stale);
    assert!(written == raw, "{stale}");
    assert!(std::fs::read_to_string(SAMPLE_JSON).expect(stale) == text, "{stale}");
}
