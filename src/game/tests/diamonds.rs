//! Diamond mines: they pay diamonds instead of cards, a diamond buys a development card, and diamonds are safe from the
//! discard limit and the robber.

use crate::board::Terrain;
use crate::game::{Action, Building, Game, PALETTE, Phase, Settings, TimerMode};
use crate::log_event::LogEvent;
use crate::map_def::{MapDef, Slot};
use crate::types::{DevCard, PlayerId, Res, Resource};
use std::time::Instant;
use super::support::{all_connected, deal, into_main, invariants, names, play_random, run_setup, secs, timed, with, P0, P1, P2};

/// Seven hexes with a diamond mine numbered 8 in the middle; the robber starts on a rim hex.
fn mine_def() -> MapDef {
    let mut def = crate::builtin::flower();
    def.hexes[0].terrain = Slot::Fixed(Terrain::DiamondMine);
    def.hexes[0].number = Slot::Fixed(8);
    def.robber_start = Some(crate::map_def::HexRef { q: 1, r: 0 });
    def
}

fn mine_game_with(n: usize, settings: Settings) -> Game {
    let colors = PALETTE.iter().take(n).map(|c| c.to_string()).collect();
    Game::try_with_def(names(n), colors, TimerMode::Normal, settings, "mine", &mine_def()).unwrap()
}

/// A game on `mine_def` with `n` seats, at the start of P0's turn. The diamond mine is hex 0.
fn mine_game(n: usize) -> Game {
    // (Friendly Robber is on by default; these tests rob players with few points)
    let mut g = mine_game_with(n, Settings { friendly_robber: false, ..Settings::default() });
    assert_eq!(g.board.hexes[0].terrain, Terrain::DiamondMine);
    g.phase = Phase::Roll;
    g.current = P0;
    g.rolled = false;
    g.sync_clock(Instant::now());
    g
}

/// Put a building on corner `i` (0 to 5) of the mine, taking the piece from the owner's stock.
fn build_on_mine(g: &mut Game, corner: usize, p: PlayerId, city: bool) -> usize {
    let v = g.board.hexes[0].vertices[corner];
    g.buildings[v] = Some(Building { owner: p, city });
    if city {
        g.players[p].cities_left -= 1;
    } else {
        g.players[p].settlements_left -= 1;
    }
    v
}

/// The main phase of P0's turn, as if a roll had just been made.
fn to_main(g: &mut Game) {
    g.phase = Phase::Main;
    g.current = P0;
    g.rolled = true;
    g.sync_clock(Instant::now());
}

#[test]
fn a_diamond_mine_is_a_numbered_hex_that_makes_no_card() {
    let def = mine_def();
    let report = crate::validate::validate(&def, &Settings::default());
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    assert_eq!(serde_json::to_string(&Terrain::DiamondMine).unwrap(), "\"diamond_mine\"");
    assert_eq!(serde_json::from_str::<Terrain>("\"diamond_mine\"").unwrap(), Terrain::DiamondMine);
    assert_eq!(Terrain::DiamondMine.name(), "diamond_mine");
    assert_eq!(Terrain::DiamondMine.resource(), None);
    assert!(Terrain::DiamondMine.has_number() && Terrain::DiamondMine.gives_diamonds() && !Terrain::DiamondMine.gives_free_pick());
    // A map file may name one, or deal it from the terrain pool; either way it carries a token like any resource hex.
    let mut pooled = crate::builtin::flower();
    pooled.hexes[0].terrain = Slot::Random;
    pooled.terrain_pool = std::collections::BTreeMap::from([(Terrain::DiamondMine, 1), (Terrain::Forest, 3), (Terrain::Hills, 2), (Terrain::Fields, 1)]);
    pooled.token_pool = std::collections::BTreeMap::from([(2, 1), (3, 1), (4, 1), (5, 1), (9, 1), (10, 1), (11, 1)]);
    pooled.robber_start = Some(crate::map_def::HexRef { q: 1, r: 0 });
    let report = crate::validate::validate(&pooled, &Settings::default());
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    for _ in 0..20 {
        let g = mine_from(&pooled);
        let mines: Vec<_> = g.board.hexes.iter().filter(|h| h.terrain == Terrain::DiamondMine).collect();
        assert_eq!(mines.len(), 1);
        assert!(mines[0].number.is_some(), "a mine carries a number token");
    }
}

fn mine_from(def: &MapDef) -> Game {
    let colors = PALETTE.iter().take(2).map(|c| c.to_string()).collect();
    Game::try_with_def(names(2), colors, TimerMode::Normal, Settings::default(), "mine", def).unwrap()
}

#[test]
fn a_settlement_is_paid_one_diamond_and_a_city_two_when_the_number_is_rolled() {
    let mut g = mine_game(3);
    build_on_mine(&mut g, 0, P0, false);
    build_on_mine(&mut g, 2, P1, true);
    build_on_mine(&mut g, 4, P0, false); // a second settlement beside the same mine pays again
    g.resolve_roll(8);
    assert_eq!(g.players[P0].diamonds, 2);
    assert_eq!(g.players[P1].diamonds, 2);
    assert_eq!(g.players[P2].diamonds, 0);
    // a mine is not a free pick: no phase of its own, and the roll goes straight on
    assert_eq!(g.phase, Phase::Main);
    assert!(g.volcano_picks.is_empty());
    // the diamonds are not cards, and not from the bank
    assert_eq!(g.players[P0].hand.total() + g.players[P1].hand.total(), 0);
    assert_eq!(g.bank, Res::splat(g.settings.resource_max));
    assert_eq!(g.players[P0].stats.diamonds_earned, 2);
    assert_eq!(g.players[P1].stats.diamonds_earned, 2);
    assert_eq!(g.log.iter().filter(|e| matches!(e, LogEvent::DiamondsCollected { .. })).count(), 2);
    assert!(g.log.iter().any(|e| matches!(e, LogEvent::DiamondsCollected { player, count: 2 } if *player == P1)));
    invariants(&g);
}

#[test]
fn another_number_pays_nothing_and_a_mine_nobody_is_on_pays_nobody() {
    let mut g = mine_game(2);
    build_on_mine(&mut g, 0, P0, false);
    g.resolve_roll(6);
    assert_eq!(g.players[P0].diamonds, 0);
    let mut g = mine_game(2);
    g.resolve_roll(8);
    assert!(g.players.iter().all(|p| p.diamonds == 0));
    assert!(!g.log.iter().any(|e| matches!(e, LogEvent::DiamondsCollected { .. })));
}

#[test]
fn the_robber_on_the_mine_stops_its_diamonds() {
    let mut g = mine_game(2);
    build_on_mine(&mut g, 0, P0, true);
    g.robber = 0;
    g.resolve_roll(8);
    assert_eq!(g.players[P0].diamonds, 0);
    assert_eq!(g.players[P0].stats.diamonds_earned, 0);
    // (diamonds are not cards, so what the robber cost is not part of the Blocked stat either)
    assert_eq!(g.players[P0].stats.blocked, 0);
    assert_eq!(g.phase, Phase::Main);
    // and the mine pays again once the robber has left
    g.robber = 1;
    g.resolve_roll(8);
    assert_eq!(g.players[P0].diamonds, 2);
}

#[test]
fn diamonds_do_not_count_as_dice_income_or_luck_and_never_touch_the_bank() {
    let mut g = mine_game(2);
    // every other hex is a desert, so the only thing the city is beside is the mine
    for h in 1..g.board.hexes.len() {
        g.board.hexes[h].terrain = Terrain::Desert;
        g.board.hexes[h].number = None;
    }
    build_on_mine(&mut g, 0, P0, true);
    g.resolve_roll(8);
    assert_eq!(g.players[P0].diamonds, 2);
    assert_eq!(g.players[P0].stats.dice_income, 0);
    assert_eq!(g.players[P0].stats.dice_by_resource.0, [0; 5]);
    // The Luck figure is in cards: a mine is left out of what was expected as well as of what came in, so a player on a
    // mine does not start every game with a deficit.
    assert_eq!(g.players[P0].stats.luck_36ths, 0);
}

#[test]
fn a_diamond_exchanges_for_a_development_card_that_cannot_be_played_this_turn() {
    let mut g = mine_game(2);
    to_main(&mut g);
    g.players[P0].diamonds = 2;
    let deck = g.deck.len();
    let hand = g.players[P0].hand;
    g.apply(P0, Action::BuyDevWithDiamond).unwrap();
    assert_eq!(g.players[P0].diamonds, 1);
    assert_eq!(g.deck.len(), deck - 1);
    assert_eq!(g.players[P0].hand, hand, "no ore, grain or wool is paid");
    assert_eq!(g.players[P0].dev.total(), 0);
    assert_eq!(g.players[P0].dev_new.total(), 1, "bought this turn: playable next turn");
    assert_eq!(g.players[P0].stats.dev_cards_bought, 1);
    assert!(g.log.iter().any(|e| matches!(e, LogEvent::BoughtDevCardWithDiamond { player } if *player == P0)));
    assert!(!g.log.iter().any(|e| matches!(e, LogEvent::BoughtDevCard { .. })), "it is its own log line");
    g.apply(P0, Action::BuyDevWithDiamond).unwrap();
    assert_eq!(g.players[P0].diamonds, 0);
    assert_eq!(g.players[P0].dev_new.total(), 2);
    invariants(&g);
}

#[test]
fn a_diamond_exchange_is_refused_without_a_diamond_without_a_card_or_out_of_turn() {
    let mut g = mine_game(2);
    to_main(&mut g);
    assert_eq!(g.apply(P0, Action::BuyDevWithDiamond), Err("You have no diamonds to exchange".into()));
    g.players[P0].diamonds = 1;
    g.players[P1].diamonds = 1;
    assert!(g.apply(P1, Action::BuyDevWithDiamond).is_err(), "only in your own turn");
    assert_eq!(g.players[P1].diamonds, 1);
    g.deck.clear();
    assert_eq!(g.apply(P0, Action::BuyDevWithDiamond), Err("The development deck is empty".into()));
    assert_eq!(g.players[P0].diamonds, 1, "a refused exchange costs nothing");
    // not before the roll
    let mut g = mine_game(2);
    g.players[P0].diamonds = 1;
    assert!(g.apply(P0, Action::BuyDevWithDiamond).is_err());
    assert_eq!(g.players[P0].diamonds, 1);
}

#[test]
fn a_card_bought_with_a_diamond_is_the_same_card_as_one_bought_with_resources() {
    // one of each, from a deck of one known card
    let mut g = mine_game(2);
    to_main(&mut g);
    g.deck = vec![DevCard::Knight, DevCard::Monopoly];
    g.players[P0].diamonds = 1;
    deal(&mut g, P0, Res::new(0, 0, 1, 1, 1));
    g.apply(P0, Action::BuyDevWithDiamond).unwrap();
    g.apply(P0, Action::BuyDev).unwrap();
    assert_eq!(g.players[P0].dev_new[DevCard::Monopoly], 1);
    assert_eq!(g.players[P0].dev_new[DevCard::Knight], 1);
    assert_eq!(g.players[P0].stats.dev_cards_bought, 2);
    assert_eq!(g.players[P0].hand, Res::ZERO);
    // and it becomes playable when the turn ends, like any
    g.apply(P0, Action::EndTurn).unwrap();
    assert_eq!(g.players[P0].dev[DevCard::Knight], 1);
}

#[test]
fn the_exchange_earns_the_turn_clock_bonus_like_buying_a_card() {
    let t0 = Instant::now();
    let mut rng = rand::thread_rng();
    let mut g = timed(2, TimerMode::VeryFast, t0);
    run_setup(&mut g, &mut rng);
    let p = g.current;
    into_main(&mut g, p, t0);
    g.players[p].diamonds = 1;
    let left = |g: &Game, now: Instant| g.clock.unwrap().deadline.saturating_duration_since(now).as_secs_f64();
    // 17s in, 13s are left; the exchange gives +10s, exactly as a development card bought with resources does
    let t = t0 + secs(17);
    assert!((left(&g, t) - 13.0).abs() < 0.01);
    g.apply_at(p, Action::BuyDevWithDiamond, t).unwrap();
    assert!((left(&g, t) - 23.0).abs() < 0.01, "13s + 10s bonus");
}

#[test]
fn diamonds_never_count_towards_the_discard_limit_and_are_never_discarded() {
    let mut g = mine_game(2);
    g.players[P0].diamonds = 9;
    g.players[P1].diamonds = 20;
    deal(&mut g, P1, Res::new(2, 2, 2, 2, 2)); // ten cards: over the limit of 7
    g.resolve_roll(7);
    assert_eq!(g.phase, Phase::Discard);
    assert_eq!(g.discards, vec![(P1, 5)], "P0 holds nine diamonds and no cards: nothing to discard");
    g.apply(P1, Action::Discard { cards: Res::new(2, 2, 1, 0, 0) }).unwrap();
    assert_eq!(g.players[P1].diamonds, 20);
    assert_eq!(g.players[P1].stats.dice_discarded, 5);
    assert_eq!(g.phase, Phase::MoveRobber);
    // a discard can't be paid in diamonds
    let mut g = mine_game(2);
    g.players[P1].diamonds = 9;
    deal(&mut g, P1, Res::new(2, 2, 2, 2, 0)); // 8 cards: discard 4
    g.resolve_roll(7);
    assert!(g.apply(P1, Action::Discard { cards: Res::new(2, 2, 2, 2, 1) }).is_err());
    assert_eq!(g.players[P1].diamonds, 9);
}

#[test]
fn the_robber_cannot_steal_a_diamond_and_a_player_with_only_diamonds_is_not_a_victim() {
    let mut g = mine_game(2);
    g.phase = Phase::MoveRobber;
    g.current = P0;
    g.rolled = true;
    // P1 has buildings on hex 2's corners and nothing in hand but diamonds
    let v = g.board.hexes[2].vertices[0];
    g.buildings[v] = Some(Building { owner: P1, city: false });
    g.players[P1].settlements_left -= 1;
    g.players[P1].diamonds = 5;
    g.apply(P0, Action::MoveRobber { hex: 2 }).unwrap();
    assert_eq!(g.phase, Phase::Main, "nothing to steal: no steal phase");
    assert_eq!(g.players[P1].diamonds, 5);
    assert_eq!(g.players[P0].diamonds, 0);
    assert!(!g.log.iter().any(|e| matches!(e, LogEvent::Stole { .. })));
    // with a card in hand the steal takes the card and leaves every diamond
    let mut g = mine_game(2);
    g.phase = Phase::MoveRobber;
    g.current = P0;
    g.rolled = true;
    g.buildings[v] = Some(Building { owner: P1, city: false });
    g.players[P1].settlements_left -= 1;
    g.players[P1].diamonds = 5;
    deal(&mut g, P1, Res::new(0, 0, 0, 1, 0));
    g.apply(P0, Action::MoveRobber { hex: 2 }).unwrap();
    assert_eq!(g.players[P0].hand[Resource::Grain], 1);
    assert_eq!((g.players[P1].diamonds, g.players[P0].diamonds), (5, 0));
}

#[test]
fn monopoly_and_trades_leave_diamonds_alone() {
    let mut g = mine_game(2);
    to_main(&mut g);
    g.players[P1].diamonds = 4;
    g.players[P1].hand = Res::new(0, 0, 3, 0, 0);
    g.players[P0].dev[DevCard::Monopoly] = 1;
    g.apply(P0, Action::PlayMonopoly { resource: Resource::Ore }).unwrap();
    assert_eq!(g.players[P0].hand[Resource::Ore], 3);
    assert_eq!((g.players[P1].diamonds, g.players[P0].diamonds), (4, 0));
}

fn setup_game(n: usize, starting_settlements: u8, starting_cities: u8) -> Game {
    mine_game_with(
        n,
        with(|s| {
            s.starting_settlements = starting_settlements;
            s.starting_cities = starting_cities;
        }),
    )
}

/// A corner that touches neither the mine nor any corner of it, so that building there never blocks one of the mine's.
fn away_from_the_mine(g: &Game, p: PlayerId) -> usize {
    let mine = g.board.hexes[0].vertices;
    g.legal(p)
        .settlements
        .into_iter()
        .find(|&v| !g.board.vertices[v].hexes.contains(0) && g.board.vertices[v].edges.iter().all(|e| !mine.contains(&g.board.edges[e].other(v))))
        .expect("a corner away from the mine")
}

#[test]
fn a_last_starting_settlement_beside_a_mine_is_paid_a_diamond_and_the_first_is_not() {
    let mut g = setup_game(2, 2, 0);
    let corners = g.board.hexes[0].vertices; // 0, 2 and 4 are not neighbours: all three can hold a settlement
    // round one: the first settlement is beside the mine and pays nothing, whoever's it is
    let (first, second) = (g.current, g.order[1]);
    g.apply(first, Action::BuildSettlement { vertex: corners[0] }).unwrap();
    assert_eq!(g.players[first].diamonds, 0, "a first settlement beside a mine pays nothing");
    let e = g.legal(first).roads[0];
    g.apply(first, Action::BuildRoad { edge: e }).unwrap();
    let v = away_from_the_mine(&g, second);
    g.apply(second, Action::BuildSettlement { vertex: v }).unwrap();
    let e = g.legal(second).roads[0];
    g.apply(second, Action::BuildRoad { edge: e }).unwrap();
    // round two runs backwards, so `second` places again and then `first` places last of all; both are the last placement
    assert_eq!(g.current, second);
    g.apply(second, Action::BuildSettlement { vertex: corners[2] }).unwrap();
    assert_eq!(g.players[second].diamonds, 1);
    assert_eq!(g.players[second].stats.diamonds_earned, 1);
    assert_eq!(g.phase, Phase::Setup, "no pick to make: the road is next");
    assert_eq!(g.setup_vertex, Some(corners[2]));
    assert!(g.log.iter().any(|e| matches!(e, LogEvent::DiamondsCollected { player, count: 1 } if *player == second)));
    let road = g.legal(second).roads[0];
    g.apply(second, Action::BuildRoad { edge: road }).unwrap();
    assert_eq!(g.current, first);
    g.apply(first, Action::BuildSettlement { vertex: corners[4] }).unwrap();
    assert_eq!(g.players[first].diamonds, 1, "the first settlement paid nothing, the last one pays");
    assert_eq!(g.players[first].hand.total(), g.board.vertices[corners[4]].hexes.iter().filter(|&h| g.board.hexes[h].terrain.resource().is_some()).count() as u32);
    invariants(&g);
}

#[test]
fn a_last_starting_settlement_away_from_the_mine_is_paid_no_diamond() {
    let mut g = setup_game(2, 1, 0);
    let p = g.current;
    let v = g.legal(p).settlements.into_iter().find(|&v| !g.board.vertices[v].hexes.contains(0)).unwrap();
    g.apply(p, Action::BuildSettlement { vertex: v }).unwrap();
    assert_eq!(g.players[p].diamonds, 0);
    assert!(!g.log.iter().any(|e| matches!(e, LogEvent::DiamondsCollected { .. })));
}

#[test]
fn a_last_starting_city_is_paid_two_diamonds_for_each_mine_it_touches() {
    let mut g = setup_game(2, 1, 1);
    for _ in 0..2 {
        let p = g.current;
        let v = g.legal(p).settlements.into_iter().find(|&v| !g.board.vertices[v].hexes.contains(0)).unwrap();
        g.apply(p, Action::BuildSettlement { vertex: v }).unwrap();
        let e = g.legal(p).roads[0];
        g.apply(p, Action::BuildRoad { edge: e }).unwrap();
    }
    assert!(g.players.iter().all(|p| p.diamonds == 0), "the settlements were not the last placement");
    let p = g.current;
    let v = g.legal(p).cities.into_iter().find(|&c| g.board.vertices[c].hexes.contains(0)).unwrap();
    g.apply(p, Action::BuildCity { vertex: v }).unwrap();
    assert_eq!(g.players[p].diamonds, 2);
    assert_eq!(g.phase, Phase::Setup);
    invariants(&g);
}

/// The flower map with a mist-covered diamond mine on hex 1, and P0 ready to build the road that turns it over.
fn mist_mine_game() -> (Game, usize) {
    let mut def = crate::builtin::flower();
    def.hexes[1].terrain = Slot::Fixed(Terrain::DiamondMine);
    def.hexes[1].number = Slot::Fixed(5);
    def.hexes[1].mist = true;
    // five random hexes are left (hex 0 is the desert and hex 1 the mine)
    def.terrain_pool = std::collections::BTreeMap::from([(Terrain::Forest, 1), (Terrain::Hills, 2), (Terrain::Fields, 1), (Terrain::Pasture, 1)]);
    def.token_pool = std::collections::BTreeMap::from([(3, 1), (4, 1), (9, 1), (10, 1), (11, 1)]);
    let colors = PALETTE.iter().take(2).map(|c| c.to_string()).collect();
    let mut g = Game::try_with_def(names(2), colors, TimerMode::Normal, Settings::default(), "mist", &def).unwrap();
    assert!(g.hex_hidden(1));
    // a road with one end that touches no mist and the other end on the mine
    let (a, e) = g
        .board
        .edges
        .iter()
        .enumerate()
        .filter(|(_, e)| !e.bridge)
        .find_map(|(i, e)| {
            [(e.a, e.b), (e.b, e.a)].into_iter().find(|&(a, b)| !g.touches_mist(a) && g.touches_mist(b)).map(|(a, _)| (a, i))
        })
        .unwrap();
    g.buildings[a] = Some(Building { owner: P0, city: false });
    g.players[P0].settlements_left -= 1;
    g.phase = Phase::Main;
    g.current = P0;
    g.rolled = true;
    g.sync_clock(Instant::now());
    deal(&mut g, P0, Res::new(1, 1, 0, 0, 0));
    (g, e)
}

#[test]
fn a_road_that_turns_a_diamond_mine_over_is_paid_a_diamond() {
    let (mut g, e) = mist_mine_game();
    g.apply(P0, Action::BuildRoad { edge: e }).unwrap();
    assert!(!g.hex_hidden(1));
    assert_eq!(g.players[P0].diamonds, 1);
    assert_eq!(g.players[P0].stats.diamonds_earned, 1);
    assert_eq!(g.phase, Phase::Main, "a diamond is just paid: nothing to pick, no phase");
    assert!(g.log.iter().any(|ev| matches!(ev, LogEvent::MistLifted { hex: 1, terrain: Terrain::DiamondMine, card: None, .. })));
    assert!(g.log.iter().any(|ev| matches!(ev, LogEvent::DiamondsCollected { player, count: 1 } if *player == P0)));
    assert_eq!(g.players[P0].stats.dice_income, 0, "turning a hex over is not dice income");
    invariants(&g);
}

#[test]
fn everyone_sees_everyones_diamonds_and_they_are_not_in_the_card_count() {
    let mut g = mine_game(2);
    g.players[P0].diamonds = 3;
    deal(&mut g, P0, Res::new(1, 0, 0, 0, 0));
    g.players[P1].diamonds = 7;
    let lens = g.longest_roads();
    for you in [P0, P1] {
        let json = serde_json::to_value(g.view(you, &all_connected(2), &lens)).unwrap();
        assert_eq!(json["players"][0]["diamonds"], 3);
        assert_eq!(json["players"][1]["diamonds"], 7);
        assert_eq!(json["players"][0]["cards"], 1, "diamonds are not cards");
        assert_eq!(json["players"][1]["cards"], 0);
    }
}

#[test]
fn the_action_has_its_own_wire_name() {
    let a: Action = serde_json::from_str(r#"{"type":"buy_dev_with_diamond"}"#).unwrap();
    assert!(matches!(a, Action::BuyDevWithDiamond));
    // and buying with resources is unchanged
    assert!(matches!(serde_json::from_str::<Action>(r#"{"type":"buy_dev"}"#).unwrap(), Action::BuyDev));
}

#[test]
fn speed_mode_exchanges_at_any_moment_the_table_is_open() {
    let settings = with(|s| s.speed = true);
    let mut g = mine_game_with(2, settings);
    g.phase = Phase::Main;
    g.rolled = true;
    g.sync_clock(Instant::now());
    g.players[P1].diamonds = 1;
    g.apply(P1, Action::BuyDevWithDiamond).unwrap();
    assert_eq!(g.players[P1].dev_new.total(), 1);
    // a card bought between two rolls is playable from the next roll
    g.speed_roll();
    assert_eq!(g.players[P1].dev.total(), 1);
    // and not while the table is stopped for the robber, even for the player who places it
    g.players[P1].diamonds = 1;
    g.phase = Phase::MoveRobber;
    g.current = P1;
    assert_eq!(g.apply(P1, Action::BuyDevWithDiamond), Err("You can't exchange a diamond right now".into()));
}

#[test]
fn random_games_on_a_diamond_map_keep_invariants() {
    let mut rng = rand::thread_rng();
    for game_no in 0..40 {
        let n = 2 + game_no % 2;
        let mut def = mine_def();
        def.hexes[0].number = Slot::Fixed(if game_no % 2 == 0 { 6 } else { 5 });
        def.token_pool = std::collections::BTreeMap::from([(2, 1), (3, 1), (4, 1), (9, 1), (10, 1), (11, 1)]);
        let colors = PALETTE.iter().take(n).map(|c| c.to_string()).collect();
        let s = Settings { starting_settlements: 1, ..Settings::default() };
        let mut g = Game::try_with_def(names(n), colors, TimerMode::VeryFast, s, "mine", &def).unwrap();
        play_random(&mut g, &mut rng);
        invariants(&g);
        // every diamond is held or was exchanged for a card: nothing else can take one
        for p in PlayerId::range(g.n) {
            let spent = g.players[p].stats.diamonds_earned - g.players[p].diamonds;
            assert!(spent <= g.players[p].stats.dev_cards_bought, "{spent} diamonds spent but only {} cards bought", g.players[p].stats.dev_cards_bought);
        }
    }
}
