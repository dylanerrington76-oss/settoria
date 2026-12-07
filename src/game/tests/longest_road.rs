//! The two Longest Road searches (the plain one in `scoring.rs` and the treewidth one in `road_treewidth.rs`) always give
//! the same length, and `Game::longest_road` picks one of them by the game's `max_roads`.

use crate::game::road_treewidth::{longest_trail, MAX_BAG};
use crate::game::scoring::TREEWIDTH_MIN_ROADS;
use crate::game::{Building, Game};
use crate::types::PlayerId;
use rand::rngs::StdRng;
use rand::seq::SliceRandom;
use rand::{Rng, SeedableRng};
use std::time::{Duration, Instant};
use super::support::{names, P0, P1, P2};

/// The longest trail by trying every one, written straight from the rules (not sharing anything with either search): a
/// trail may start anywhere, and stops at a blocked corner it arrives at.
fn brute(edges: &[(usize, usize)], blocked: &[usize]) -> usize {
    fn go(edges: &[(usize, usize)], blocked: &[usize], used: &mut [bool], at: usize, len: usize, arrived: bool) -> usize {
        if arrived && blocked.contains(&at) {
            return len;
        }
        let mut best = len;
        for (i, &(a, b)) in edges.iter().enumerate() {
            if !used[i] && (a == at || b == at) {
                used[i] = true;
                best = best.max(go(edges, blocked, used, if a == at { b } else { a }, len + 1, true));
                used[i] = false;
            }
        }
        best
    }
    let mut used = vec![false; edges.len()];
    let mut best = 0;
    for &(a, b) in edges {
        for v in [a, b] {
            best = best.max(go(edges, blocked, &mut used, v, 0, false));
        }
    }
    best
}

fn trail(edges: &[(usize, usize)], blocked: &[usize]) -> usize {
    longest_trail(edges, &|v| blocked.contains(&v)).expect("narrow enough")
}

fn path(n: usize) -> Vec<(usize, usize)> {
    (0..n).map(|i| (i, i + 1)).collect()
}

fn cycle(n: usize) -> Vec<(usize, usize)> {
    (0..n).map(|i| (i, (i + 1) % n)).collect()
}

fn complete(n: usize) -> Vec<(usize, usize)> {
    (0..n).flat_map(|a| (a + 1..n).map(move |b| (a, b))).collect()
}

#[test]
fn no_roads_is_zero_and_one_road_is_one() {
    assert_eq!(trail(&[], &[]), 0);
    assert_eq!(trail(&[(3, 9)], &[]), 1);
    assert_eq!(trail(&[(3, 9)], &[3, 9]), 1, "both ends blocked: it is still a road");
}

#[test]
fn known_shapes() {
    assert_eq!(trail(&path(12), &[]), 12);
    assert_eq!(trail(&cycle(6), &[]), 6);
    assert_eq!(trail(&cycle(3), &[]), 3);
    // Two triangles sharing a corner: one trail goes round both.
    assert_eq!(trail(&[(0, 1), (1, 2), (2, 0), (0, 3), (3, 4), (4, 0)], &[]), 6);
    // A star: in and out again, no more.
    assert_eq!(trail(&[(0, 1), (0, 2), (0, 3)], &[]), 2);
    assert_eq!(trail(&[(0, 1), (0, 2), (0, 3), (0, 4), (0, 5)], &[]), 2);
    // A triangle with a tail: tail, then round the triangle.
    assert_eq!(trail(&[(0, 1), (1, 2), (2, 3), (3, 1)], &[]), 4);
    // Complete graphs: odd ones have no odd corner, so every road is used; 4, 6 and 8 corners have 4, 6 and 8 odd
    // corners, and each road left out fixes at most 2 of them.
    assert_eq!(trail(&complete(4), &[]), 5);
    assert_eq!(trail(&complete(5), &[]), 10);
    assert_eq!(trail(&complete(6), &[]), 13);
    assert_eq!(trail(&complete(7), &[]), 21);
    assert_eq!(trail(&complete(8), &[]), 25);
    // Two separate pieces: the better one counts, they can't be joined.
    let mut apart = path(4);
    apart.extend(path(7).into_iter().map(|(a, b)| (a + 100, b + 100)));
    assert_eq!(trail(&apart, &[]), 7);
}

#[test]
fn a_blocked_corner_ends_a_trail_but_can_start_one() {
    // 0-1-2-3-4 with an opponent on corner 2: two roads on each side, which can't be joined.
    assert_eq!(trail(&path(4), &[2]), 2);
    // Blocked at the end changes nothing.
    assert_eq!(trail(&path(4), &[0, 4]), 4);
    // A ring with one blocked corner: start there, go round, and stop on arriving back.
    assert_eq!(trail(&cycle(6), &[0]), 6);
    // A ring with two blocked corners can't be gone round, as neither can be passed: the longer side is the best (4 of 6).
    assert_eq!(trail(&cycle(6), &[0, 2]), 4);
    // A blocked corner where three roads meet: it can be the start and the end of one trail, not a crossing.
    assert_eq!(trail(&[(0, 1), (0, 2), (0, 3), (1, 2)], &[0]), 3);
    assert_eq!(trail(&[(0, 1), (0, 2), (0, 3), (1, 2)], &[]), 4);
}

#[test]
fn the_treewidth_search_matches_a_brute_force_on_random_graphs() {
    let mut rng = StdRng::seed_from_u64(0x5e77_0121);
    for round in 0..2500 {
        let corners = rng.gen_range(2..=9);
        let all = complete(corners);
        let count = rng.gen_range(1..=all.len().min(12));
        let edges: Vec<(usize, usize)> = all.choose_multiple(&mut rng, count).copied().collect();
        let blocked: Vec<usize> = (0..corners).filter(|_| rng.gen_bool(0.25)).collect();
        assert_eq!(trail(&edges, &blocked), brute(&edges, &blocked), "round {round}: {edges:?} blocked {blocked:?}");
    }
}

#[test]
fn corner_numbers_do_not_matter() {
    let edges = [(7, 1000), (1000, 52), (52, 7), (52, 3), (3, 999_999)];
    assert_eq!(trail(&edges, &[]), brute(&edges, &[]));
    assert_eq!(trail(&edges, &[3]), brute(&edges, &[3]));
}

#[test]
fn a_network_too_tangled_for_the_bags_is_declined() {
    // (Declined at once: the first corner already has a bag of MAX_BAG + 1.)
    assert!(longest_trail(&complete(MAX_BAG + 1), &|_| false).is_none());
}

// ---- on a real board ----

/// `size` roads of one connected cluster, grown from a random road by adding random roads that touch it. Compact
/// clusters are full of cycles, which is what makes a longest road hard to find.
fn cluster(g: &Game, size: usize, rng: &mut impl Rng) -> Vec<usize> {
    let mut chosen = vec![rng.gen_range(0..g.board.edges.len())];
    while chosen.len() < size {
        let reach: Vec<usize> = chosen
            .iter()
            .flat_map(|&e| [g.board.edges[e].a, g.board.edges[e].b])
            .flat_map(|v| g.board.vertices[v].edges.to_vec())
            .filter(|e| !chosen.contains(e))
            .collect();
        match reach.choose(rng) {
            Some(&e) => chosen.push(e),
            None => break,
        }
    }
    chosen
}

/// A spanning tree of the board's corners with a few extra roads: a big network that is nearly a tree, so that even
/// the plain search can finish it.
fn near_tree(g: &Game, extra: usize, rng: &mut impl Rng) -> Vec<usize> {
    let mut seen = vec![false; g.board.vertices.len()];
    let mut edges = Vec::new();
    seen[0] = true;
    loop {
        let open: Vec<usize> = (0..g.board.edges.len())
            .filter(|&e| seen[g.board.edges[e].a] != seen[g.board.edges[e].b])
            .collect();
        let Some(&e) = open.choose(rng) else { break };
        seen[g.board.edges[e].a] = true;
        seen[g.board.edges[e].b] = true;
        edges.push(e);
    }
    let rest: Vec<usize> = (0..g.board.edges.len()).filter(|e| !edges.contains(e)).collect();
    edges.extend(rest.choose_multiple(rng, extra));
    edges
}

fn game_with(roads: &[usize], owner: PlayerId, max_roads: u8) -> Game {
    let mut g = Game::new(names(3));
    g.settings.max_roads = max_roads;
    for &e in roads {
        g.roads[e] = Some(owner);
    }
    g
}

fn build_somewhere(g: &mut Game, owner: PlayerId, count: usize, rng: &mut impl Rng) {
    for v in (0..g.board.vertices.len()).collect::<Vec<_>>().choose_multiple(rng, count) {
        g.buildings[*v] = Some(Building { owner, city: rng.gen_bool(0.3) });
    }
}

fn both_searches(g: &Game, p: PlayerId) -> (usize, usize) {
    (g.longest_road_dfs(p), g.longest_road_treewidth(p).expect("narrow enough"))
}

#[test]
fn the_searches_agree_on_clusters_with_opposing_buildings() {
    let mut rng = StdRng::seed_from_u64(0x0d15_ea5e);
    for round in 0..400 {
        let probe = Game::new(names(3));
        let size = rng.gen_range(1..=17);
        let roads = cluster(&probe, size, &mut rng);
        let mut g = game_with(&roads, P0, 15);
        // An opponent's pieces here and there (some on the cluster's corners, some elsewhere) and a few of P0's own, which block nothing.
        let (foe, own) = (rng.gen_range(0..=6), rng.gen_range(0..=3));
        build_somewhere(&mut g, P1, foe, &mut rng);
        for v in 0..g.board.vertices.len() {
            if g.buildings[v].is_none() && own > 0 && rng.gen_bool(own as f64 / 54.0) {
                g.buildings[v] = Some(Building { owner: P0, city: false });
            }
        }
        // A few scattered roads for P1 too, whose buildings (and P0's) block each other's.
        let mut rest: Vec<usize> = (0..g.board.edges.len()).filter(|e| !roads.contains(e)).collect();
        rest.shuffle(&mut rng);
        for &e in rest.iter().take(rng.gen_range(0..=8)) {
            g.roads[e] = Some(P1);
        }
        for p in [P0, P1] {
            let (dfs, dp) = both_searches(&g, p);
            assert_eq!(dfs, dp, "round {round}, {p:?}: roads {roads:?}");
        }
    }
}

#[test]
fn the_searches_agree_on_scattered_roads() {
    let mut rng = StdRng::seed_from_u64(0xfeed_f00d);
    for round in 0..300 {
        let probe = Game::new(names(3));
        let mut roads: Vec<usize> = (0..probe.board.edges.len()).collect();
        roads.shuffle(&mut rng);
        roads.truncate(rng.gen_range(1..=22));
        let mut g = game_with(&roads, P2, 15);
        build_somewhere(&mut g, P0, rng.gen_range(0..=8), &mut rng);
        let (dfs, dp) = both_searches(&g, P2);
        assert_eq!(dfs, dp, "round {round}: roads {roads:?}");
    }
}

#[test]
fn the_searches_agree_on_networks_of_40_roads_and_more() {
    // The sizes the treewidth search is for; the plain search can still do these because the networks are nearly trees.
    let mut rng = StdRng::seed_from_u64(0xb16_b00b5);
    for round in 0..40 {
        let probe = Game::new(names(2));
        let roads = near_tree(&probe, rng.gen_range(1..=3), &mut rng);
        assert!(roads.len() >= 40, "the standard board has 54 corners");
        let mut g = game_with(&roads, P0, 50);
        build_somewhere(&mut g, P1, rng.gen_range(0..=5), &mut rng);
        let (dfs, dp) = both_searches(&g, P0);
        assert_eq!(dfs, dp, "round {round}: roads {roads:?}");
    }
}

/// The roads round `hexes` hexes that touch each other, every side of each: a filled-in lattice, the tangle that
/// makes a longest road hard to find (every corner is a choice of ways on).
fn filled_hexes(g: &Game, hexes: usize, rng: &mut impl Rng) -> Vec<usize> {
    let touching = |a: usize, b: usize| g.board.hexes[a].vertices.iter().filter(|v| g.board.hexes[b].vertices.contains(v)).count() >= 2;
    let mut chosen = vec![rng.gen_range(0..g.board.hexes.len())];
    while chosen.len() < hexes {
        let next: Vec<usize> = (0..g.board.hexes.len()).filter(|h| !chosen.contains(h) && chosen.iter().any(|&c| touching(c, *h))).collect();
        chosen.push(*next.choose(rng).expect("the board has more hexes"));
    }
    let mut roads = Vec::new();
    for &h in &chosen {
        let corners = g.board.hexes[h].vertices;
        for i in 0..6 {
            let (a, b) = (corners[i], corners[(i + 1) % 6]);
            let e = (0..g.board.edges.len())
                .find(|&e| (g.board.edges[e].a, g.board.edges[e].b) == (a, b) || (g.board.edges[e].a, g.board.edges[e].b) == (b, a))
                .expect("a hex side is an edge");
            if !roads.contains(&e) {
                roads.push(e);
            }
        }
    }
    roads
}

#[test]
fn the_searches_agree_on_filled_in_lattices_up_to_50_roads() {
    // The hard shape, at the sizes the treewidth search is for (a blob of 8 to 11 hexes is 35 to 50 roads or so). The plain
    // search is still able to finish these, so the two can be compared exactly, with an opponent's buildings cutting corners.
    let mut rng = StdRng::seed_from_u64(0xdeca_fbad);
    let (mut checked, mut biggest) = (0, 0);
    for round in 0..40 {
        let probe = Game::new(names(2));
        let roads = filled_hexes(&probe, rng.gen_range(8..=11), &mut rng);
        if roads.len() > 50 {
            continue; // more than a player can have
        }
        let mut g = game_with(&roads, P0, 50);
        build_somewhere(&mut g, P1, rng.gen_range(0..=4) * (round % 2), &mut rng);
        let (dfs, dp) = both_searches(&g, P0);
        assert_eq!(dfs, dp, "round {round}: roads {roads:?}");
        (checked, biggest) = (checked + 1, biggest.max(roads.len()));
    }
    assert!(checked >= 20 && biggest >= 44, "covered {checked} networks, the biggest of {biggest} roads");
}

#[test]
fn a_whole_board_of_roads_is_searched_at_once() {
    // All 72 roads of the standard board: beyond the 50 a player can have, and beyond what trying every trail can do in
    // any useful time. There is nothing to compare with, so the answer is held between what a walk finds and the most any
    // trail could have: a connected network with 2t odd corners loses at least t - 1 roads.
    let mut rng = StdRng::seed_from_u64(0xdeca_fbad);
    let probe = Game::new(names(2));
    let roads: Vec<usize> = (0..probe.board.edges.len()).collect();
    let g = game_with(&roads, P0, 50);
    let t0 = Instant::now();
    let len = g.longest_road_treewidth(P0).expect("a hex board's roads are narrow");
    assert!(t0.elapsed() < Duration::from_secs(20), "took {:?}", t0.elapsed());

    let odd = (0..g.board.vertices.len())
        .filter(|&v| g.board.vertices[v].edges.iter().filter(|&e| g.roads[e] == Some(P0)).count() % 2 == 1)
        .count();
    let ceiling = roads.len() - (odd / 2).saturating_sub(1);
    assert!(len <= ceiling, "{len} > {ceiling}");
    let floor = (0..500).map(|_| random_walk(&g, P0, &mut rng)).max().unwrap();
    assert!(len >= floor, "{len} < {floor}: a walk found a longer road");
}

/// One random walk along `p`'s roads, never reusing a road: a length that some trail really has.
fn random_walk(g: &Game, p: PlayerId, rng: &mut impl Rng) -> usize {
    let own: Vec<usize> = (0..g.roads.len()).filter(|&e| g.roads[e] == Some(p)).collect();
    let mut used = vec![false; g.roads.len()];
    let mut at = g.board.edges[*own.choose(rng).unwrap()].a;
    let mut len = 0;
    loop {
        let next: Vec<usize> = g.board.vertices[at].edges.iter().filter(|&e| g.roads[e] == Some(p) && !used[e]).collect();
        let Some(&e) = next.choose(rng) else { return len };
        used[e] = true;
        at = g.board.edges[e].other(at);
        len += 1;
    }
}

// ---- the hybrid ----

#[test]
fn max_roads_chooses_the_search() {
    assert_eq!(TREEWIDTH_MIN_ROADS, 40);
    for (max_roads, treewidth) in [(10, false), (15, false), (39, false), (40, true), (41, true), (50, true)] {
        let mut g = Game::new(names(2));
        g.settings.max_roads = max_roads;
        assert_eq!(g.uses_treewidth_search(), treewidth, "max roads {max_roads}");
    }
}

#[test]
fn longest_road_gives_the_same_length_whichever_search_the_setting_picks() {
    let mut rng = StdRng::seed_from_u64(0x1234_5678);
    for _ in 0..60 {
        let probe = Game::new(names(2));
        let roads = cluster(&probe, rng.gen_range(1..=16), &mut rng);
        let mut g = game_with(&roads, P0, 15);
        build_somewhere(&mut g, P1, rng.gen_range(0..=4), &mut rng);
        let old = g.longest_road(P0);
        g.settings.max_roads = 40;
        assert_eq!(g.longest_road(P0), old);
        assert_eq!(g.longest_roads()[P0], old);
    }
}

#[test]
fn the_award_follows_the_treewidth_search_in_a_big_game() {
    let mut g = Game::new(names(3));
    g.settings.max_roads = 50;
    g.phase = crate::game::Phase::Main;
    let path = super::support::line_of_roads(&mut g, P0, 8);
    g.update_longest_road();
    assert_eq!(g.longest_road(P0), 8);
    assert_eq!(g.longest_road_holder, Some(P0));

    // An opponent's settlement in the middle breaks the road, and the award with it (no one else has 5).
    let mid = {
        let (e1, e2) = (&g.board.edges[path[3]], &g.board.edges[path[4]]);
        [e1.a, e1.b].into_iter().find(|v| *v == e2.a || *v == e2.b).unwrap()
    };
    g.buildings[mid] = Some(Building { owner: P1, city: false });
    g.update_longest_road();
    assert_eq!(g.longest_road(P0), 4);
    assert_eq!(g.longest_road_holder, None);
}

#[test]
fn whole_random_games_with_big_road_limits_keep_the_award_right() {
    // Games of a size that picks the treewidth search. `invariants` (run after every move of `play_random`) compares the
    // two searches there, and checks that the kept lengths match a fresh search.
    use crate::game::{Phase, Settings, TimerMode, PALETTE};
    let mut rng = StdRng::seed_from_u64(0xc0ff_ee11);
    for game_no in 0..6 {
        let n = 2 + game_no % 3;
        let settings = Settings { max_roads: rng.gen_range(TREEWIDTH_MIN_ROADS..=50), longest_road_min: rng.gen_range(2..=6), ..Settings::default() };
        let colors = PALETTE.iter().take(n).map(|c| c.to_string()).collect();
        let mut g = Game::with_options(names(n), colors, TimerMode::VeryFast, settings, "standard");
        assert!(g.uses_treewidth_search());
        super::support::play_random(&mut g, &mut rng);
        super::support::invariants(&g);
        if g.phase == Phase::GameOver {
            assert!(g.vp_total(g.winner.unwrap()) >= g.settings.points_to_win as usize);
        }
    }
}
