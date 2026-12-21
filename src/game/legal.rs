//! Where things may go: free corners and sides, and the hexes the robber may move to.
//!
//! The server uses this for the bots and for placing a piece when a player's time runs out. A client is not sent it: it
//! works the same lists out itself in `web/src/legal.ts`, which is a port of this file and must be changed with it.
//! (`web/scripts/legal-test.mjs` checks the port against the rules as they are written there, and against
//! `web/scripts/legal-golden.json`: positions with the answers this file gives, which the test `legal_golden` writes
//! and fails on when it is out of date. So a change here shows up as a failing test until `legal.ts` follows it.)

use crate::types::{PerPlayer, PlayerId};
use super::{Game, Legal, Phase};

impl Game {
    /// Empty vertex with no building on any adjacent vertex (distance rule).
    pub fn settlement_free(&self, v: usize) -> bool {
        self.buildings[v].is_none()
            && self.board.vertices[v]
                .neighbors
                .iter()
                .all(|n| self.buildings[n].is_none())
    }

    /// Where a starting settlement may go: a free corner that no hex under mist touches. (Later settlements need no
    /// such check: they have to be joined to a road, and the road turned over the mist around its ends.)
    pub fn setup_spot_free(&self, v: usize) -> bool {
        self.settlement_free(v) && !self.touches_mist(v)
    }

    pub fn settlement_connected(&self, p: PlayerId, v: usize) -> bool {
        self.settlement_free(v)
            && self.board.vertices[v]
                .edges
                .iter()
                .any(|e| self.roads[e] == Some(p))
    }

    /// Edge is empty and touches one of `p`'s buildings or roads
    /// (an opponent's building blocks continuing through its vertex).
    pub fn road_connected(&self, p: PlayerId, e: usize) -> bool {
        if self.roads[e].is_some() {
            return false;
        }
        let edge = &self.board.edges[e];
        for v in [edge.a, edge.b] {
            match self.buildings[v] {
                Some(b) if b.owner == p => return true,
                Some(_) => continue,
                None => {
                    if self.board.vertices[v]
                        .edges
                        .iter()
                        .any(|o| o != e && self.roads[o] == Some(p))
                    {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// Where `p` could build a road: bridge sites are not roads (see `legal_bridges`).
    pub fn legal_roads(&self, p: PlayerId) -> Vec<usize> {
        if self.players[p].roads_left == 0 {
            return vec![];
        }
        (0..self.roads.len())
            .filter(|&e| !self.board.edges[e].bridge && self.road_connected(p, e))
            .collect()
    }

    /// Where `p` could build a bridge: a bridge site that touches their roads or buildings, the way a road
    /// must. Empty when the game has bridges off or `p` has no road pieces left.
    pub fn legal_bridges(&self, p: PlayerId) -> Vec<usize> {
        if !self.settings.bridges || self.players[p].roads_left == 0 {
            return vec![];
        }
        (0..self.roads.len())
            .filter(|&e| self.board.edges[e].bridge && self.road_connected(p, e))
            .collect()
    }

    /// Whether the table is open: in Speed mode everybody builds, trades and plays cards at once while the phase is
    /// `Phase::Main`. Everything else (setup and the robber) is still one player's job, and so is all of a classic game.
    pub fn open_table(&self) -> bool {
        self.settings.speed && self.phase == Phase::Main
    }

    pub fn legal(&self, p: PlayerId) -> Legal {
        let mut l = Legal::default();
        if p != self.current && !self.open_table() {
            return l;
        }
        match self.phase {
            Phase::Setup => {
                if let Some(v) = self.setup_vertex {
                    l.roads = self.board.vertices[v]
                        .edges
                        .iter()
                        .filter(|&e| self.roads[e].is_none() && !self.board.edges[e].bridge)
                        .collect();
                } else if self.setup_is_city() {
                    l.cities = (0..self.buildings.len())
                        .filter(|&v| self.setup_spot_free(v))
                        .collect();
                } else {
                    l.settlements = (0..self.buildings.len())
                        .filter(|&v| self.setup_spot_free(v))
                        .collect();
                }
            }
            Phase::Main | Phase::SpecialBuild => {
                let pl = &self.players[p];
                if self.settings.city_walls && pl.walls_left > 0 {
                    l.walls = (0..self.buildings.len())
                        .filter(|&v| matches!(self.buildings[v], Some(b) if b.owner == p && b.city) && !self.has_wall(v))
                        .collect();
                }
                l.roads = self.legal_roads(p);
                l.bridges = self.legal_bridges(p);
                if pl.settlements_left > 0 {
                    l.settlements = (0..self.buildings.len())
                        .filter(|&v| self.settlement_connected(p, v))
                        .collect();
                }
                if pl.cities_left > 0 {
                    let repairing = self.has_damaged(p);
                    l.cities = (0..self.buildings.len())
                        .filter(|&v| {
                            matches!(self.buildings[v], Some(b) if b.owner == p && !b.city)
                                && (!repairing || self.damaged.contains(&v))
                        })
                        .collect();
                }
            }
            Phase::RoadBuilding => l.roads = self.legal_roads(p),
            Phase::MoveRobber => {
                l.hexes = self.robber_hexes(p)
            }
            _ => {}
        }
        l
    }

    /// Whether `p` has a settlement on loan after lava hit one of their cities (see `Game::damaged`).
    pub fn has_damaged(&self, p: PlayerId) -> bool {
        self.damaged.iter().any(|&v| matches!(self.buildings[v], Some(b) if b.owner == p))
    }

    /// Hexes where `p` may put the robber. With Friendly Robber on, a hex is off limits
    /// if any other player with `Settings::friendly_robber_max_vp` or fewer visible points has a
    /// building on it (unless that would leave nowhere to go). A hex under mist is off limits too: nobody can have a
    /// building beside it, and moving the robber there would show what it is (again unless nowhere else is left).
    pub fn robber_hexes(&self, p: PlayerId) -> Vec<usize> {
        let mut all: Vec<usize> = (0..self.board.hexes.len()).filter(|&h| h != self.robber && !self.hex_hidden(h)).collect();
        if all.is_empty() {
            all = (0..self.board.hexes.len()).filter(|&h| h != self.robber).collect();
        }
        if !self.settings.friendly_robber {
            return all;
        }
        let max_vp = self.settings.friendly_robber_max_vp();
        let protected = PerPlayer::from_fn(self.n, |q| q != p && self.vp_public(q) <= max_vp);
        let open: Vec<usize> = all
            .iter()
            .copied()
            .filter(|&h| {
                !self.board.hexes[h]
                    .vertices
                    .iter()
                    .any(|&v| matches!(self.buildings[v], Some(b) if protected[b.owner]))
            })
            .collect();
        if open.is_empty() {
            all
        } else {
            open
        }
    }
}
