//! What a finished game can be downloaded as: the board exactly as it was dealt, written as a map file, and the rules it
//! was played with, written as a settings file.

use super::{Game, Phase, Settings};
use crate::map_def::{HexDef, HexRef, MapDef, PortKind, PortSpot, PortsDef, Slot};
use serde::Serialize;
use std::collections::BTreeMap;

/// The answer to `GET /api/played`. The client saves each part as a file of its own.
#[derive(Serialize)]
pub struct PlayedGame {
    pub map: MapDef,
    pub settings: Settings,
}

impl Game {
    /// The map and rules of this game, or `None` while it is still being played: the map says what is under the mist.
    pub fn played(&self) -> Option<PlayedGame> {
        (self.phase == Phase::GameOver).then(|| PlayedGame { map: self.played_map(), settings: self.settings })
    }

    /// The map this game was started on, with everything that was dealt at random written in, so it deals the same board
    /// every time. Name, author, player range, suggested rules and the rest are the map's own.
    fn played_map(&self) -> MapDef {
        let board = &self.board;
        let hexes = board
            .hexes
            .iter()
            .map(|h| HexDef {
                q: h.q,
                r: h.r,
                terrain: Slot::Fixed(h.terrain),
                // (a hex without a token, such as a desert, has nothing to write)
                number: h.number.map_or(Slot::Random, Slot::Fixed),
                mist: h.mist,
            })
            .collect();
        // A board holds a harbour as two corners; a map file names it by a hex and the side of that hex.
        let spots = board
            .ports
            .iter()
            .filter_map(|port| {
                board.hexes.iter().find_map(|h| {
                    let side = (0..6).find(|&s| {
                        let (a, b) = (h.vertices[s], h.vertices[(s + 1) % 6]);
                        (a, b) == (port.a, port.b) || (b, a) == (port.a, port.b)
                    })?;
                    Some(PortSpot { q: h.q, r: h.r, side, kind: Slot::Fixed(PortKind::from_resource(port.resource)) })
                })
            })
            .collect();
        // Where the robber started, not where it ended up.
        let start = &board.hexes[board.desert];
        MapDef {
            hexes,
            terrain_pool: BTreeMap::new(),
            token_pool: BTreeMap::new(),
            ports: PortsDef::Fixed { spots, pool: BTreeMap::new() },
            robber_start: Some(HexRef { q: start.q, r: start.r }),
            ..(*self.map_def).clone()
        }
    }
}
