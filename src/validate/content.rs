//! Layer 3: the terrain, number tokens, harbours and robber start, against the hexes of a usable hex list.
//!
//! These checks need the map's geometry (which side of which hex is coast), built by `Geometry::build`.
//! The sections run in a fixed order, and so do the errors they report.

use crate::board::{coast_rings, pool_spots, pool_total, pooled, port_edge, tokens_clash, unnumbered_terrains, valid_token, Geometry, Terrain};
use crate::map_def::{HexRef, MapDef, MapError, PortsDef, Slot};
use std::collections::HashSet;

/// Everything that is wrong with the terrain, tokens, harbours and robber start, given a usable hex list.
/// Independent problems are all reported; one problem is only reported once, not again for each thing
/// that follows from it (a terrain pool of the wrong size doesn't also get its tokens counted, because
/// how many tokens are needed depends on how many hexes without a number get dealt).
pub(crate) fn check_content(def: &MapDef, geo: &Geometry) -> Vec<MapError> {
    let mut errors = vec![];
    let terrain_pool_fits = check_terrain(def, geo, &mut errors);
    check_tokens(def, geo, terrain_pool_fits, &mut errors);
    check_harbours(def, geo, &mut errors);
    check_robber(def, geo, &mut errors);
    errors
}

/// Whether the map writes a terrain that carries no number (`TerrainSpec::has_number`) on `hex`.
fn is_fixed_unnumbered(def: &MapDef, hex: usize) -> bool {
    matches!(def.hexes[hex].terrain, Slot::Fixed(t) if !t.has_number())
}

/// How many hexes of terrains that carry no number the terrain pool deals.
fn unnumbered_wanted(def: &MapDef) -> usize {
    unnumbered_terrains().map(|t| pooled(def, t)).sum()
}

// --- terrain ---------------------------------------------------------------

/// The terrain pool against the hexes that take a random terrain, and room for the hexes without a number that it deals.
/// Says whether the pool is the right size, which the token count depends on.
fn check_terrain(def: &MapDef, geo: &Geometry, errors: &mut Vec<MapError>) -> bool {
    let random_terrain = def.hexes.iter().filter(|h| h.terrain.is_random()).count();
    let terrain_total = pool_total(&def.terrain_pool);
    let terrain_pool_fits = terrain_total == random_terrain as u64;
    if !terrain_pool_fits {
        errors.push(MapError::TerrainPoolMismatch { random_hexes: random_terrain, pool: terrain_total });
    } else {
        // (Each terrain on its own: with the desert the only one that carries no number, that is exactly what the deal needs.)
        for terrain in unnumbered_terrains() {
            let wanted = pooled(def, terrain);
            let available = pool_spots(def, &geo.hex_neighbors, terrain).len();
            if available < wanted {
                errors.push(MapError::NotEnoughSpots { terrain, wanted, available });
            }
        }
    }
    terrain_pool_fits
}

// --- number tokens -----------------------------------------------------------

fn check_tokens(def: &MapDef, geo: &Geometry, terrain_pool_fits: bool, errors: &mut Vec<MapError>) {
    check_written_numbers(def, geo, errors);
    check_token_pool(def, terrain_pool_fits, errors);
    if def.constraints.spread_tokens {
        check_token_spread(def, geo, errors);
    }
}

/// The numbers written into the map must be real tokens, and not on a hex that carries none.
fn check_written_numbers(def: &MapDef, geo: &Geometry, errors: &mut Vec<MapError>) {
    for (i, h) in def.hexes.iter().enumerate() {
        if let Slot::Fixed(v) = h.number {
            if !valid_token(v) {
                errors.push(MapError::InvalidToken { value: v, at: Some(geo.coords[i]) });
            } else if let Slot::Fixed(terrain) = h.terrain {
                if !terrain.has_number() {
                    errors.push(MapError::NumberOnUnnumbered { q: h.q, r: h.r, terrain });
                }
            }
        }
    }
}

/// The token pool must hold real tokens, and (once the terrain pool is known to fit) as many as are needed.
fn check_token_pool(def: &MapDef, terrain_pool_fits: bool, errors: &mut Vec<MapError>) {
    if terrain_pool_fits {
        // Numbered hexes still waiting for a token: those with a fixed terrain, plus the random-terrain
        // ones less the ones that turn out to carry none (those only go where no number is written).
        let waiting_fixed =
            def.hexes.iter().filter(|h| h.number.is_random() && matches!(h.terrain, Slot::Fixed(t) if t.has_number())).count();
        let waiting_random = def.hexes.iter().filter(|h| h.number.is_random() && h.terrain.is_random()).count();
        let needed = waiting_fixed + waiting_random - unnumbered_wanted(def).min(waiting_random);
        let pool = pool_total(&def.token_pool);
        if pool != needed as u64 {
            errors.push(MapError::TokenPoolMismatch { needed, pool });
        }
    }
    for &v in def.token_pool.keys() {
        if !valid_token(v) {
            errors.push(MapError::InvalidToken { value: v, at: None });
        }
    }
}

/// With spreading on, tokens that may not touch must not be written in next to each other.
fn check_token_spread(def: &MapDef, geo: &Geometry, errors: &mut Vec<MapError>) {
    let n = def.hexes.len();
    let fixed: Vec<Option<u8>> = (0..n)
        .map(|i| match def.hexes[i].number {
            Slot::Fixed(v) if valid_token(v) && !is_fixed_unnumbered(def, i) => Some(v),
            _ => None,
        })
        .collect();
    check_written_tokens_clash(geo, &fixed, errors);
}

/// Each pair of touching hexes with clashing written-in tokens is reported once, lower hex first, in hex order.
/// Only the (at most six) neighbours of each numbered hex are looked at, from `geo.hex_neighbors`.
fn check_written_tokens_clash(geo: &Geometry, fixed: &[Option<u8>], errors: &mut Vec<MapError>) {
    let coords = &geo.coords;
    for (i, token) in fixed.iter().enumerate() {
        let Some(a) = *token else { continue };
        // `hex_neighbors` is in ascending order, so the pairs come out in the order a scan of all pairs gives.
        for j in geo.hex_neighbors[i].iter().filter(|&j| j > i) {
            if let Some(b) = fixed[j] {
                if tokens_clash(a, b) {
                    errors.push(MapError::FixedTokensClash { a: coords[i], b: coords[j] });
                }
            }
        }
    }
}

// --- harbours ------------------------------------------------------------------

fn check_harbours(def: &MapDef, geo: &Geometry, errors: &mut Vec<MapError>) {
    match &def.ports {
        PortsDef::Fixed { spots, pool } => {
            let mut used = HashSet::new();
            for s in spots {
                match port_edge(geo, s) {
                    Ok(edge) => {
                        if !used.insert(edge) {
                            errors.push(MapError::PortEdgeTaken { q: s.q, r: s.r, side: s.side });
                        }
                    }
                    Err(e) => errors.push(e),
                }
            }
            let random_spots = spots.iter().filter(|s| s.kind.is_random()).count();
            let total = pool_total(pool);
            if total != random_spots as u64 {
                errors.push(MapError::PortPoolMismatch { random_spots, pool: total });
            }
        }
        PortsDef::Ring { spacing, pool } => {
            let rings = coast_rings(geo);
            if rings.len() != 1 {
                errors.push(MapError::CoastNotOneRing { rings: rings.len() });
            } else {
                // saturating: a hostile file can't wrap the sum round to the coast length
                let sum = spacing.iter().fold(0u64, |total, &s| total.saturating_add(s as u64));
                if spacing.contains(&0) || sum != rings[0].len() as u64 {
                    errors.push(MapError::BadPortSpacing { sum, coast: rings[0].len() });
                }
            }
            let total = pool_total(pool);
            if total != spacing.len() as u64 {
                errors.push(MapError::PortPoolMismatch { random_spots: spacing.len(), pool: total });
            }
        }
    }
}

// --- the robber --------------------------------------------------------------------

fn check_robber(def: &MapDef, geo: &Geometry, errors: &mut Vec<MapError>) {
    match def.robber_start {
        Some(HexRef { q, r }) => {
            if !geo.at.contains_key(&(q, r)) {
                errors.push(MapError::RobberStartMissing { q, r });
            }
        }
        None => {
            // The robber may start on any terrain whose row says so (the desert), written into the map or dealt from its pool.
            let written = def.hexes.iter().any(|h| matches!(h.terrain, Slot::Fixed(t) if t.spec().robber_start_eligible));
            let dealt = Terrain::ALL.into_iter().any(|t| t.spec().robber_start_eligible && pooled(def, t) > 0);
            if !written && !dealt {
                errors.push(MapError::NoRobberStart);
            }
        }
    }
}
