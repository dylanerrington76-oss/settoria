//! Ranches: sheep handed back to the bank for a card of the owner's choice.

use crate::board::Terrain;
use crate::game::clock::VOLCANO_SECS;
use crate::game::{Action, Building, ClockKind, Game, PALETTE, Phase, Settings, TimerMode};
use crate::log_event::LogEvent;
use crate::map_def::{MapDef, Slot};
use crate::types::{PlayerId, Res, Resource};
use rand::SeedableRng;
use rand::rngs::StdRng;
use std::time::Instant;
use super::support::{all_connected, deal, invariants, names, play_random, secs, with, P0, P1};

const NUMBER: u8 = 8;

/// Seven hexes with a ranch numbered 8 in the middle (hex 0); the robber starts on a rim hex.
fn ranch_def() -> MapDef {
    let mut def = crate::builtin::flower();
    def.hexes[0].terrain = Slot::Fixed(Terrain::Ranch);
    def.hexes[0].number = Slot::Fixed(NUMBER);
    def.robber_start = Some(crate::map_def::HexRef { q: 1, r: 0 });
    def
}

fn start(n: usize, settings: Settings, def: &MapDef) -> Game {
    let colors = PALETTE.iter().take(n).map(|c| c.to_string()).collect();
    Game::try_with_def(names(n), colors, TimerMode::Normal, settings, "ranch", def).unwrap()
}

/// A game on `ranch_def` past setup, at the start of P0's turn.
fn ranch_game(n: usize) -> Game {
    let mut g = start(n, Settings::default(), &ranch_def());
    g.phase = Phase::Roll;
    g.current = P0;
    g.rolled = false;
    g.sync_clock(Instant::now());
    g
}

/// Put a building on corner `i` of hex 0, taking the piece from the owner's stock.
fn build(g: &mut Game, corner: usize, p: PlayerId, city: bool) -> usize {
    let v = g.board.hexes[0].vertices[corner];
    g.buildings[v] = Some(Building { owner: p, city });
    if city {
        g.players[p].cities_left -= 1;
    } else {
        g.players[p].settlements_left -= 1;
    }
    v
}

/// The ranch's number comes up (only the ranch is resolved, so the rim hexes pay nothing and hands are exact).
fn come_up(g: &mut Game) {
    g.phase = Phase::Main;
    g.rolled = true;
    g.start_volcanoes(NUMBER);
    g.sync_clock(Instant::now());
}

fn sheep(n: u8) -> Res {
    Res::new(0, 0, 0, 0, n)
}

fn pick(g: &mut Game, p: PlayerId, r: Resource) {
    g.apply(p, Action::VolcanoPick { resource: r }).unwrap();
}

fn returned(g: &Game) -> Vec<(PlayerId, u8)> {
    g.log
        .iter()
        .filter_map(|e| match e {
            LogEvent::RanchReturned { player, count } => Some((*player, *count)),
            _ => None,
        })
        .collect()
}

#[test]
fn a_settlement_returns_a_sheep_and_takes_a_card_of_its_choice() {
    let mut g = ranch_game(2);
    build(&mut g, 0, P0, false);
    deal(&mut g, P0, sheep(2));
    let bank = g.bank;
    come_up(&mut g);
    assert_eq!(g.phase, Phase::VolcanoPick);
    assert_eq!(g.players[P0].hand, sheep(1), "the sheep goes back before the pick");
    assert_eq!(g.bank[Resource::Wool], bank[Resource::Wool] + 1);
    assert_eq!(g.picks_owed(), vec![(P0, 1)]);
    assert_eq!(g.clock.unwrap().kind, ClockKind::Ranch);
    let shown = g.view(P0, &all_connected(2), &g.longest_roads()).public.volcano.expect("the pick is shown");
    assert_eq!((shown.hex, shown.player, shown.left, shown.setup, shown.mist), (0, P0, 1, false, false));
    assert!(g.apply(P1, Action::VolcanoPick { resource: Resource::Ore }).is_err(), "it is P0's pick");

    pick(&mut g, P0, Resource::Ore);
    assert_eq!(g.players[P0].hand, Res::new(0, 0, 1, 0, 1));
    assert_eq!(g.bank[Resource::Ore], bank[Resource::Ore] - 1);
    assert_eq!(g.phase, Phase::Main);
    assert_eq!(returned(&g), vec![(P0, 1)]);
    assert!(g.log.iter().any(|e| matches!(e, LogEvent::RanchPicked { player: P0, resource: Resource::Ore })));
    assert_eq!(g.players[P0].stats.dice_income, 0, "a swap is not income");
    assert_eq!(g.players[P0].stats.luck_36ths, 0);
    assert!(g.lava.is_none(), "nothing erupts");
    invariants(&g);
}

#[test]
fn a_volcano_that_comes_up_after_a_ranch_in_the_same_roll_is_an_ordinary_pick_again() {
    let mut g = ranch_game(2);
    // (set on the board: a map may not put two 8s side by side)
    g.board.hexes[4].terrain = Terrain::Volcano;
    g.board.hexes[4].number = Some(NUMBER);
    build(&mut g, 0, P0, false);
    let v = g.board.hexes[4].vertices.into_iter().find(|v| !g.board.hexes[0].vertices.contains(v)).unwrap();
    g.buildings[v] = Some(Building { owner: P1, city: false });
    g.players[P1].settlements_left -= 1;
    deal(&mut g, P0, sheep(1));

    come_up(&mut g);
    assert_eq!(g.clock.unwrap().kind, ClockKind::Ranch);
    pick(&mut g, P0, Resource::Ore);
    assert_eq!((g.phase, g.picking_at()), (Phase::VolcanoPick, Some(4)));
    assert_eq!(g.clock.unwrap().kind, ClockKind::Volcano);
    pick(&mut g, P1, Resource::Grain);
    assert_eq!(g.players[P1].stats.dice_income, 1, "a volcano's card is income, unlike the swap before it");
    assert!(g.lava.is_some_and(|l| l.hex == 4), "and its lava flows");
    assert_eq!(g.phase, Phase::Main);
    assert!(g.pending_pick.is_none());
}

#[test]
fn the_sheep_just_returned_can_be_taken_back() {
    let mut g = ranch_game(2);
    build(&mut g, 0, P0, false);
    deal(&mut g, P0, sheep(1));
    come_up(&mut g);
    pick(&mut g, P0, Resource::Wool);
    assert_eq!(g.players[P0].hand, sheep(1));
    assert_eq!(g.phase, Phase::Main, "one swap only, even though there is a sheep in hand again");
    invariants(&g);
}

#[test]
fn a_player_without_sheep_swaps_nothing() {
    let mut g = ranch_game(2);
    build(&mut g, 0, P0, true);
    deal(&mut g, P0, Res::new(2, 0, 0, 0, 0));
    let lines = g.log.len();
    come_up(&mut g);
    assert_eq!(g.phase, Phase::Main);
    assert!(g.pending_pick.is_none());
    assert_eq!(g.players[P0].hand, Res::new(2, 0, 0, 0, 0));
    assert_eq!(g.log.len(), lines, "nothing to say");
    invariants(&g);
}

#[test]
fn each_building_swaps_once_for_a_settlement_and_twice_for_a_city_as_far_as_the_sheep_go() {
    // (the cities and settlements P0 has on the ranch, the sheep held, the swaps made)
    for (cities, settlements, held, swaps) in [(1, 0, 1, 1), (1, 0, 3, 2), (0, 2, 5, 2), (1, 1, 5, 3), (1, 1, 2, 2), (0, 1, 4, 1)] {
        let mut g = ranch_game(2);
        let mut corner = 0;
        for i in 0..cities + settlements {
            build(&mut g, corner, P0, i < cities);
            corner += 2;
        }
        deal(&mut g, P0, sheep(held));
        come_up(&mut g);
        assert_eq!(g.picks_owed(), vec![(P0, swaps)], "{cities} cities, {settlements} settlements, {held} sheep");
        assert_eq!(g.players[P0].hand, sheep(held - swaps));
        for _ in 0..swaps {
            pick(&mut g, P0, Resource::Grain);
        }
        assert_eq!(g.phase, Phase::Main);
        assert_eq!(g.players[P0].hand, Res::new(0, 0, 0, swaps, held - swaps));
        invariants(&g);
    }
}

#[test]
fn everyone_returns_their_sheep_first_and_then_picks_in_turn_order() {
    let mut g = ranch_game(3);
    build(&mut g, 0, P0, false);
    build(&mut g, 2, P1, false);
    deal(&mut g, P0, sheep(1));
    deal(&mut g, P1, sheep(1));
    g.current = P1;
    come_up(&mut g);
    assert_eq!(g.players[P0].hand.total() + g.players[P1].hand.total(), 0);
    let order: Vec<PlayerId> = g.picks_owed().iter().map(|&(p, _)| p).collect();
    assert_eq!(order[0], P1, "the player whose turn it is picks first");
    assert_eq!(order.len(), 2);
    pick(&mut g, P1, Resource::Brick);
    pick(&mut g, P0, Resource::Brick);
    assert_eq!(g.phase, Phase::Main);
    invariants(&g);
}

#[test]
fn the_robber_stops_the_swap_except_for_a_walled_city() {
    let mut g = ranch_game(2);
    build(&mut g, 0, P0, false);
    let walled = build(&mut g, 2, P1, true);
    deal(&mut g, P0, sheep(2));
    deal(&mut g, P1, sheep(2));
    g.robber = 0;
    come_up(&mut g);
    assert_eq!(g.players[P0].hand, sheep(2), "nothing is taken");
    assert_eq!(g.players[P0].stats.blocked, 0, "nor is a swap a card lost");
    assert!(g.log.iter().any(|e| matches!(e, LogEvent::RanchBlocked { hex: 0 })));
    assert_eq!(g.phase, Phase::Main);

    g.walls.push(walled);
    g.players[P1].walls_left -= 1;
    come_up(&mut g);
    assert_eq!(g.picks_owed(), vec![(P1, 2)], "a wall keeps the robber out, as it does everywhere");
    assert_eq!(g.players[P0].hand, sheep(2));
}

#[test]
fn a_sheep_collected_on_the_same_roll_can_be_swapped() {
    let mut def = ranch_def();
    // hex 2 is a pasture with the same number, sharing corners with the ranch
    def.hexes[2].terrain = Slot::Fixed(Terrain::Pasture);
    def.hexes[2].number = Slot::Fixed(NUMBER);
    def.constraints.spread_tokens = false;
    def.terrain_pool = std::collections::BTreeMap::from([(Terrain::Forest, 2), (Terrain::Hills, 2), (Terrain::Fields, 1)]);
    def.token_pool = std::collections::BTreeMap::from([(3, 1), (4, 1), (5, 1), (9, 1), (10, 1)]);
    let mut g = start(2, Settings::default(), &def);
    g.phase = Phase::Roll;
    g.current = P0;
    g.rolled = false;
    let v = (0..g.buildings.len()).find(|&v| g.board.vertices[v].hexes.contains(0) && g.board.vertices[v].hexes.contains(2)).unwrap();
    g.buildings[v] = Some(Building { owner: P0, city: false });
    g.players[P0].settlements_left -= 1;
    g.roll_dice_as((4, 4));
    assert_eq!(g.phase, Phase::VolcanoPick);
    assert_eq!(returned(&g), vec![(P0, 1)]);
    assert_eq!(g.players[P0].hand[Resource::Wool], 0);
    assert_eq!(g.players[P0].stats.dice_income, 1, "the pasture's sheep is income, the swap is not");
}

#[test]
fn a_timed_out_swap_is_picked_at_random() {
    let t0 = Instant::now();
    let mut g = ranch_game(2);
    build(&mut g, 0, P0, true);
    deal(&mut g, P0, sheep(2));
    come_up(&mut g);
    assert!(g.tick(t0 + secs(VOLCANO_SECS + 5)));
    assert_eq!(g.players[P0].hand.total(), 2);
    assert_eq!(g.phase, Phase::Main);
    invariants(&g);
}

#[test]
fn a_starting_settlement_gets_nothing_from_a_ranch() {
    let mut g = start(2, with(|s| s.starting_settlements = 1), &ranch_def());
    let p = g.current;
    deal(&mut g, p, sheep(1));
    let v = g.board.hexes[0].vertices[0];
    g.apply(p, Action::BuildSettlement { vertex: v }).unwrap();
    assert_eq!(g.phase, Phase::Setup, "straight on to the road");
    assert!(g.picks_owed().is_empty() && returned(&g).is_empty());
}

#[test]
fn a_road_that_turns_a_ranch_over_from_mist_does_nothing() {
    let mut def = ranch_def();
    def.hexes[0].mist = true;
    let mut g = start(2, Settings::default(), &def);
    deal(&mut g, P0, Res::new(1, 1, 0, 0, 2));
    // a settlement on a corner no hex under mist touches, and a road from it into the mist
    let (from, edge) = g
        .board
        .edges
        .iter()
        .enumerate()
        .flat_map(|(e, edge)| [(edge.a, e, edge.b), (edge.b, e, edge.a)])
        .find(|&(a, _, b)| !g.touches_mist(a) && g.touches_mist(b))
        .map(|(a, e, _)| (a, e))
        .expect("a road into the mist");
    g.buildings[from] = Some(Building { owner: P0, city: false });
    g.players[P0].settlements_left -= 1;
    g.phase = Phase::Main;
    g.current = P0;
    g.rolled = true;
    g.apply(P0, Action::BuildRoad { edge }).unwrap();
    assert!(g.log.iter().any(|e| matches!(e, LogEvent::MistLifted { terrain: Terrain::Ranch, card: None, .. })));
    assert_eq!(g.phase, Phase::Main);
    assert_eq!(g.players[P0].hand, sheep(2));
    invariants(&g);
}

#[test]
fn a_ranch_from_the_terrain_pool_is_dealt_a_number_and_the_map_is_valid() {
    let mut def = crate::builtin::flower();
    def.terrain_pool = std::collections::BTreeMap::from([(Terrain::Ranch, 1), (Terrain::Forest, 2), (Terrain::Hills, 2), (Terrain::Fields, 1)]);
    let report = crate::validate::validate(&def, &Settings::default());
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    assert_eq!(serde_json::to_string(&Terrain::Ranch).unwrap(), "\"ranch\"");
    for _ in 0..20 {
        let g = start(2, Settings::default(), &def);
        let ranch = g.board.hexes.iter().find(|h| h.terrain == Terrain::Ranch).expect("one ranch is dealt");
        assert!(ranch.number.is_some());
    }
}

#[test]
fn random_games_on_ranches_keep_invariants() {
    let mut def = crate::builtin::standard_def();
    def.terrain_pool.insert(Terrain::Ranch, 3);
    *def.terrain_pool.get_mut(&Terrain::Forest).unwrap() -= 1;
    *def.terrain_pool.get_mut(&Terrain::Fields).unwrap() -= 1;
    *def.terrain_pool.get_mut(&Terrain::Pasture).unwrap() -= 1;
    let mut swaps = 0;
    for seed in 0..12 {
        let mut rng = StdRng::seed_from_u64(seed);
        let mut g = start(2 + (seed % 3) as usize, Settings::default(), &def);
        play_random(&mut g, &mut rng);
        invariants(&g);
        swaps += returned(&g).len();
    }
    assert!(swaps > 0, "the ranches were used");
}
