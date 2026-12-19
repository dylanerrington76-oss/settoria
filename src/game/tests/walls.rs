//! City walls: building them, what they keep the robber from, their points, and what lava does to them.

use crate::board::Terrain;
use crate::game::{Action, Building, Game, Phase, Settings, COST_WALL, WALL_POINTS};
use crate::log_event::LogEvent;
use crate::types::{PlayerId, Res, Resource};
use super::support::{all_connected, build_on_volcano, deal, invariants, names, with, P0, P1, P2};

/// A 3-player game with city walls on, in the main phase of player 0's turn.
fn game() -> Game {
    let mut g = Game::with_settings(names(3), with(|s| s.city_walls = true));
    g.phase = Phase::Main;
    g.current = P0;
    g.rolled = true;
    g
}

/// A hex that yields a resource: its index, the resource and its number.
fn resource_hex(g: &Game) -> (usize, Resource, u8) {
    (0..g.board.hexes.len())
        .find_map(|h| Some((h, g.board.hexes[h].terrain.resource()?, g.board.hexes[h].number?)))
        .unwrap()
}

/// Put a building on corner `i` of `hex`, taking the piece from the owner's stock.
fn place(g: &mut Game, hex: usize, i: usize, p: PlayerId, city: bool) -> usize {
    let v = g.board.hexes[hex].vertices[i];
    g.buildings[v] = Some(Building { owner: p, city });
    if city {
        g.players[p].cities_left -= 1;
    } else {
        g.players[p].settlements_left -= 1;
    }
    v
}

/// Wall the city on `v` as if its owner had built it earlier.
fn wall(g: &mut Game, v: usize) {
    let owner = g.buildings[v].unwrap().owner;
    g.walls.push(v);
    g.players[owner].walls_left -= 1;
}

#[test]
fn walls_are_off_by_default_and_the_switch_is_logged_with_its_limit() {
    assert!(!Settings::default().city_walls);
    assert_eq!(Settings::default().max_city_walls, 4);
    assert!(!Settings::default().changes().iter().any(|c| c.to_lowercase().contains("wall")));
    // the limit alone is not a change to the rules while walls are off
    assert!(!with(|s| s.max_city_walls = 2).changes().iter().any(|c| c.to_lowercase().contains("wall")));
    let on = with(|s| {
        s.city_walls = true;
        s.max_city_walls = 2;
    });
    assert!(on.changes().contains(&"City walls on (at most 2 each)".to_string()));
    assert!(with(|s| s.max_city_walls = 0).validate().is_err());

    let mut g = Game::with_settings(names(3), Settings::default());
    g.phase = Phase::Main;
    g.current = P0;
    let v = place(&mut g, 0, 0, P0, true);
    deal(&mut g, P0, COST_WALL);
    assert!(g.legal(P0).walls.is_empty());
    assert_eq!(g.apply(P0, Action::BuildWall { vertex: v }), Err("City walls are off in this game".into()));
}

#[test]
fn a_wall_costs_one_of_each_resource_and_is_worth_a_point() {
    assert_eq!(COST_WALL, Res::new(1, 1, 1, 1, 1));
    let mut g = game();
    let v = place(&mut g, 0, 0, P0, true);
    deal(&mut g, P0, COST_WALL);
    let before = g.vp_public(P0);
    assert_eq!(g.legal(P0).walls, vec![v]);
    g.apply(P0, Action::BuildWall { vertex: v }).unwrap();
    assert_eq!(g.players[P0].hand, Res::ZERO);
    assert_eq!(g.walls, vec![v]);
    assert_eq!(g.players[P0].walls_left, g.settings.max_city_walls - 1);
    assert_eq!(g.vp_public(P0), before + WALL_POINTS);
    assert_eq!(g.vp_breakdown(P0).city_walls, 1);
    assert!(matches!(g.log.last(), Some(LogEvent::BuiltWall { player }) if *player == P0));
    assert!(g.legal(P0).walls.is_empty());
    invariants(&g);
}

#[test]
fn a_wall_only_goes_around_your_own_unwalled_city() {
    let mut g = game();
    let settlement = place(&mut g, 0, 0, P0, false);
    let theirs = place(&mut g, 0, 2, P1, true);
    let mine = place(&mut g, 0, 4, P0, true);
    deal(&mut g, P0, Res::new(2, 2, 2, 2, 2));
    let not_yours = Err("A city wall goes around one of your cities".to_string());
    assert_eq!(g.apply(P0, Action::BuildWall { vertex: settlement }), not_yours);
    assert_eq!(g.apply(P0, Action::BuildWall { vertex: theirs }), not_yours);
    g.apply(P0, Action::BuildWall { vertex: mine }).unwrap();
    assert_eq!(g.apply(P0, Action::BuildWall { vertex: mine }), Err("That city already has a wall".into()));
    assert_eq!(g.walls.len(), 1);
}

#[test]
fn walls_need_the_cards_a_spare_piece_and_the_main_phase() {
    let mut g = Game::with_settings(
        names(3),
        with(|s| {
            s.city_walls = true;
            s.max_city_walls = 1;
        }),
    );
    g.phase = Phase::Roll;
    g.current = P0;
    let a = place(&mut g, 0, 0, P0, true);
    let b = place(&mut g, 0, 3, P0, true);
    deal(&mut g, P0, Res::new(2, 2, 2, 2, 0));
    assert!(g.apply(P0, Action::BuildWall { vertex: a }).is_err(), "not before the roll");
    g.phase = Phase::Main;
    g.rolled = true;
    assert!(g.apply(P0, Action::BuildWall { vertex: a }).is_err(), "no wool");
    g.players[P0].hand[Resource::Wool] = 2;
    g.bank[Resource::Wool] -= 2;
    g.apply(P0, Action::BuildWall { vertex: a }).unwrap();
    assert_eq!(g.apply(P0, Action::BuildWall { vertex: b }), Err("You have no city walls left".into()));
    assert!(g.legal(P0).walls.is_empty());
}

#[test]
fn a_walled_city_collects_under_the_robber_but_its_neighbours_do_not() {
    let mut g = game();
    let (hex, r, number) = resource_hex(&g);
    let walled = place(&mut g, hex, 0, P0, true);
    place(&mut g, hex, 2, P0, false);
    place(&mut g, hex, 4, P1, true);
    wall(&mut g, walled);
    g.robber = hex;
    // only this hex carries the number for the purposes of the test
    for (h, other) in g.board.hexes.iter_mut().enumerate() {
        if h != hex && other.number == Some(number) {
            other.number = None;
        }
    }
    g.distribute(number);
    assert_eq!(g.players[P0].hand[r], 2, "the walled city is paid, the settlement beside the robber is not");
    assert_eq!(g.players[P1].hand[r], 0);
    assert_eq!(g.players[P0].stats.blocked, 1);
    assert_eq!(g.players[P1].stats.blocked, 2);
}

#[test]
fn a_walled_city_still_collects_diamonds_under_the_robber() {
    let mut g = game();
    let (hex, _, number) = resource_hex(&g);
    g.board.hexes[hex].terrain = Terrain::DiamondMine;
    let walled = place(&mut g, hex, 0, P0, true);
    place(&mut g, hex, 3, P1, true);
    wall(&mut g, walled);
    g.robber = hex;
    g.distribute(number);
    assert_eq!((g.players[P0].diamonds, g.players[P1].diamonds), (2, 0));
}

/// Move the robber to `hex` as player 0 after a 7.
fn rob(g: &mut Game, hex: usize) {
    g.settings.friendly_robber = false; // (on by default, and these tests rob players with few points)
    g.phase = Phase::MoveRobber;
    g.apply(P0, Action::MoveRobber { hex }).unwrap();
}

/// A hex the robber is not already on.
fn target(g: &Game) -> usize {
    (0..g.board.hexes.len()).find(|&h| h != g.robber).unwrap()
}

#[test]
fn a_player_whose_only_building_on_the_hex_is_walled_cannot_be_robbed() {
    let mut g = game();
    let hex = target(&g);
    let v = place(&mut g, hex, 0, P1, true);
    wall(&mut g, v);
    deal(&mut g, P1, Res::new(1, 0, 0, 0, 0));
    rob(&mut g, hex);
    assert_eq!(g.phase, Phase::Main);
    assert_eq!((g.players[P0].hand.total(), g.players[P1].hand.total()), (0, 1));
}

#[test]
fn an_unwalled_building_on_the_same_hex_lets_the_robber_steal() {
    for city in [false, true] {
        let mut g = game();
        let hex = target(&g);
        let v = place(&mut g, hex, 0, P1, true);
        wall(&mut g, v);
        place(&mut g, hex, 3, P1, city);
        deal(&mut g, P1, Res::new(1, 0, 0, 0, 0));
        rob(&mut g, hex);
        assert_eq!((g.players[P0].hand.total(), g.players[P1].hand.total()), (1, 0));
    }
}

#[test]
fn only_players_with_an_unwalled_building_are_offered_as_victims() {
    let mut g = Game::with_settings(names(4), with(|s| s.city_walls = true));
    g.current = P0;
    g.rolled = true;
    let hex = target(&g);
    let v = place(&mut g, hex, 0, P1, true);
    wall(&mut g, v);
    place(&mut g, hex, 2, P2, false);
    place(&mut g, hex, 4, PlayerId::new(3), true);
    for p in [P1, P2, PlayerId::new(3)] {
        deal(&mut g, p, Res::new(1, 0, 0, 0, 0));
    }
    rob(&mut g, hex);
    assert_eq!(g.phase, Phase::Steal);
    assert_eq!(g.steal_candidates, vec![P2, PlayerId::new(3)]);
}

#[test]
fn a_walled_city_still_picks_at_a_volcano_under_the_robber_and_lava_takes_the_wall() {
    let def = super::support::volcano_def();
    let colors = crate::game::PALETTE.iter().take(3).map(|c| c.to_string()).collect();
    let mut g = Game::try_with_def(names(3), colors, crate::game::TimerMode::Normal, with(|s| s.city_walls = true), "volcano", &def).unwrap();
    g.current = P0;
    g.rolled = true;
    g.phase = Phase::Main;
    let walled = build_on_volcano(&mut g, 0, P0, true);
    build_on_volcano(&mut g, 2, P1, true);
    wall(&mut g, walled);
    g.robber = 0;
    g.start_volcanoes(8);
    assert_eq!(g.phase, Phase::VolcanoPick);
    assert_eq!(g.volcano_picks, vec![(P0, 2)]);
    assert_eq!(g.players[P1].stats.blocked, 2);
    assert_eq!(g.players[P0].stats.blocked, 0);

    // the lava is not the robber: it runs down the walled city's corner and takes the wall with it
    let points = g.vp_public(P0);
    g.erupt_with(0, 1);
    assert_eq!(g.buildings[walled], Some(Building { owner: P0, city: false }));
    assert!(g.walls.is_empty());
    assert_eq!(g.players[P0].walls_left, g.settings.max_city_walls);
    assert_eq!(g.vp_public(P0), points - 1 - WALL_POINTS, "a point for the city and one for the wall");
    assert!(g.log.iter().any(|e| matches!(e, LogEvent::WallDestroyed { player } if *player == P0)));
}

#[test]
fn views_carry_the_walls_and_their_points() {
    let mut g = game();
    let v = place(&mut g, 0, 0, P0, true);
    deal(&mut g, P0, COST_WALL);
    g.apply(P0, serde_json::from_value(serde_json::json!({ "type": "build_wall", "vertex": v })).unwrap()).unwrap();
    let lens = g.longest_roads();
    let view = serde_json::to_value(g.view(P0, &all_connected(3), &lens)).unwrap();
    assert_eq!(view["walls"], serde_json::json!([v]));
    assert_eq!(view["players"][0]["walls_left"], 3);
    assert_eq!(view["players"][0]["vp"], 3);
    assert_eq!(view["log"].as_array().unwrap().last().unwrap()["type"], "built_wall");
}
