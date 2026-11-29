//! Mist: hexes that start face down, the starting-settlement rule, and what a road earns by turning one over.

use crate::board::Terrain;
use crate::game::{Action, Building, COST_BRIDGE, Game, PALETTE, Phase, Settings, TimerMode};
use crate::log_event::LogEvent;
use crate::map_def::HexRef;
use crate::types::{PlayerId, Res, Resource};
use serde_json::json;
use std::time::Instant;
use super::support::{all_connected, deal, into_main, invariants, names, secs, with, P0, P1};

/// The flower map (a desert in the middle, hex 0, and six hexes round it, 1 to 6, hex 1 at (1, 0) and hex 4 across
/// from it) with mist on the hexes listed, for `n` seats, in setup.
fn mist_game_with(mist: &[usize], n: usize, settings: Settings) -> Game {
    let mut def = crate::builtin::flower();
    for &i in mist {
        def.hexes[i].mist = true;
    }
    let colors = PALETTE.iter().take(n).map(|c| c.to_string()).collect();
    Game::try_with_def(names(n), colors, TimerMode::Normal, settings, "flower", &def).unwrap()
}

fn mist_game(mist: &[usize]) -> Game {
    mist_game_with(mist, 2, Settings::default())
}

/// Decide what a hex is, whatever it was dealt as (mist doesn't care).
fn set(g: &mut Game, hex: usize, terrain: Terrain, number: Option<u8>) {
    g.board.hexes[hex].terrain = terrain;
    g.board.hexes[hex].number = number;
}

/// A land road with one end no hex under mist touches and the other end touching one: `(that first end, the road)`.
fn edge_into_mist(g: &Game) -> (usize, usize) {
    for (e, edge) in g.board.edges.iter().enumerate() {
        if edge.bridge {
            continue;
        }
        for (a, b) in [(edge.a, edge.b), (edge.b, edge.a)] {
            if !g.touches_mist(a) && g.touches_mist(b) {
                return (a, e);
            }
        }
    }
    panic!("no road leads into the mist");
}

/// Give `p` a settlement on `v` without going through setup.
fn settle(g: &mut Game, p: PlayerId, v: usize) {
    g.buildings[v] = Some(Building { owner: p, city: false });
    g.players[p].settlements_left -= 1;
}

/// A game with a settlement for P0 at the free end of a road into the mist, P0 to build in the main phase, holding exactly
/// the price of a road. Returns the game and that road.
fn ready_to_build(mist: &[usize]) -> (Game, usize) {
    let mut g = mist_game(mist);
    let (a, e) = edge_into_mist(&g);
    settle(&mut g, P0, a);
    into_main(&mut g, P0, Instant::now());
    deal(&mut g, P0, Res::new(1, 1, 0, 0, 0));
    (g, e)
}

fn lifted(g: &Game) -> Vec<(usize, Terrain, Option<Resource>)> {
    g.log
        .iter()
        .filter_map(|e| match e {
            LogEvent::MistLifted { hex, terrain, card, .. } => Some((*hex, *terrain, *card)),
            _ => None,
        })
        .collect()
}

#[test]
fn mist_hexes_start_face_down_except_the_one_the_robber_stands_on() {
    let g = mist_game(&[1, 2]);
    assert!(g.hex_hidden(1) && g.hex_hidden(2) && !g.hex_hidden(0) && !g.hex_hidden(3));
    assert!(g.revealed().is_empty());

    let mut def = crate::builtin::flower();
    def.hexes[1].mist = true;
    def.hexes[2].mist = true;
    def.robber_start = Some(HexRef { q: 1, r: 0 }); // hex 1
    let colors = PALETTE.iter().take(2).map(|c| c.to_string()).collect();
    let g = Game::try_with_def(names(2), colors, TimerMode::Normal, Settings::default(), "flower", &def).unwrap();
    assert_eq!(g.robber, 1);
    assert!(!g.hex_hidden(1), "the robber's hex is in plain sight");
    assert!(g.hex_hidden(2));
    let seen = g.revealed();
    assert_eq!(seen.len(), 1, "everybody is told what the robber's hex is");
    assert_eq!(seen[0].0, 1);
}

#[test]
fn when_the_only_desert_is_under_mist_the_robber_still_starts_on_a_revealed_hex() {
    let g = mist_game(&[0]);
    assert_eq!(g.robber, 0);
    assert!(!g.hex_hidden(0));
}

#[test]
fn the_board_never_says_what_a_hex_under_mist_is_but_the_view_says_what_was_turned_over() {
    let (mut g, e) = ready_to_build(&[1]);
    set(&mut g, 1, Terrain::Forest, Some(5));
    let before = serde_json::to_value(g.view(P0, &all_connected(2), &g.longest_roads())).unwrap();
    let h = &g.board.hexes[1];
    assert_eq!(before["board"]["hexes"][1], json!([h.q, h.r, "mist", null]));
    assert!(before.get("revealed").is_none(), "nothing turned over yet: nothing sent");

    g.apply(P0, Action::BuildRoad { edge: e }).unwrap();
    let after = serde_json::to_value(g.view(P1, &all_connected(2), &g.longest_roads())).unwrap();
    assert_eq!(after["board"]["hexes"][1], before["board"]["hexes"][1], "the board is the same as ever");
    assert_eq!(after["revealed"], json!([[1, "forest", 5]]), "everybody is told, whoever built the road");
}

#[test]
fn no_starting_settlement_may_touch_a_hex_under_mist() {
    let mut g = mist_game(&[1]);
    let p = g.current;
    let l = g.legal(p);
    assert!(!l.settlements.is_empty());
    let corners = g.board.hexes[1].vertices;
    assert!(l.settlements.iter().all(|v| !corners.contains(v)), "the corners of hex 1 are not offered");
    // The corner is free, and only the mist keeps it from being used.
    let v = corners[0];
    assert!(g.settlement_free(v));
    assert!(g.apply(p, Action::BuildSettlement { vertex: v }).is_err());
    assert_eq!(g.buildings[v], None);
    g.apply(p, Action::BuildSettlement { vertex: l.settlements[0] }).unwrap();
    invariants(&g);
}

#[test]
fn with_mist_on_every_rim_hex_no_corner_is_open_to_a_starting_settlement() {
    // Every corner of the flower touches a rim hex.
    let g = mist_game(&[1, 2, 3, 4, 5, 6]);
    assert!((0..g.buildings.len()).all(|v| !g.setup_spot_free(v)));
    assert!(g.legal(g.current).settlements.is_empty());
}

#[test]
fn a_road_turns_over_the_mist_at_its_end_and_pays_one_card_of_it() {
    let (mut g, e) = ready_to_build(&[1]);
    set(&mut g, 1, Terrain::Forest, Some(5));
    g.apply(P0, Action::BuildRoad { edge: e }).unwrap();
    assert!(!g.hex_hidden(1));
    assert_eq!(g.players[P0].hand, Res::new(0, 1, 0, 0, 0), "the road's price is gone, a lumber came in");
    assert_eq!(g.revealed(), vec![(1, Terrain::Forest, Some(5))]);
    assert_eq!(lifted(&g), vec![(1, Terrain::Forest, Some(Resource::Lumber))]);
    assert_eq!(g.phase, Phase::Main);
    assert_eq!(g.players[P0].stats.dice_income, 0, "a card for exploring is not dice income");
    invariants(&g);
}

#[test]
fn only_the_hexes_at_the_ends_of_the_road_are_turned_over() {
    // Hexes 1 and 4 are on opposite sides of the flower: no road touches both.
    let (mut g, e) = ready_to_build(&[1, 4]);
    set(&mut g, 1, Terrain::Hills, Some(3));
    set(&mut g, 4, Terrain::Fields, Some(9));
    g.apply(P0, Action::BuildRoad { edge: e }).unwrap();
    assert_eq!(g.revealed().len(), 1, "one of the two");
    assert_eq!(g.mist.iter().filter(|&&m| m).count(), 1, "the other is still face down");
}

#[test]
fn a_hex_that_is_already_face_up_is_not_turned_over_again() {
    let (mut g, e) = ready_to_build(&[1]);
    set(&mut g, 1, Terrain::Pasture, Some(4));
    g.apply(P0, Action::BuildRoad { edge: e }).unwrap();
    deal(&mut g, P0, Res::new(1, 1, 0, 0, 0));
    let next = g.legal(P0).roads[0];
    g.apply(P0, Action::BuildRoad { edge: next }).unwrap();
    assert_eq!(g.players[P0].hand, Res::ZERO, "just the price: nothing to turn over");
    assert_eq!(lifted(&g).len(), 1);
}

#[test]
fn a_desert_under_mist_pays_nothing() {
    let (mut g, e) = ready_to_build(&[1]);
    set(&mut g, 1, Terrain::Desert, None);
    g.apply(P0, Action::BuildRoad { edge: e }).unwrap();
    assert_eq!(g.players[P0].hand.total(), 0);
    assert_eq!(lifted(&g), vec![(1, Terrain::Desert, None)]);
    assert!(!g.hex_hidden(1));
    assert_eq!(g.phase, Phase::Main);
}

#[test]
fn an_empty_bank_pays_nothing_but_the_hex_is_still_turned_over() {
    let (mut g, e) = ready_to_build(&[1]);
    set(&mut g, 1, Terrain::Forest, Some(5));
    g.bank[Resource::Lumber] = 0;
    g.apply(P0, Action::BuildRoad { edge: e }).unwrap();
    assert_eq!(g.players[P0].hand[Resource::Lumber], 0);
    assert_eq!(lifted(&g), vec![(1, Terrain::Forest, None)]);
    assert!(!g.hex_hidden(1));
}

#[test]
fn a_bridge_turns_over_mist_too() {
    let colors = || PALETTE.iter().take(2).map(|c| c.to_string()).collect::<Vec<_>>();
    let settings = || with(|s| s.bridges = true);
    // Find a bridge site on Earth and a hex that only its far end touches (the shape of the board doesn't depend on mist).
    let mut def = crate::builtin::earth_def();
    let probe = Game::try_with_def(names(2), colors(), TimerMode::Normal, settings(), "earth", &def).unwrap();
    let robber = probe.robber;
    let (site, a, far) = probe
        .board
        .edges
        .iter()
        .enumerate()
        .filter(|(_, e)| e.bridge)
        .find_map(|(i, e)| {
            let beside_a = &probe.board.vertices[e.a].hexes;
            let far = probe.board.vertices[e.b].hexes.iter().copied().find(|h| !beside_a.contains(h) && *h != robber)?;
            Some((i, e.a, far))
        })
        .expect("Earth has a bridge site whose far end touches a hex of its own");
    def.hexes[far].mist = true;
    let mut g = Game::try_with_def(names(2), colors(), TimerMode::Normal, settings(), "earth", &def).unwrap();
    assert!(g.hex_hidden(far));
    assert!(!g.touches_mist(a), "the settlement is beside nothing under mist");
    set(&mut g, far, Terrain::Mountains, Some(6));
    settle(&mut g, P0, a);
    into_main(&mut g, P0, Instant::now());
    deal(&mut g, P0, COST_BRIDGE);
    g.apply(P0, Action::BuildBridge { edge: site }).unwrap();
    assert!(!g.hex_hidden(far));
    assert_eq!(g.players[P0].hand, Res::new(0, 0, 1, 0, 0), "the bridge's price is gone, an ore came in");
    assert_eq!(g.revealed(), vec![(far, Terrain::Mountains, Some(6))]);
}

#[test]
fn gold_turned_over_by_a_road_gives_a_free_pick_and_the_game_carries_on() {
    let (mut g, e) = ready_to_build(&[1]);
    set(&mut g, 1, Terrain::Gold, Some(5));
    g.apply(P0, Action::BuildRoad { edge: e }).unwrap();
    assert_eq!(g.phase, Phase::VolcanoPick);
    assert_eq!(g.volcano_picks, vec![(P0, 1)]);
    assert!(g.mist_pick.is_some());
    invariants(&g);
    let v = g.view(P0, &all_connected(2), &g.longest_roads()).volcano.expect("the pick is shown");
    assert_eq!((v.hex, v.player, v.left, v.setup, v.mist), (1, P0, 1, false, true));
    assert!(g.apply(P1, Action::VolcanoPick { resource: Resource::Ore }).is_err(), "only the road's builder picks");
    assert!(g.apply(P0, Action::EndTurn).is_err(), "nothing else until the pick is made");

    g.apply(P0, Action::VolcanoPick { resource: Resource::Ore }).unwrap();
    assert_eq!(g.players[P0].hand, Res::new(0, 0, 1, 0, 0));
    assert_eq!(g.phase, Phase::Main, "back to the turn");
    assert!(g.mist_pick.is_none() && g.volcano_active.is_none() && g.volcano_picks.is_empty());
    assert!(g.lava.is_none());
    assert_eq!(g.players[P0].stats.dice_income, 0);
    assert!(g.log.iter().any(|e| matches!(e, LogEvent::MistPicked { resource: Resource::Ore, .. })));
    invariants(&g);
}

#[test]
fn a_volcano_turned_over_by_a_road_gives_a_free_pick_and_does_not_erupt() {
    let (mut g, e) = ready_to_build(&[1]);
    set(&mut g, 1, Terrain::Volcano, Some(8));
    g.apply(P0, Action::BuildRoad { edge: e }).unwrap();
    assert_eq!(g.phase, Phase::VolcanoPick);
    g.apply(P0, Action::VolcanoPick { resource: Resource::Wool }).unwrap();
    assert_eq!(g.phase, Phase::Main);
    assert!(g.lava.is_none(), "turning a volcano over is not an eruption");
    assert!(!g.log.iter().any(|e| matches!(e, LogEvent::LavaFlow { .. })));
    invariants(&g);
}

#[test]
fn two_gold_hexes_turned_over_by_one_road_are_two_picks() {
    // Hexes 1 and 3 are not neighbours, but the side between the corners they and hex 2 meet at touches both.
    let mut g = mist_game(&[1, 3]);
    set(&mut g, 1, Terrain::Gold, Some(5));
    set(&mut g, 3, Terrain::Gold, Some(9));
    let touches = |v: usize, h: usize| g.board.vertices[v].hexes.contains(&h);
    let e = g
        .board
        .edges
        .iter()
        .position(|e| !e.bridge && (touches(e.a, 1) && touches(e.b, 3) || touches(e.a, 3) && touches(e.b, 1)))
        .expect("a side with hex 1 at one end and hex 3 at the other");
    let a = g.board.edges[e].a;
    // (a settlement beside mist can't be had in a real game; the rules only need a road to start from)
    settle(&mut g, P0, a);
    into_main(&mut g, P0, Instant::now());
    deal(&mut g, P0, Res::new(1, 1, 0, 0, 0));
    g.apply(P0, Action::BuildRoad { edge: e }).unwrap();
    let mut picks = 0;
    while g.phase == Phase::VolcanoPick {
        g.apply(P0, Action::VolcanoPick { resource: Resource::Grain }).unwrap();
        picks += 1;
    }
    assert_eq!(picks, 2, "one pick for each gold hex turned over");
    assert_eq!(g.phase, Phase::Main);
    assert!(!g.hex_hidden(1) && !g.hex_hidden(3));
    assert_eq!(g.players[P0].hand, Res::new(0, 0, 0, 2, 0));
    invariants(&g);
}

#[test]
fn a_gold_pick_in_the_middle_of_road_building_goes_back_to_road_building() {
    let (mut g, e) = ready_to_build(&[1]);
    set(&mut g, 1, Terrain::Gold, Some(5));
    g.phase = Phase::RoadBuilding;
    g.road_building_left = 2;
    g.apply(P0, Action::BuildRoad { edge: e }).unwrap();
    assert_eq!(g.phase, Phase::VolcanoPick);
    g.apply(P0, Action::VolcanoPick { resource: Resource::Brick }).unwrap();
    assert_eq!(g.phase, Phase::RoadBuilding, "one more free road to place");
    assert_eq!(g.road_building_left, 1);
}

#[test]
fn a_road_that_ends_road_building_and_turns_over_gold_ends_in_the_main_phase() {
    let (mut g, e) = ready_to_build(&[1]);
    set(&mut g, 1, Terrain::Gold, Some(5));
    g.phase = Phase::RoadBuilding;
    g.road_building_left = 1;
    g.apply(P0, Action::BuildRoad { edge: e }).unwrap();
    g.apply(P0, Action::VolcanoPick { resource: Resource::Brick }).unwrap();
    assert_eq!(g.phase, Phase::Main);
    assert_eq!(g.road_building_left, 0);
}

#[test]
fn a_starting_road_turns_over_mist_and_a_gold_pick_comes_before_the_next_placement() {
    let mut g = mist_game_with(&[1], 2, with(|s| s.starting_settlements = 1));
    set(&mut g, 1, Terrain::Gold, Some(5));
    let p = g.current;
    let (a, e) = edge_into_mist(&g);
    assert!(g.legal(p).settlements.contains(&a));
    g.apply(p, Action::BuildSettlement { vertex: a }).unwrap();
    assert!(g.legal(p).roads.contains(&e));
    g.apply(p, Action::BuildRoad { edge: e }).unwrap();
    assert!(!g.hex_hidden(1), "a starting road turns mist over like any other");
    assert_eq!(g.phase, Phase::VolcanoPick);
    assert_eq!(g.volcano_picks, vec![(p, 1)], "the pick is the road builder's, though the next player is up");
    assert_ne!(g.current, p);
    let other = g.current;
    assert!(g.apply(other, Action::VolcanoPick { resource: Resource::Ore }).is_err());
    g.apply(p, Action::VolcanoPick { resource: Resource::Ore }).unwrap();
    assert_eq!(g.phase, Phase::Setup);
    assert_eq!(g.current, other);
    assert_eq!(g.setup_vertex, None);
    invariants(&g);
}

#[test]
fn a_starting_road_into_plain_mist_pays_its_card_and_setup_moves_on() {
    let mut g = mist_game_with(&[1], 2, with(|s| s.starting_settlements = 1));
    set(&mut g, 1, Terrain::Hills, Some(5));
    let p = g.current;
    let (a, e) = edge_into_mist(&g);
    g.apply(p, Action::BuildSettlement { vertex: a }).unwrap();
    let before = g.players[p].hand[Resource::Brick];
    g.apply(p, Action::BuildRoad { edge: e }).unwrap();
    assert_eq!(g.players[p].hand[Resource::Brick], before + 1);
    assert_eq!(g.phase, Phase::Setup);
    assert_ne!(g.current, p);
    invariants(&g);
}

#[test]
fn the_robber_cannot_go_to_a_hex_under_mist_until_it_is_turned_over() {
    let (mut g, e) = ready_to_build(&[1]);
    set(&mut g, 1, Terrain::Hills, Some(5));
    assert!(!g.robber_hexes(P0).contains(&1));
    assert!(g.robber_hexes(P0).contains(&2));
    g.apply(P0, Action::BuildRoad { edge: e }).unwrap();
    assert!(g.robber_hexes(P0).contains(&1));
}

#[test]
fn a_gold_pick_that_comes_when_free_roads_are_placed_for_a_player_out_of_time_is_made_before_the_turn_ends() {
    // Every rim hex is gold under mist, so the first road placed turns some over.
    let t0 = Instant::now();
    let mut g = mist_game(&[1, 2, 3, 4, 5, 6]);
    for h in 1..=6 {
        set(&mut g, h, Terrain::Gold, Some(5));
    }
    let a = g.board.hexes[0].vertices[0];
    settle(&mut g, P0, a);
    into_main(&mut g, P0, t0);
    g.phase = Phase::RoadBuilding;
    g.road_building_left = 2;
    g.sync_clock(t0);
    assert!(g.tick(t0 + secs(1000)));
    assert_eq!(g.phase, Phase::VolcanoPick, "the pick comes first");
    assert_eq!(g.road_building_left, 1, "the second free road is still owed");
    while g.phase == Phase::VolcanoPick {
        g.apply_at(P0, Action::VolcanoPick { resource: Resource::Ore }, t0 + secs(1001)).unwrap();
    }
    assert_eq!(g.phase, Phase::RoadBuilding);
    assert_eq!(g.road_building_left, 1);
}
