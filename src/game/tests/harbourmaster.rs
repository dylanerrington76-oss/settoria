//! Harbourmaster: harbour points, who holds the card, and what moves it.

use crate::board::Port;
use crate::game::{Action, Building, Game, HARBOURMASTER_MIN, HARBOURMASTER_POINTS, PALETTE, Phase, Settings, TimerMode};
use crate::log_event::LogEvent;
use crate::types::{PlayerId, Res};
use super::support::{all_connected, deal, invariants, names, play_random, with, P0, P1, P2};

/// A 3-player game with Harbourmaster on, in the main phase of player 0's turn.
fn game() -> Game {
    let mut g = Game::with_settings(names(3), with(|s| s.harbourmaster = true));
    g.phase = Phase::Main;
    g.current = P0;
    g.rolled = true;
    g
}

/// The first corner of harbour `i` (0 to 8 on the standard board): harbours are spread round the coast, so these are
/// distinct and well apart.
fn harbour_corner(g: &Game, i: usize) -> usize {
    g.board.ports[i].a
}

/// A corner that no harbour touches.
fn inland_corner(g: &Game) -> usize {
    (0..g.buildings.len()).find(|&v| !g.board.ports.iter().any(|p| p.a == v || p.b == v)).unwrap()
}

fn settle(g: &mut Game, p: PlayerId, v: usize) {
    g.buildings[v] = Some(Building { owner: p, city: false });
}

fn city(g: &mut Game, p: PlayerId, v: usize) {
    g.buildings[v] = Some(Building { owner: p, city: true });
}

#[test]
fn the_award_is_off_by_default_and_the_switch_is_logged_as_a_rule() {
    assert!(!Settings::default().harbourmaster);
    assert!(!Settings::default().changes().iter().any(|c| c.contains("Harbourmaster")));
    assert!(with(|s| s.harbourmaster = true).changes().contains(&"Harbourmaster on".to_string()));

    // Switched off, harbours earn nothing: no points, no card, nothing in the view.
    let mut g = Game::with_settings(names(3), Settings::default());
    for i in 0..3 {
        let v = harbour_corner(&g, i);
        settle(&mut g, P0, v);
    }
    g.update_harbourmaster();
    assert_eq!(g.harbour_points(P0), 0);
    assert_eq!(g.harbourmaster_holder, None);
    assert_eq!(g.vp_public(P0), 3);
    assert_eq!(g.vp_breakdown(P0).harbourmaster, 0);
}

#[test]
fn a_settlement_on_a_harbour_is_one_point_and_a_city_is_two() {
    let mut g = game();
    let (a, b) = (harbour_corner(&g, 0), harbour_corner(&g, 1));
    assert_eq!(g.harbour_points(P0), 0);
    settle(&mut g, P0, a);
    assert_eq!(g.harbour_points(P0), 1);
    city(&mut g, P0, a);
    assert_eq!(g.harbour_points(P0), 2);
    settle(&mut g, P0, b);
    assert_eq!(g.harbour_points(P0), 3);
    // either corner of a harbour counts, and so does every kind of harbour
    let port_b = g.board.ports[4].b;
    settle(&mut g, P1, port_b);
    assert_eq!(g.harbour_points(P1), 1);
    assert!(g.board.ports.iter().any(|p| p.resource.is_none()) && g.board.ports.iter().any(|p| p.resource.is_some()));
    // a building away from the harbours earns nothing
    let inland = inland_corner(&g);
    city(&mut g, P2, inland);
    assert_eq!(g.harbour_points(P2), 0);
    assert_eq!(g.harbour_points_all().iter().copied().collect::<Vec<_>>(), vec![3, 1, 0]);
}

#[test]
fn a_building_on_a_corner_two_harbours_share_counts_once() {
    let mut g = game();
    let a = harbour_corner(&g, 0);
    let other = inland_corner(&g);
    g.board.ports.push(Port { a, b: other, resource: None });
    settle(&mut g, P0, a);
    assert_eq!(g.harbour_points(P0), 1, "one settlement is one point, however many harbours it sits on");
    city(&mut g, P0, a);
    assert_eq!(g.harbour_points(P0), 2);
}

#[test]
fn the_first_player_to_reach_three_takes_the_card() {
    let mut g = game();
    assert_eq!((HARBOURMASTER_MIN, HARBOURMASTER_POINTS), (3, 2));
    for i in 0..2 {
        let v = harbour_corner(&g, i);
        settle(&mut g, P0, v);
        g.update_harbourmaster();
        assert_eq!(g.harbourmaster_holder, None, "{} harbour points is not enough", i + 1);
    }
    let v = harbour_corner(&g, 2);
    settle(&mut g, P0, v);
    g.update_harbourmaster();
    assert_eq!(g.harbourmaster_holder, Some(P0));
    assert_eq!(g.log.last(), Some(&LogEvent::HarbourmasterTaken { player: P0, points: 3 }));
    // 3 settlements, and the card on top
    assert_eq!(g.vp_breakdown(P0).harbourmaster, 2);
    assert_eq!(g.vp_public(P0), 3 + 2);
    assert_eq!(g.vp_public(P1), 0);
    // nothing changes while nothing changes (and nothing is logged again)
    let logged = g.log.len();
    g.update_harbourmaster();
    assert_eq!(g.log.len(), logged);
}

#[test]
fn a_tie_does_not_take_the_card_but_one_more_point_does() {
    let mut g = game();
    // P0: three settlements = 3 points, and the card
    let mine: Vec<usize> = (0..3).map(|i| harbour_corner(&g, i)).collect();
    for &v in &mine {
        settle(&mut g, P0, v);
    }
    g.update_harbourmaster();
    assert_eq!(g.harbourmaster_holder, Some(P0));

    // P1 reaches 3 as well: a tie leaves the card where it is
    let theirs: Vec<usize> = (3..6).map(|i| harbour_corner(&g, i)).collect();
    for &v in &theirs {
        settle(&mut g, P1, v);
        g.update_harbourmaster();
    }
    assert_eq!(g.harbour_points(P1), 3);
    assert_eq!(g.harbourmaster_holder, Some(P0), "a tie is not enough to leapfrog");

    // a city is worth one more than its settlement: P1 passes P0 and steals the card, and its 2 points
    let (p0_before, p1_before) = (g.vp_public(P0), g.vp_public(P1));
    city(&mut g, P1, theirs[0]);
    g.update_harbourmaster();
    assert_eq!(g.harbour_points(P1), 4);
    assert_eq!(g.harbourmaster_holder, Some(P1));
    assert_eq!(g.log.last(), Some(&LogEvent::HarbourmasterTaken { player: P1, points: 4 }));
    assert_eq!(g.vp_public(P0), p0_before - 2);
    assert_eq!(g.vp_public(P1), p1_before + 1 + 2, "the city's extra point and the card");

    // P0 draws level (4 to 4) and still doesn't have it, then pulls ahead (5 to 4) and does
    city(&mut g, P0, mine[0]);
    g.update_harbourmaster();
    assert_eq!(g.harbourmaster_holder, Some(P1));
    city(&mut g, P0, mine[1]);
    g.update_harbourmaster();
    assert_eq!(g.harbour_points(P0), 5);
    assert_eq!(g.harbourmaster_holder, Some(P0));
}

#[test]
fn building_a_settlement_or_a_city_moves_the_card() {
    let mut g = game();
    // P0 starts with a city on one harbour (2 points)...
    let (a, b) = (harbour_corner(&g, 0), harbour_corner(&g, 3));
    city(&mut g, P0, a);
    // ...and builds a settlement on another, joined to a road of theirs
    let road = g.board.vertices[b].edges.at(0);
    g.roads[road] = Some(P0);
    g.players[P0].roads_left -= 1;
    deal(&mut g, P0, Res::new(1, 1, 0, 1, 1));
    assert_eq!(g.harbourmaster_holder, None);
    g.apply(P0, Action::BuildSettlement { vertex: b }).unwrap();
    assert_eq!(g.harbour_points(P0), 3);
    assert_eq!(g.harbourmaster_holder, Some(P0), "building the third point takes the card");

    // P1 has a city and a settlement (3 points: a tie) and upgrades the settlement with a real build
    g.current = P1;
    let (c, d) = (harbour_corner(&g, 6), harbour_corner(&g, 8));
    city(&mut g, P1, c);
    settle(&mut g, P1, d);
    g.update_harbourmaster();
    assert_eq!(g.harbourmaster_holder, Some(P0));
    deal(&mut g, P1, Res::new(0, 0, 3, 2, 0));
    g.apply(P1, Action::BuildCity { vertex: d }).unwrap();
    assert_eq!(g.harbour_points(P1), 4);
    assert_eq!(g.harbourmaster_holder, Some(P1), "upgrading to a city passes the holder");
    assert_eq!(g.log.last(), Some(&LogEvent::HarbourmasterTaken { player: P1, points: 4 }));
}

#[test]
fn lava_that_costs_the_holder_a_point_takes_the_card() {
    // hex and die number (1 to 6) of a lava flow that runs down corner `v`
    fn flow_to(g: &Game, v: usize) -> (usize, u8) {
        let h = g.board.vertices[v].hexes.iter().next().unwrap();
        let i = g.board.hexes[h].vertices.iter().position(|&x| x == v).unwrap();
        (h, i as u8 + 1)
    }

    // Nobody else is close: a demoted city leaves the holder on 2 points, and the card goes back in the box.
    let mut g = game();
    let (a, b) = (harbour_corner(&g, 0), harbour_corner(&g, 3));
    city(&mut g, P0, a);
    settle(&mut g, P0, b);
    g.update_harbourmaster();
    assert_eq!(g.harbourmaster_holder, Some(P0));
    let (hex, die) = flow_to(&g, a);
    g.erupt_with(hex, die);
    assert_eq!(g.buildings[a], Some(Building { owner: P0, city: false }));
    assert_eq!(g.harbour_points(P0), 2);
    assert_eq!(g.harbourmaster_holder, None);
    assert_eq!(g.log.last(), Some(&LogEvent::HarbourmasterLost));
    assert_eq!(g.vp_public(P0), 2, "two settlements, and no card");

    // Someone else is on 3: with the holder knocked down they are the only one at the top, so they take the card.
    let mut g = game();
    let (a, b) = (harbour_corner(&g, 0), harbour_corner(&g, 3));
    city(&mut g, P0, a);
    settle(&mut g, P0, b);
    g.update_harbourmaster();
    for i in 5..8 {
        let v = harbour_corner(&g, i);
        settle(&mut g, P1, v);
        g.update_harbourmaster();
    }
    assert_eq!(g.harbour_points(P1), 3);
    assert_eq!(g.harbourmaster_holder, Some(P0), "P0 got there first and a tie keeps the card");
    let (hex, die) = flow_to(&g, b);
    g.erupt_with(hex, die);
    assert_eq!(g.buildings[b], None, "the settlement is gone");
    assert_eq!(g.harbour_points(P0), 2);
    assert_eq!(g.harbourmaster_holder, Some(P1));
    assert_eq!(g.log.last(), Some(&LogEvent::HarbourmasterTaken { player: P1, points: 3 }));
}

#[test]
fn starting_pieces_count_during_setup() {
    // Two starting cities each: a player who puts their pieces on harbours is the Harbourmaster before the first roll.
    let settings = with(|s| {
        s.harbourmaster = true;
        s.starting_settlements = 1;
        s.starting_cities = 2;
    });
    let mut g = Game::with_settings(names(2), settings);
    let on_harbour = |g: &Game, v: usize| g.board.ports.iter().any(|p| p.a == v || p.b == v);
    while g.phase == Phase::Setup {
        let p = g.current;
        let l = g.legal(p);
        if g.setup_vertex.is_some() {
            g.apply(p, Action::BuildRoad { edge: l.roads[0] }).unwrap();
            continue;
        }
        let city_turn = !l.cities.is_empty();
        let spots = if city_turn { l.cities } else { l.settlements };
        // P0 takes harbours, P1 stays off them
        let v = spots.iter().copied().find(|&v| on_harbour(&g, v) == (p == P0)).expect("a legal spot of the right kind");
        if city_turn {
            g.apply(p, Action::BuildCity { vertex: v }).unwrap();
        } else {
            g.apply(p, Action::BuildSettlement { vertex: v }).unwrap();
        }
    }
    assert_eq!(g.harbour_points(P0), 1 + 2 + 2);
    assert_eq!(g.harbour_points(P1), 0);
    assert_eq!(g.harbourmaster_holder, Some(P0));
    assert!(g.log.iter().any(|e| matches!(e, LogEvent::HarbourmasterTaken { player, .. } if *player == P0)));
    invariants(&g);
}

#[test]
fn the_card_can_win_the_game() {
    // 3 settlements (3 points) and the card (2) reach 5
    let mut g = Game::with_settings(names(2), with(|s| {
        s.harbourmaster = true;
        s.points_to_win = 5;
    }));
    g.phase = Phase::Main;
    g.current = P0;
    g.rolled = true;
    for i in 0..3 {
        let v = harbour_corner(&g, i);
        settle(&mut g, P0, v);
    }
    g.check_win();
    assert_eq!(g.winner, None, "3 points, and the card not yet handed out");
    g.update_harbourmaster();
    g.check_win();
    assert_eq!(g.winner, Some(P0));
    let b = g.vp_breakdown(P0);
    assert_eq!((b.settlements, b.harbourmaster), (3, 2));
    assert_eq!(b.total(), g.vp_total(P0));
}

#[test]
fn the_view_shows_harbour_points_and_who_holds_the_card() {
    let mut g = game();
    let (a, b) = (harbour_corner(&g, 0), harbour_corner(&g, 3));
    city(&mut g, P0, a);
    settle(&mut g, P0, b);
    g.update_harbourmaster();
    let view = serde_json::to_value(g.view(P1, &all_connected(3), &g.longest_roads())).unwrap();
    assert_eq!(view["harbourmaster_holder"], 0);
    assert_eq!(view["players"][0]["harbour_points"], 3);
    assert_eq!(view["players"][1]["harbour_points"], 0);
    assert_eq!(view["settings"]["harbourmaster"], true);
    // A game without the award has no holder and no points to show.
    let off = Game::new(names(3));
    let view = serde_json::to_value(off.view(P1, &all_connected(3), &off.longest_roads())).unwrap();
    assert!(view["harbourmaster_holder"].is_null());
    assert_eq!(view["players"][0]["harbour_points"], 0);
    assert_eq!(view["settings"]["harbourmaster"], false);
}

/// Whole games with the award on, on a board with few harbours and one with many, with and without starting cities.
/// `invariants` (run after every move) checks that the card is always with whoever should hold it, so a way of
/// changing the buildings that forgets `update_harbourmaster` shows up here.
#[test]
fn random_games_with_harbourmaster_keep_the_card_where_the_rules_put_it() {
    let mut rng = rand::thread_rng();
    let mut handed_out = 0;
    for game_no in 0..24 {
        let n = 2 + game_no % 3;
        let settings = with(|s| {
            s.harbourmaster = true;
            s.starting_cities = (game_no % 2) as u8;
        });
        let colors = PALETTE.iter().take(n).map(|c| c.to_string()).collect();
        let map = if game_no % 3 == 2 { "earth" } else { "standard" };
        let mut g = Game::with_options(names(n), colors, TimerMode::VeryFast, settings, map);
        play_random(&mut g, &mut rng);
        invariants(&g);
        if g.harbourmaster_holder.is_some() || g.log.iter().any(|e| matches!(e, LogEvent::HarbourmasterTaken { .. })) {
            handed_out += 1;
        }
    }
    assert!(handed_out > 0, "the card was never handed out in 24 random games");
}
