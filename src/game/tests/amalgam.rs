//! The Amalgam of Abundance: every corner makes its own resource.

use crate::board::Terrain;
use crate::game::{Action, Building, Game, PALETTE, Phase, Settings, TimerMode};
use crate::log_event::LogEvent;
use crate::map_def::{HexRef, MapDef, Slot};
use crate::terrain::AMALGAM_CORNERS;
use crate::types::{PlayerId, Res, Resource};
use std::time::Instant;
use rand::SeedableRng;
use rand::rngs::StdRng;
use super::support::{deal, into_main, names, play_random, P0, P1};

const NUMBER: u8 = 8;

/// The flower map with an amalgam numbered 8 in the middle (hex 0); the robber starts on hex 4.
fn def() -> MapDef {
    let mut def = crate::builtin::flower();
    def.hexes[0].terrain = Slot::Fixed(Terrain::AmalgamOfAbundance);
    def.hexes[0].number = Slot::Fixed(NUMBER);
    let at = &def.hexes[4];
    def.robber_start = Some(HexRef { q: at.q, r: at.r });
    def
}

fn start(def: &MapDef) -> Game {
    let colors = PALETTE.iter().take(2).map(|c| c.to_string()).collect();
    Game::try_with_def(names(2), colors, TimerMode::Normal, Settings::default(), "amalgam", def).unwrap()
}

fn put(g: &mut Game, hex: usize, corner: usize, p: PlayerId, city: bool) -> usize {
    let v = g.board.hexes[hex].vertices[corner];
    g.buildings[v] = Some(Building { owner: p, city });
    v
}

fn one(r: Option<Resource>, n: u8) -> Res {
    let mut cards = Res::ZERO;
    if let Some(r) = r {
        cards[r] = n;
    }
    cards
}

/// A game with one building on corner `corner` of the amalgam, after its number is rolled.
fn rolled(corner: usize, city: bool, prepare: impl FnOnce(&mut Game, usize)) -> Game {
    let mut g = start(&def());
    // Only the amalgam may carry an 8, so the hands are exact.
    for h in g.board.hexes.iter_mut().skip(1) {
        h.number = h.number.map(|_| 2);
    }
    let v = put(&mut g, 0, corner, P0, city);
    prepare(&mut g, v);
    g.distribute(NUMBER);
    g
}

#[test]
fn each_corner_pays_its_own_resource_and_a_city_twice_that() {
    for (corner, &r) in AMALGAM_CORNERS.iter().enumerate() {
        for (city, n) in [(false, 1), (true, 2)] {
            assert_eq!(rolled(corner, city, |_, _| {}).players[P0].hand, one(r, n), "corner {corner}");
        }
    }
}

#[test]
fn the_robber_blocks_every_corner_but_not_a_walled_city() {
    for (corner, &r) in AMALGAM_CORNERS.iter().enumerate() {
        let g = rolled(corner, false, |g, _| g.robber = 0);
        assert_eq!(g.players[P0].hand, Res::ZERO);
        assert_eq!(g.players[P0].stats.blocked, u32::from(r.is_some()));
        let walled = rolled(corner, true, |g, v| {
            g.robber = 0;
            g.walls.push(v);
        });
        assert_eq!(walled.players[P0].hand, one(r, 2));
    }
}

#[test]
fn a_last_starting_settlement_is_paid_for_its_corner() {
    for (corner, &r) in AMALGAM_CORNERS.iter().enumerate() {
        let mut g = start(&def());
        // A corner of the middle hex also touches two rim hexes: make them deserts so only the amalgam pays.
        for h in g.board.hexes.iter_mut().skip(1) {
            h.terrain = Terrain::Desert;
            h.number = None;
        }
        g.setup_idx = g.n;
        let (p, v) = (g.current, g.board.hexes[0].vertices[corner]);
        g.apply(p, Action::BuildSettlement { vertex: v }).unwrap();
        assert_eq!(g.players[p].hand, one(r, 1), "corner {corner}");
    }
}

/// P0 builds a road along side `side` of an amalgam under mist (hex 1).
fn road_along(side: usize, prepare: impl FnOnce(&mut Game)) -> Game {
    let mut def = crate::builtin::flower();
    def.hexes[1].mist = true;
    let mut g = start(&def);
    // Hex 1 is dealt from the pool: decide what it is afterwards (mist doesn't care).
    g.board.hexes[1].terrain = Terrain::AmalgamOfAbundance;
    g.board.hexes[1].number = Some(NUMBER);
    let corners = g.board.hexes[1].vertices;
    let (a, b) = (corners[side], corners[(side + 1) % 6]);
    let edge = g.board.edges.iter().position(|e| (e.a, e.b) == (a, b) || (e.a, e.b) == (b, a)).unwrap();
    put(&mut g, 1, side, P0, false);
    into_main(&mut g, P0, Instant::now());
    assert_eq!(g.phase, Phase::Main);
    deal(&mut g, P0, Res::new(1, 1, 0, 0, 0));
    prepare(&mut g);
    g.apply(P0, Action::BuildRoad { edge }).unwrap();
    g
}

#[test]
fn a_road_along_a_side_turns_it_over_and_pays_for_both_corners() {
    for side in 0..6 {
        let g = road_along(side, |_| {});
        let (a, b) = (AMALGAM_CORNERS[side], AMALGAM_CORNERS[(side + 1) % 6]);
        let mut want = one(a, 1);
        if let Some(r) = b {
            want[r] += 1;
        }
        assert_eq!(g.players[P0].hand, want, "side {side}");
        let cards = g.log.iter().find_map(|e| match e {
            LogEvent::MistLifted { card, second, .. } => Some([*card, *second]),
            _ => None,
        });
        assert_eq!(cards.unwrap().into_iter().flatten().count(), usize::from(want.total() as u8), "side {side}");
    }
}

#[test]
fn an_empty_pile_in_the_bank_keeps_only_its_own_card_back() {
    let g = road_along(2, |g| g.bank[Resource::Wool] = 0);
    assert_eq!(g.players[P0].hand, one(Some(Resource::Ore), 1));
    assert_eq!(g.players[P1].hand, Res::ZERO);
}

#[test]
fn random_games_on_a_board_full_of_them_keep_the_books_straight() {
    for seed in 0..8 {
        let mut g = start(&def());
        for h in g.board.hexes.iter_mut().filter(|h| h.number.is_some()) {
            h.terrain = Terrain::AmalgamOfAbundance;
        }
        play_random(&mut g, &mut StdRng::seed_from_u64(seed));
    }
}
