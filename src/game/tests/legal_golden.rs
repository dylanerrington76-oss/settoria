//! Holds the browser's copy of the legal-move rules (`web/src/legal.ts`) to this side's (`legal.rs`).
//!
//! The same algorithm is written twice, once for the bots and the timeouts and once for the page, which works the lists out
//! itself so that the server need not send them. Nothing in the compiler keeps the two alike, so this writes down, for a
//! few hundred positions on real maps, what a client is sent of the game (just the parts `legal.ts` reads) and what
//! `Game::legal` answers for every seat. `web/scripts/legal-test.mjs` feeds the same positions to `legal.ts` and checks
//! its answers against these.
//!
//! The positions come from a seeded generator, so the file is the same on every run and this test can fail when it is
//! out of date (as `board_wire::golden` does for the board geometry). After a change to the rules on purpose, run
//! `UPDATE_GOLDEN=1 cargo test --release legal_golden`, and change `legal.ts` to match, which the other test checks.
//!
//! What a position holds, by the names the wire uses: `board` (a key into `boards`), `phase`, `current`, `setup_needs`,
//! `robber`, `buildings` as `[corner, owner, city]`, `roads` as `[side, owner]`, `players` as `[roads_left,
//! settlements_left, cities_left, walls_left, vp]`, `damaged`, `walls`, `revealed` (the hexes turned over), the `settings`
//! the rules read, and `legal`: one answer per seat. A board is its hexes as `[q, r, under_mist]` and its bridge sites, as
//! in `board-golden.json`: what the hexes are made of has no bearing on where things may go, and it is dealt at random.

use crate::game::{Building, Game, PALETTE, Phase, Settings, TimerMode};
use crate::map_def::MapDef;
use crate::types::PlayerId;
use rand::rngs::StdRng;
use rand::seq::SliceRandom;
use rand::{Rng, SeedableRng};
use serde_json::{json, Map, Value};
use std::path::Path;
use super::support::{all_connected, names, with};

/// Where the file the browser's test reads lives.
fn golden_path() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("web/scripts/legal-golden.json")
}

/// The settings `legal` reads, as they are on the wire.
const SETTINGS_READ: [&str; 8] =
    ["speed", "bridges", "city_walls", "friendly_robber", "starting_settlements", "starting_cities", "settlement_points", "city_points"];

/// A game on `def` with the things dealt at random put in a known order: the seats, and which hexes are under mist.
/// (The robber starts on the desert, which is dealt at random too; the caller moves it.)
fn start(map: &str, def: &MapDef, n: usize, settings: Settings) -> Game {
    let colors = PALETTE.iter().take(n).map(|c| c.to_string()).collect();
    let mut g = Game::try_with_def(names(n), colors, TimerMode::Normal, settings, map, def).unwrap();
    g.order = PlayerId::range(n).collect();
    g.current = g.order[0];
    g.mist = g.board.hexes.iter().map(|h| h.mist).collect();
    g
}

/// Turn over every hex under mist that has a corner at either end of `edge`, as a road built there does.
fn lift_mist(g: &mut Game, edge: usize) {
    for v in [g.board.edges[edge].a, g.board.edges[edge].b] {
        for h in g.board.vertices[v].hexes.iter() {
            g.mist[h] = false;
        }
    }
}

fn lay_road(g: &mut Game, p: PlayerId, edge: usize) {
    g.roads[edge] = Some(p);
    g.players[p].roads_left -= 1;
    g.invalidate_road_lens();
    lift_mist(g, edge);
}

fn put(g: &mut Game, p: PlayerId, v: usize, city: bool) {
    g.buildings[v] = Some(Building { owner: p, city });
    if city {
        g.players[p].cities_left -= 1;
    } else {
        g.players[p].settlements_left -= 1;
    }
    g.invalidate_road_lens();
}

/// A random hex that is not under mist, for the robber.
fn robber_spot(g: &Game, rng: &mut StdRng) -> usize {
    let open: Vec<usize> = (0..g.board.hexes.len()).filter(|&h| !g.hex_hidden(h)).collect();
    *open.choose(rng).unwrap()
}

/// What a client holds of `g` that `legal.ts` reads, and what `Game::legal` says to each seat.
fn position(g: &Game, key: &str) -> Value {
    let connected = all_connected(g.n);
    let view = serde_json::to_value(g.view(PlayerId::new(0), &connected, &g.longest_roads())).unwrap();
    let sparse = |name: &str, f: fn(usize, &Value) -> Option<Value>| -> Vec<Value> {
        view[name].as_array().unwrap().iter().enumerate().filter_map(|(i, x)| f(i, x)).collect()
    };
    let buildings = sparse("buildings", |v, b| (!b.is_null()).then(|| json!([v, b["owner"], b["city"].as_bool().unwrap() as u8])));
    let roads = sparse("roads", |e, o| (!o.is_null()).then(|| json!([e, o])));
    let players: Vec<Value> = view["players"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| json!([p["roads_left"], p["settlements_left"], p["cities_left"], p["walls_left"], p["vp"]]))
        .collect();
    let revealed: Vec<Value> = view.get("revealed").and_then(Value::as_array).into_iter().flatten().map(|r| r[0].clone()).collect();
    let settings: Map<String, Value> = SETTINGS_READ.iter().map(|k| (k.to_string(), view["settings"][*k].clone())).collect();
    let legal: Vec<Value> = PlayerId::range(g.n)
        .map(|p| {
            let l = g.legal(p);
            json!({ "settlements": l.settlements, "cities": l.cities, "walls": l.walls, "roads": l.roads, "bridges": l.bridges, "hexes": l.hexes })
        })
        .collect();
    json!({
        "board": key,
        "phase": view["phase"],
        "current": view["current"],
        "setup_needs": view["setup_needs"],
        "robber": view["robber"],
        "buildings": buildings,
        "roads": roads,
        "players": players,
        "damaged": view["damaged"],
        "walls": view["walls"],
        "revealed": revealed,
        "settings": settings,
        "legal": legal,
    })
}

/// The board as the golden file holds it: where the hexes are, which are under mist, and where bridges may go.
fn board_entry(g: &Game) -> Value {
    let land = g.board.edges.iter().filter(|e| !e.bridge).count();
    json!({
        "hexes": g.board.hexes.iter().map(|h| json!([h.q, h.r, h.mist as u8])).collect::<Vec<_>>(),
        "bridges": g.board.edges[land..].iter().map(|e| json!([e.a, e.b])).collect::<Vec<_>>(),
    })
}

/// The starting placements, one after another, with a snapshot now and then of what a seat is asked for: a settlement or
/// a city, and the road that goes with it.
fn play_setup(g: &mut Game, rng: &mut StdRng, key: &str, out: &mut Vec<Value>) {
    let total = g.n * g.settings.starting_buildings();
    for idx in 0..total {
        let (round, i) = (idx / g.n, idx % g.n);
        g.setup_idx = idx;
        g.current = g.order[if round % 2 == 0 { i } else { g.n - 1 - i }];
        g.setup_vertex = None;
        let p = g.current;
        let city = g.setup_is_city();
        let l = g.legal(p);
        let Some(&v) = (if city { &l.cities } else { &l.settlements }).choose(rng) else { break };
        if rng.gen_bool(0.3) {
            out.push(position(g, key));
        }
        put(g, p, v, city);
        g.setup_vertex = Some(v);
        if rng.gen_bool(0.3) {
            out.push(position(g, key));
        }
        let road = *g.legal(p).roads.choose(rng).expect("a starting building always has a free side");
        lay_road(g, p, road);
        g.setup_vertex = None;
    }
    g.setup_idx = total;
}

/// One more building, wall or road for a random seat, put on the board as the rules would allow it (without the cards).
fn build_one(g: &mut Game, rng: &mut StdRng) {
    let p = PlayerId::new(rng.gen_range(0..g.n));
    g.phase = Phase::Main;
    g.current = p;
    g.setup_vertex = None;
    let l = g.legal(p);
    match rng.gen_range(0..10) {
        0..=1 => {
            if let Some(&v) = l.settlements.choose(rng) {
                put(g, p, v, false);
            }
        }
        2 => {
            if let Some(&v) = l.cities.choose(rng) {
                g.buildings[v] = Some(Building { owner: p, city: true });
                g.players[p].settlements_left += 1;
                g.players[p].cities_left -= 1;
            }
        }
        3..=7 => {
            if let Some(&e) = l.bridges.choose(rng).filter(|_| rng.gen_bool(0.4)).or_else(|| l.roads.choose(rng)) {
                lay_road(g, p, e);
            }
        }
        8 => {
            if let Some(&v) = l.walls.choose(rng) {
                g.walls.push(v);
                g.players[p].walls_left -= 1;
            }
        }
        _ => {
            // Lava: one of `p`'s cities becomes a settlement on loan, to be repaired before another city is built.
            let cities: Vec<usize> = (0..g.buildings.len()).filter(|&v| matches!(g.buildings[v], Some(b) if b.owner == p && b.city)).collect();
            if let Some(&v) = cities.choose(rng).filter(|_| g.players[p].settlements_left > 0) {
                g.buildings[v] = Some(Building { owner: p, city: false });
                g.walls.retain(|&w| w != v);
                g.damaged.push(v);
                g.players[p].settlements_left -= 1;
                g.players[p].cities_left += 1;
            }
        }
    }
    g.invalidate_road_lens();
}

/// Where the game stands for a snapshot: any phase, any seat to move, the robber anywhere it may be.
fn scene(g: &mut Game, rng: &mut StdRng) {
    g.phase = *[Phase::Main, Phase::Main, Phase::Main, Phase::SpecialBuild, Phase::RoadBuilding, Phase::MoveRobber, Phase::Roll].choose(rng).unwrap();
    g.current = PlayerId::new(rng.gen_range(0..g.n));
    g.robber = robber_spot(g, rng);
}

/// The settings of one game: the rules `legal` reads, varied from game to game.
fn random_settings(rng: &mut StdRng, bridges: bool) -> Settings {
    let (start_settlements, start_cities) = (rng.gen_range(1..=2u8), rng.gen_range(0..=1u8));
    let settings = with(|s| {
        s.speed = rng.gen_bool(0.3);
        s.bridges = bridges;
        s.city_walls = bridges || rng.gen_bool(0.5);
        s.friendly_robber = rng.gen_bool(0.5);
        s.starting_settlements = start_settlements;
        s.starting_cities = start_cities;
        s.max_roads = 15 + start_settlements + start_cities;
        s.settlement_points = rng.gen_range(1..=2);
        s.city_points = rng.gen_range(1..=3);
    });
    settings.validate().expect("settings that are valid");
    settings
}

/// Every position and board of the file, in the order they are written.
fn golden_value() -> Value {
    let mut rng = StdRng::seed_from_u64(2024);
    let mut boards = Map::new();
    let mut positions = vec![];
    // (map id, its definition, seats, games, whether the games have bridges on)
    let flower = |mist: &[usize]| {
        let mut def = crate::builtin::flower();
        for &i in mist {
            def.hexes[i].mist = true;
        }
        def
    };
    let mut games: Vec<(String, MapDef, usize, bool)> = vec![];
    for k in 0..6 {
        games.push(("standard".into(), crate::builtin::builtin("standard").unwrap().clone(), 2 + k % 3, false));
    }
    for mist in [&[1, 4][..], &[2][..], &[1, 3, 5][..], &[6][..], &[1, 2][..], &[3, 4][..]] {
        let key = format!("flower-mist-{}", mist.iter().map(|i| i.to_string()).collect::<Vec<_>>().join("-"));
        games.push((key, flower(mist), 2 + mist.len() % 2, false));
    }
    for k in 0..3 {
        games.push(("earth".into(), crate::builtin::builtin("earth").unwrap().clone(), 2 + k, true));
    }
    for (key, def, n, bridges) in games {
        let map = if key.starts_with("flower") { "flower" } else { key.as_str() };
        let settings = random_settings(&mut rng, bridges);
        let mut g = start(map, &def, n, settings);
        g.robber = robber_spot(&g, &mut rng);
        // Two games on one map share its entry, so one that differs (mist) has a key of its own.
        boards.entry(key.clone()).or_insert_with(|| board_entry(&g));
        // The first few starting placements are snapshotted on the smaller maps; Earth's lists are long.
        let mut setup = vec![];
        play_setup(&mut g, &mut rng, &key, &mut setup);
        positions.extend(setup.into_iter().take(if bridges { 0 } else { 6 }));
        for round in 0..rng.gen_range(24..40) {
            build_one(&mut g, &mut rng);
            if round % 6 == 5 {
                let (phase, current, robber) = (g.phase, g.current, g.robber);
                scene(&mut g, &mut rng);
                positions.push(position(&g, &key));
                (g.phase, g.current, g.robber) = (phase, current, robber);
            }
        }
    }
    json!({ "boards": boards, "positions": positions })
}

/// The file as it is written: one board and one position to a line, so that a change shows up as the line it is.
fn golden_text() -> String {
    let value = golden_value();
    let lines = |key: &str| -> String {
        let items: Vec<String> = match &value[key] {
            Value::Object(m) => m.iter().map(|(k, v)| format!("    {}: {}", serde_json::to_string(k).unwrap(), v)).collect(),
            Value::Array(a) => a.iter().map(|v| format!("    {v}")).collect(),
            _ => unreachable!(),
        };
        items.join(",\n")
    };
    format!("{{\n  \"boards\": {{\n{}\n  }},\n  \"positions\": [\n{}\n  ]\n}}\n", lines("boards"), lines("positions"))
}

/// `web/scripts/legal-golden.json` is what `web/scripts/legal-test.mjs` holds `web/src/legal.ts` to. This keeps it true to
/// `legal.rs`: it fails when the file is out of date, which is when the rules have changed and the browser's copy has not
/// been looked at.
#[test]
fn legal_golden() {
    let now = golden_text();
    assert!(now == golden_text(), "the positions are not the same twice over: something in the generator is not seeded");
    let path = golden_path();
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        std::fs::write(&path, &now).expect("write the golden file");
        return;
    }
    let was = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        was == now,
        "{} is out of date with `Game::legal`. If the rules were changed on purpose, run \
         `UPDATE_GOLDEN=1 cargo test --release legal_golden` and change web/src/legal.ts to match.",
        path.display()
    );
}

/// The generator reaches what it is meant to: every kind of list, in every phase that has one, on boards with mist and
/// bridges. (Otherwise the file could be a pile of empty answers that any `legal.ts` agrees with.)
#[test]
fn legal_golden_covers_the_rules() {
    let value = golden_value();
    let positions = value["positions"].as_array().unwrap();
    let mut seen = std::collections::BTreeMap::<String, usize>::new();
    for p in positions {
        for (seat, l) in p["legal"].as_array().unwrap().iter().enumerate() {
            for (kind, list) in l.as_object().unwrap() {
                if !list.as_array().unwrap().is_empty() {
                    *seen.entry(format!("{} in {}", kind, p["phase"].as_str().unwrap())).or_default() += 1;
                    if p["settings"]["speed"] == true && seat != p["current"].as_u64().unwrap() as usize {
                        *seen.entry("a list for a seat that is not to move (speed)".into()).or_default() += 1;
                    }
                }
            }
        }
        if !p["revealed"].as_array().unwrap().is_empty() {
            *seen.entry("a hex turned over".into()).or_default() += 1;
        }
        if !p["damaged"].as_array().unwrap().is_empty() {
            *seen.entry("a settlement on loan".into()).or_default() += 1;
        }
        if p["settings"]["friendly_robber"] == true && p["phase"] == "move_robber" {
            *seen.entry("the friendly robber".into()).or_default() += 1;
        }
        if p["setup_needs"] == "road" {
            *seen.entry("a road to go with a starting building".into()).or_default() += 1;
        }
    }
    for want in [
        "settlements in setup",
        "cities in setup",
        "roads in setup",
        "settlements in main",
        "cities in main",
        "walls in main",
        "roads in main",
        "bridges in main",
        "settlements in special_build",
        "cities in special_build",
        "roads in special_build",
        "roads in road_building",
        "hexes in move_robber",
        "a list for a seat that is not to move (speed)",
        "a hex turned over",
        "a settlement on loan",
        "the friendly robber",
        "a road to go with a starting building",
    ] {
        assert!(seen.get(want).copied().unwrap_or(0) >= 2, "the positions hold too few cases of {want}: {seen:?}");
    }
}
