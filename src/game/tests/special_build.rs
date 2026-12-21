//! The Special Build Phase: after a turn, every other player has a short timed mini-turn to build or buy a development card.

use crate::board::Terrain;
use crate::game::{Action, Building, ClockKind, Game, PALETTE, Phase, Settings, TimerMode, COST_DEV};
use crate::log_event::LogEvent;
use crate::map_def::PlayerRange;
use crate::types::{DevCard, PlayerId, Res, Resource};
use std::time::{Duration, Instant};
use super::support::{deal, into_main, invariants, names, secs, with, P0, P1, P2};

const P3: PlayerId = PlayerId::new(3);
const P4: PlayerId = PlayerId::new(4);

/// A game of `n` players on Earth (the standard map seats only four) in turn order P0, P1, ..., with setup skipped: P0
/// is about to roll.
fn table(n: usize, mode: TimerMode, settings: Settings, t0: Instant) -> Game {
    let colors = PALETTE.iter().take(n).map(|c| c.to_string()).collect();
    let mut g = Game::build(names(n), colors, mode, settings, "earth", false, t0);
    g.phase = Phase::Roll;
    g.current = P0;
    g.sync_clock(t0);
    g
}

/// P0 is in the main phase of their turn, with the Special Build Phase on and five at the table.
fn five(mode: TimerMode, t0: Instant) -> Game {
    let mut g = table(5, mode, Settings::default(), t0);
    into_main(&mut g, P0, t0);
    g
}

/// Give `p` a settlement on a free corner, which also gives them somewhere to build roads from. Returns the corner.
fn settle(g: &mut Game, p: PlayerId) -> usize {
    let v = (0..g.buildings.len()).find(|&v| g.setup_spot_free(v)).expect("a free corner");
    g.buildings[v] = Some(Building { owner: p, city: false });
    g.players[p].settlements_left -= 1;
    g.invalidate_road_lens();
    v
}

/// Seconds left on the running clock at `now`.
fn left(g: &Game, now: Instant) -> f64 {
    g.clock.unwrap().deadline.saturating_duration_since(now).as_secs_f64()
}

fn timed_out_lines(g: &Game) -> usize {
    g.log.iter().filter(|e| matches!(e, LogEvent::TimedOut { .. })).count()
}

#[test]
fn it_is_on_by_default_and_is_played_with_five_players_or_more_and_not_in_speed_mode() {
    let s = Settings::default();
    assert!(s.special_build, "on unless the host switches it off");
    assert!(!s.special_build_for(1) && !s.special_build_for(4), "a table of 4 or fewer doesn't play it");
    assert!(s.special_build_for(5) && s.special_build_for(6) && s.special_build_for(15));
    assert!(!with(|s| s.special_build = false).special_build_for(6), "off is off");
    assert!(!with(|s| s.speed = true).special_build_for(6), "Speed mode has no turns to follow");
    s.validate().unwrap();
}

#[test]
fn the_log_says_when_it_is_switched_off_but_not_when_it_is_left_on_or_irrelevant() {
    assert!(Settings::default().changes().is_empty());
    assert_eq!(with(|s| s.special_build = false).changes(), vec!["Special Build Phase off".to_string()]);
    assert!(with(|s| (s.special_build, s.speed) = (false, true)).changes().iter().all(|c| !c.contains("Special Build")), "Speed mode never has one");
}

#[test]
fn the_other_players_have_a_mini_turn_each_in_turn_order_and_then_the_next_turn_begins() {
    let t0 = Instant::now();
    let mut g = five(TimerMode::Normal, t0);
    g.apply_at(P0, Action::EndTurn, t0).unwrap();
    invariants(&g);
    let mut seen = vec![];
    while g.phase == Phase::SpecialBuild {
        let p = g.current;
        seen.push(p);
        assert_eq!(g.special_queue.len(), 4 - seen.len(), "the players still to go");
        g.apply_at(p, Action::EndTurn, t0).unwrap();
        invariants(&g);
    }
    assert_eq!(seen, vec![P1, P2, P3, P4], "everyone but the player whose turn ended, starting on their left");
    assert_eq!((g.phase, g.current), (Phase::Roll, P1), "then the regular turn of the player after P0");
    assert!(g.special_queue.is_empty());

    // The same again after P1's turn: P2, P3, P4, and P0 last, who has had a turn of their own in between.
    into_main(&mut g, P1, t0);
    g.apply_at(P1, Action::EndTurn, t0).unwrap();
    let mut seen = vec![];
    while g.phase == Phase::SpecialBuild {
        seen.push(g.current);
        g.apply_at(g.current, Action::EndTurn, t0).unwrap();
    }
    assert_eq!(seen, vec![P2, P3, P4, P0]);
    assert_eq!((g.phase, g.current), (Phase::Roll, P2));
}

#[test]
fn the_phase_follows_the_turn_order_and_not_the_seat_numbers() {
    let t0 = Instant::now();
    let mut g = five(TimerMode::Normal, t0);
    g.order = vec![P3, P0, P4, P1, P2];
    into_main(&mut g, P4, t0);
    g.apply_at(P4, Action::EndTurn, t0).unwrap();
    let mut seen = vec![];
    while g.phase == Phase::SpecialBuild {
        seen.push(g.current);
        g.apply_at(g.current, Action::EndTurn, t0).unwrap();
    }
    assert_eq!(seen, vec![P1, P2, P3, P0]);
    assert_eq!((g.phase, g.current), (Phase::Roll, P1));
}

#[test]
fn a_table_of_four_or_a_game_with_the_phase_switched_off_goes_straight_to_the_next_turn() {
    let t0 = Instant::now();
    // (the standard map seats four)
    let mut g = timed4(t0);
    g.apply_at(P0, Action::EndTurn, t0).unwrap();
    assert_eq!((g.phase, g.current), (Phase::Roll, P1));

    let mut g = table(5, TimerMode::Normal, with(|s| s.special_build = false), t0);
    into_main(&mut g, P0, t0);
    g.apply_at(P0, Action::EndTurn, t0).unwrap();
    assert_eq!((g.phase, g.current), (Phase::Roll, P1));
    assert!(g.special_queue.is_empty());
}

/// Four players on the standard map, P0 in the main phase.
fn timed4(t0: Instant) -> Game {
    let colors = PALETTE.iter().take(4).map(|c| c.to_string()).collect();
    let mut g = Game::build(names(4), colors, TimerMode::Normal, Settings::default(), "standard", false, t0);
    into_main(&mut g, P0, t0);
    g
}

#[test]
fn each_mini_turn_is_15_20_30_or_45_seconds_by_the_timer_mode_and_running_out_just_moves_on() {
    for (mode, want) in [(TimerMode::VeryFast, 15), (TimerMode::Fast, 20), (TimerMode::Normal, 30), (TimerMode::Slow, 45)] {
        assert_eq!(mode.special_build_secs(), want);
        let t0 = Instant::now();
        let mut g = five(mode, t0);
        g.apply_at(P0, Action::EndTurn, t0).unwrap();
        let c = g.clock.unwrap();
        assert_eq!((c.kind, c.player, c.total), (ClockKind::SpecialBuild, P1, secs(want)));
        let view = g.public_view(&super::support::all_connected(5), &g.longest_roads());
        assert_eq!(view.timer.as_ref().map(|t| (t.kind, t.total_ms)), Some((ClockKind::SpecialBuild, want * 1000)));
        assert!(!g.tick(t0 + secs(want) - Duration::from_millis(1)), "nothing happens before the deadline");

        // Each mini-turn that runs out gives the next player a whole one of their own, and says nothing in the log.
        let logged = timed_out_lines(&g);
        for (k, next) in [P2, P3, P4].into_iter().enumerate() {
            let now = t0 + secs(want * (k as u64 + 1));
            assert!(g.tick(now));
            assert_eq!((g.phase, g.current), (Phase::SpecialBuild, next));
            let c = g.clock.unwrap();
            assert_eq!((c.kind, c.player, c.total), (ClockKind::SpecialBuild, next, secs(want)));
            assert!((left(&g, now) - want as f64).abs() < 0.01, "a fresh mini-turn");
        }
        // The last one runs out and the roll window of the next regular turn opens, with the whole turn clock behind it.
        let now = t0 + secs(want * 4);
        assert!(g.tick(now));
        assert_eq!((g.phase, g.current), (Phase::Roll, P1));
        assert_eq!(g.clock.unwrap().kind, ClockKind::Roll);
        assert_eq!(g.turn_left, secs(mode.secs()));
        assert_eq!(timed_out_lines(&g), logged, "a mini-turn that was let run out is not a time-out");
        invariants(&g);
    }
}

#[test]
fn a_mini_turn_builds_and_buys_and_nothing_else() {
    let t0 = Instant::now();
    let mut g = five(TimerMode::Normal, t0);
    let v = settle(&mut g, P1);
    // exactly a road (1 brick, 1 lumber), a city (3 ore, 2 grain) and a development card (1 ore, 1 grain, 1 wool)
    deal(&mut g, P1, Res::new(1, 1, 4, 3, 1));
    g.deck = vec![DevCard::Knight];
    g.players[P1].dev[DevCard::Knight] = 1; // a card from an earlier turn: still not playable now
    g.apply_at(P0, Action::EndTurn, t0).unwrap();
    assert_eq!(g.current, P1);
    let deadline = g.clock.unwrap().deadline;

    // Only the player whose mini-turn it is may do anything.
    let road = g.legal(P1).roads[0];
    assert!(g.legal(P2).roads.is_empty());
    assert_eq!(g.apply_at(P2, Action::BuildRoad { edge: road }, t0).unwrap_err(), "It's not your turn");
    assert!(g.apply_at(P2, Action::EndTurn, t0).is_err());

    // Building and buying work, with the cards in hand, and earn no extra time.
    g.apply_at(P1, Action::BuildRoad { edge: road }, t0 + secs(5)).unwrap();
    assert_eq!(g.roads[road], Some(P1));
    assert_eq!(g.players[P1].hand, Res::new(0, 0, 4, 3, 1));
    g.apply_at(P1, Action::BuildCity { vertex: v }, t0 + secs(6)).unwrap();
    assert_eq!(g.buildings[v], Some(Building { owner: P1, city: true }));
    assert_eq!(g.players[P1].hand, Res::new(0, 0, 1, 1, 1));
    g.apply_at(P1, Action::BuyDev, t0 + secs(7)).unwrap();
    assert_eq!(g.players[P1].hand, Res::ZERO);
    assert_eq!(g.players[P1].dev_new[DevCard::Knight], 1);
    assert_eq!(g.clock.unwrap().deadline, deadline, "building in the phase earns no time");
    assert_eq!(g.log.iter().filter(|e| matches!(e, LogEvent::BuiltRoad { .. } | LogEvent::BuiltCity { .. } | LogEvent::BoughtDevCard { .. })).count(), 3);

    // Everything else is refused, and says why.
    let refused = |g: &mut Game, a: Action| g.apply_at(P1, a, t0 + secs(8)).unwrap_err();
    assert!(refused(&mut g, Action::BankTrade { give: Resource::Ore, get: Resource::Wool }).contains("Special Build"));
    assert!(refused(&mut g, Action::OfferTrade { give: Res::new(1, 0, 0, 0, 0), want: Res::new(0, 1, 0, 0, 0) }).contains("Special Build"));
    assert!(refused(&mut g, Action::PlayKnight).contains("Special Build"));
    assert!(refused(&mut g, Action::PlayYearOfPlenty { a: Resource::Ore, b: Resource::Ore }).contains("Special Build"));
    assert!(refused(&mut g, Action::PlayMonopoly { resource: Resource::Ore }).contains("Special Build"));
    assert!(refused(&mut g, Action::PlayRoadBuilding).contains("Special Build"));
    assert!(!refused(&mut g, Action::Roll).is_empty());
    assert_eq!(g.players[P1].knights, 0);
    assert_eq!(g.phase, Phase::SpecialBuild);
    invariants(&g);
}

#[test]
fn a_card_bought_in_the_phase_is_playable_from_the_buyers_next_regular_turn() {
    let t0 = Instant::now();
    let mut g = five(TimerMode::Normal, t0);
    deal(&mut g, P1, COST_DEV);
    g.deck = vec![DevCard::Knight];
    g.apply_at(P0, Action::EndTurn, t0).unwrap();
    g.apply_at(P1, Action::BuyDev, t0).unwrap();
    assert_eq!((g.players[P1].dev_new[DevCard::Knight], g.players[P1].dev[DevCard::Knight]), (1, 0));
    g.apply_at(P1, Action::EndTurn, t0).unwrap();
    assert_eq!((g.players[P1].dev_new[DevCard::Knight], g.players[P1].dev[DevCard::Knight]), (0, 1), "ready as the mini-turn ends");
    for p in [P2, P3, P4] {
        g.apply_at(p, Action::EndTurn, t0).unwrap();
    }
    // P1's own turn: the Knight can be played, even before the roll.
    assert_eq!((g.phase, g.current), (Phase::Roll, P1));
    g.apply_at(P1, Action::PlayKnight, t0).unwrap();
    assert_eq!(g.phase, Phase::MoveRobber);
}

#[test]
fn a_diamond_buys_a_development_card_in_a_mini_turn_too() {
    let t0 = Instant::now();
    let mut g = five(TimerMode::Normal, t0);
    g.players[P1].diamonds = 1;
    g.apply_at(P0, Action::EndTurn, t0).unwrap();
    g.apply_at(P1, Action::BuyDevWithDiamond, t0).unwrap();
    assert_eq!((g.players[P1].diamonds, g.players[P1].dev_new.total()), (0, 1));
    assert!(g.apply_at(P1, Action::BuyDevWithDiamond, t0).is_err());
}

#[test]
fn legal_places_are_listed_in_a_mini_turn_for_its_player_only() {
    let t0 = Instant::now();
    let mut g = five(TimerMode::Normal, t0);
    let v = settle(&mut g, P1);
    g.apply_at(P0, Action::EndTurn, t0).unwrap();
    assert!(!g.legal(P1).roads.is_empty());
    assert!(g.legal(P1).cities.contains(&v));
    assert!(g.legal(P0).roads.is_empty() && g.legal(P2).cities.is_empty(), "nobody else is to build");
}

#[test]
fn points_reached_in_a_mini_turn_win_only_when_the_players_own_turn_begins() {
    for by_timeout in [false, true] {
        let t0 = Instant::now();
        let mut g = five(TimerMode::Normal, t0);
        assert_eq!(g.settings.points_to_win, 10, "the points to win scale for a table of five");
        g.players[P2].dev[DevCard::VictoryPoint] = 10;
        let mut now = t0;
        let end_mini_turn = |g: &mut Game, now: &mut Instant| {
            if by_timeout {
                *now += secs(31);
                assert!(g.tick(*now));
            } else {
                g.apply_at(g.current, Action::EndTurn, *now).unwrap();
            }
        };
        g.apply_at(P0, Action::EndTurn, now).unwrap();
        // P2's mini-turn, in the middle of the phase: P2 has 10 points and acts, and nobody has won.
        end_mini_turn(&mut g, &mut now); // P1
        assert_eq!(g.current, P2);
        deal(&mut g, P2, COST_DEV);
        g.apply_at(P2, Action::BuyDev, now).unwrap();
        assert_eq!((g.phase, g.winner), (Phase::SpecialBuild, None), "not on somebody else's turn");
        end_mini_turn(&mut g, &mut now); // P2
        end_mini_turn(&mut g, &mut now); // P3
        end_mini_turn(&mut g, &mut now); // P4: P1's turn begins
        assert_eq!((g.phase, g.current, g.winner), (Phase::Roll, P1, None), "P1 has not reached the target");

        // P1's turn, then the phase again with P2 first; P0 is last and ends it.
        into_main(&mut g, P1, now);
        g.apply_at(P1, Action::EndTurn, now).unwrap();
        for _ in 0..3 {
            end_mini_turn(&mut g, &mut now); // P2, P3, P4
            assert_eq!((g.phase, g.winner), (Phase::SpecialBuild, None));
        }
        assert_eq!(g.current, P0);
        end_mini_turn(&mut g, &mut now); // P0: P2's turn begins
        assert_eq!((g.phase, g.winner), (Phase::GameOver, Some(P2)), "held until their turn, and then the win is theirs (timeout: {by_timeout})");
        assert!(g.log.iter().any(|e| matches!(e, LogEvent::Won { player, .. } if *player == P2)));
    }
}

#[test]
fn points_lost_before_the_players_turn_are_not_won() {
    let t0 = Instant::now();
    let mut g = five(TimerMode::Normal, t0);
    g.players[P1].dev[DevCard::VictoryPoint] = 10;
    g.apply_at(P0, Action::EndTurn, t0).unwrap();
    // (P1 is the next regular turn: the cards are gone by the end of the phase, as if taken away by another's award)
    g.apply_at(P1, Action::EndTurn, t0).unwrap();
    g.players[P1].dev[DevCard::VictoryPoint] = 9;
    for p in [P2, P3, P4] {
        g.apply_at(p, Action::EndTurn, t0).unwrap();
    }
    assert_eq!((g.phase, g.current, g.winner), (Phase::Roll, P1, None));
}

/// Five seats on the flower map with the hex at `hex` under mist, and P1 with a settlement at the free end of a road into it.
fn mist_table(hex: usize, t0: Instant) -> (Game, usize) {
    let mut def = crate::builtin::flower();
    def.players = PlayerRange { min: 2, max: 6 };
    def.hexes[hex].mist = true;
    let colors = PALETTE.iter().take(5).map(|c| c.to_string()).collect();
    let mut g = Game::try_with_def(names(5), colors, TimerMode::Normal, Settings::default(), "flower", &def).unwrap();
    g.board.hexes[hex].terrain = Terrain::Gold;
    g.board.hexes[hex].number = Some(5);
    let (a, e) = (0..g.board.edges.len())
        .filter(|&e| !g.board.edges[e].bridge)
        .find_map(|e| {
            let edge = &g.board.edges[e];
            [(edge.a, edge.b), (edge.b, edge.a)].into_iter().find(|&(a, b)| !g.touches_mist(a) && g.touches_mist(b)).map(|(a, _)| (a, e))
        })
        .expect("a road leads into the mist");
    g.buildings[a] = Some(Building { owner: P1, city: false });
    g.players[P1].settlements_left -= 1;
    g.order = vec![P0, P1, P2, P3, P4];
    g.phase = Phase::Main;
    g.current = P0;
    g.rolled = true;
    g.sync_clock(t0);
    (g, e)
}

#[test]
fn a_free_pick_from_a_road_in_a_mini_turn_goes_back_to_the_mini_turn_with_the_time_that_was_left() {
    let t0 = Instant::now();
    let (mut g, road) = mist_table(1, t0);
    deal(&mut g, P1, Res::new(1, 1, 0, 0, 0));
    g.apply_at(P0, Action::EndTurn, t0).unwrap();
    assert_eq!((g.phase, g.current), (Phase::SpecialBuild, P1));

    // The road turns a gold field over: P1 picks a free card, with the pick's own clock, and the mini-turn waits.
    g.apply_at(P1, Action::BuildRoad { edge: road }, t0 + secs(10)).unwrap();
    assert_eq!(g.phase, Phase::VolcanoPick);
    assert_eq!(g.clock.unwrap().kind, ClockKind::Volcano);
    g.apply_at(P1, Action::VolcanoPick { resource: Resource::Ore }, t0 + secs(12)).unwrap();
    assert_eq!((g.phase, g.current), (Phase::SpecialBuild, P1), "back to P1's mini-turn, not on to the next");
    assert_eq!(g.players[P1].hand, Res::new(0, 0, 1, 0, 0));
    let c = g.clock.unwrap();
    assert_eq!((c.kind, c.player), (ClockKind::SpecialBuild, P1));
    assert!((left(&g, t0 + secs(12)) - 20.0).abs() < 0.01, "10 of the 30 seconds were used before the pick: {} left", left(&g, t0 + secs(12)));
    invariants(&g);

    // It still ends when its time is up, and the next player's mini-turn is a whole one.
    assert!(!g.tick(t0 + secs(31)));
    assert!(g.tick(t0 + secs(32)));
    assert_eq!(g.current, P2);
    assert!((left(&g, t0 + secs(32)) - 30.0).abs() < 0.01);
}

#[test]
fn random_games_at_tables_of_five_to_eight_keep_every_invariant_and_refuse_what_the_phase_forbids() {
    use rand::SeedableRng;
    for (i, n) in [5usize, 6, 7, 8].into_iter().enumerate() {
        let mut rng = rand::rngs::StdRng::seed_from_u64(0x5B + i as u64);
        let colors = PALETTE.iter().take(n).map(|c| c.to_string()).collect();
        let mut g = Game::with_options(names(n), colors, TimerMode::Normal, Settings::default(), "earth");
        super::support::play_random(&mut g, &mut rng);
        invariants(&g);
        let built = g.log.iter().filter(|e| matches!(e, LogEvent::BuiltRoad { .. } | LogEvent::BuiltSettlement { .. })).count();
        assert!(built > 0, "the game got going");
    }
}
