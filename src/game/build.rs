//! Building roads, bridges, settlements, cities and city walls, and what each costs.

use crate::log_event::LogEvent;
use crate::terrain::Trigger;
use crate::types::{PlayerId, Res};
use super::volcano::PickReason;
use super::{Building, Game, Phase};

pub const COST_ROAD: Res = Res::new(1, 1, 0, 0, 0);
pub const COST_SETTLEMENT: Res = Res::new(1, 1, 0, 1, 1);
pub const COST_CITY: Res = Res::new(0, 0, 3, 2, 0);
pub const COST_BRIDGE: Res = Res::new(0, 1, 0, 0, 1);
pub const COST_WALL: Res = Res::new(1, 1, 1, 1, 1);

impl Game {
    /// Put one of `p`'s road pieces on `edge`. Callers have already checked the placement is legal and
    /// taken any payment; this is shared by setup roads, Road Building, bought roads and bridges.
    fn place_road(&mut self, p: PlayerId, edge: usize) {
        self.roads[edge] = Some(p);
        self.players[p].roads_left -= 1;
        self.invalidate_road_lens();
    }

    pub(super) fn do_build_road(&mut self, p: PlayerId, edge: usize) -> Result<(), String> {
        if edge >= self.roads.len() {
            return Err("Unknown road location".into());
        }
        match self.phase {
            Phase::Setup => {
                let v = self.setup_vertex.ok_or_else(|| {
                    if self.setup_is_city() { "Place a city first" } else { "Place a settlement first" }
                })?;
                let e = &self.board.edges[edge];
                if self.roads[edge].is_some() || e.bridge || (e.a != v && e.b != v) {
                    return Err("The road must touch your new settlement".into());
                }
                self.place_road(p, edge);
                self.setup_vertex = None;
                self.advance_setup();
                // After `advance_setup`: a free pick for a gold or volcano hex the road turns over comes before
                // the next placement, and the game returns to wherever setup went on to.
                self.lift_mist(p, edge);
                Ok(())
            }
            Phase::RoadBuilding => {
                if self.players[p].roads_left == 0 || self.board.edges[edge].bridge || !self.road_connected(p, edge) {
                    return Err("You can't build a road there".into());
                }
                self.place_road(p, edge);
                self.road_building_left -= 1;
                self.add_bonus();
                self.update_longest_road();
                if self.road_building_left == 0 || self.legal_roads(p).is_empty() {
                    self.road_building_left = 0;
                    self.phase = self.resume_phase();
                }
                self.lift_mist(p, edge);
                Ok(())
            }
            Phase::Main | Phase::SpecialBuild => {
                if self.players[p].roads_left == 0 {
                    return Err("You have no roads left".into());
                }
                // (a Road Building card in Speed mode leaves free roads to place, whenever the player likes)
                let free = self.players[p].free_roads > 0;
                if !free && !self.players[p].hand.covers(&COST_ROAD) {
                    return Err("A road costs 1 brick and 1 lumber".into());
                }
                if self.board.edges[edge].bridge {
                    return Err("That is water: a bridge goes there, not a road".into());
                }
                if !self.road_connected(p, edge) {
                    return Err("You can't build a road there".into());
                }
                if free {
                    self.players[p].free_roads -= 1;
                } else {
                    self.pay(p, &COST_ROAD);
                }
                self.place_road(p, edge);
                self.log(LogEvent::BuiltRoad { player: p });
                self.add_bonus();
                self.update_longest_road();
                self.lift_mist(p, edge);
                Ok(())
            }
            _ => Err("You can't build a road right now".into()),
        }
    }

    /// Build a bridge: a road over water, paid for with `COST_BRIDGE`. Main phase or Special Build Phase only (so not in
    /// setup and not with a Road Building card). It takes one of the player's road pieces, joins their road network
    /// like any road and counts as one road for Longest Road.
    pub(super) fn do_build_bridge(&mut self, p: PlayerId, edge: usize) -> Result<(), String> {
        if edge >= self.roads.len() {
            return Err("Unknown bridge location".into());
        }
        if !self.phase.spends_cards() {
            return Err("You can't build a bridge right now".into());
        }
        if !self.settings.bridges {
            return Err("Bridges are off in this game".into());
        }
        if self.players[p].roads_left == 0 {
            return Err("You have no roads left".into());
        }
        if !self.board.edges[edge].bridge {
            return Err("A bridge can only be built over water".into());
        }
        if !self.players[p].hand.covers(&COST_BRIDGE) {
            return Err("A bridge costs 1 brick, 1 lumber and 1 ore".into());
        }
        if !self.road_connected(p, edge) {
            return Err("You can't build a bridge there".into());
        }
        self.pay(p, &COST_BRIDGE);
        self.place_road(p, edge);
        self.log(LogEvent::BuiltBridge { player: p });
        self.add_bonus();
        self.update_longest_road();
        self.lift_mist(p, edge);
        Ok(())
    }

    /// Place a starting settlement (`city == false`) or city (`city == true`) during setup.
    fn place_starting_building(&mut self, p: PlayerId, v: usize, city: bool) -> Result<(), String> {
        if self.setup_vertex.is_some() {
            return Err(if self.setup_is_city() {
                "Place a road next to your new city"
            } else {
                "Place a road next to your new settlement"
            }
            .into());
        }
        if city != self.setup_is_city() {
            return Err(if self.setup_is_city() {
                "Place a city during this part of setup"
            } else {
                "Place a settlement before placing cities"
            }
            .into());
        }
        if !self.settlement_free(v) {
            return Err(if city { "You can't build a city there" } else { "You can't build a settlement there" }.into());
        }
        if self.touches_mist(v) {
            return Err(if city {
                "A starting city can't touch a hex under mist"
            } else {
                "A starting settlement can't touch a hex under mist"
            }
            .into());
        }
        self.buildings[v] = Some(Building { owner: p, city });
        self.invalidate_road_lens();
        if city {
            self.players[p].cities_left -= 1;
        } else {
            self.players[p].settlements_left -= 1;
        }
        self.setup_vertex = Some(v);
        let mut volcanoes = vec![];
        let mut diamonds = 0u32;
        if self.setup_idx / self.n == self.settings.starting_buildings() - 1 {
            // Each player's very last starting placement pays out: 1 card per adjacent producing hex for a
            // settlement, 2 for a city. A volcano or gold field gives free picks instead (1 or 2 per hex), and a diamond mine
            // gives diamonds (1 or 2 per mine).
            let amount: u8 = if city { 2 } else { 1 };
            let hexes = self.board.vertices[v].hexes;
            for h in hexes {
                let spec = self.board.hexes[h].terrain.spec();
                let card = self.board.hexes[h].vertices.iter().position(|&x| x == v).and_then(|c| spec.card_at(Trigger::LastSetupSettlement, c));
                if let Some(r) = card {
                    let take = amount.min(self.bank[r]);
                    if take > 0 {
                        self.bank[r] -= take;
                        self.players[p].hand[r] += take;
                    }
                } else if spec.pick_on(Trigger::LastSetupSettlement).is_some() {
                    volcanoes.push(h);
                } else if let Some(each) = spec.diamonds_on(Trigger::LastSetupSettlement) {
                    diamonds += u32::from(each) * u32::from(amount);
                }
            }
        }
        self.log(if city {
            LogEvent::PlacedCity { player: p }
        } else {
            LogEvent::PlacedSettlement { player: p }
        });
        self.update_harbourmaster();
        self.award_diamonds(p, diamonds);
        if !volcanoes.is_empty() {
            // Free picks for each volcano or gold field, then back to setup for the road (see `start_picks`).
            self.start_picks(PickReason::LastSetupSettlement, volcanoes.into());
        }
        Ok(())
    }

    pub(super) fn do_build_settlement(&mut self, p: PlayerId, v: usize) -> Result<(), String> {
        if v >= self.buildings.len() {
            return Err("Unknown settlement location".into());
        }
        match self.phase {
            Phase::Setup => self.place_starting_building(p, v, false),
            Phase::Main | Phase::SpecialBuild => {
                if self.players[p].settlements_left == 0 {
                    return Err("You have no settlements left".into());
                }
                if !self.players[p].hand.covers(&COST_SETTLEMENT) {
                    return Err("A settlement costs 1 brick, 1 lumber, 1 grain and 1 wool".into());
                }
                if !self.settlement_connected(p, v) {
                    return Err("A settlement must connect to your road and be 2+ steps from any other settlement".into());
                }
                self.pay(p, &COST_SETTLEMENT);
                self.buildings[v] = Some(Building { owner: p, city: false });
                self.players[p].settlements_left -= 1;
                self.log(LogEvent::BuiltSettlement { player: p });
                self.add_bonus();
                self.update_longest_road();
                self.update_harbourmaster();
                Ok(())
            }
            _ => Err("You can't build a settlement right now".into()),
        }
    }

    pub(super) fn do_build_city(&mut self, p: PlayerId, v: usize) -> Result<(), String> {
        if v >= self.buildings.len() {
            return Err("Unknown city location".into());
        }
        if self.phase == Phase::Setup {
            return self.place_starting_building(p, v, true);
        }
        if !self.phase.spends_cards() {
            return Err("You can't build a city right now".into());
        }
        if self.players[p].cities_left == 0 {
            return Err("You have no cities left".into());
        }
        if !self.players[p].hand.covers(&COST_CITY) {
            return Err("A city costs 3 ore and 2 grain".into());
        }
        match self.buildings[v] {
            Some(b) if b.owner == p && !b.city => {}
            _ => return Err("A city must replace one of your settlements".into()),
        }
        let repairing = self.damaged.iter().position(|&d| d == v);
        if repairing.is_none() && self.has_damaged(p) {
            return Err("Lava damaged one of your cities: repair that settlement before building another city".into());
        }
        self.pay(p, &COST_CITY);
        self.buildings[v] = Some(Building { owner: p, city: true });
        self.players[p].cities_left -= 1;
        match repairing {
            // A settlement on loan holds no piece, so there is none to give back.
            Some(i) => {
                self.damaged.remove(i);
            }
            None => self.players[p].settlements_left += 1,
        }
        self.log(LogEvent::BuiltCity { player: p });
        self.add_bonus();
        self.update_harbourmaster();
        Ok(())
    }

    /// Whether the city on corner `v` has a wall.
    pub fn has_wall(&self, v: usize) -> bool {
        self.walls.contains(&v)
    }

    /// Put a wall around one of `p`'s cities. Main phase or Special Build Phase only.
    pub(super) fn do_build_wall(&mut self, p: PlayerId, v: usize) -> Result<(), String> {
        if v >= self.buildings.len() {
            return Err("Unknown city location".into());
        }
        if !self.phase.spends_cards() {
            return Err("You can't build a city wall right now".into());
        }
        if !self.settings.city_walls {
            return Err("City walls are off in this game".into());
        }
        if self.players[p].walls_left == 0 {
            return Err("You have no city walls left".into());
        }
        match self.buildings[v] {
            Some(b) if b.owner == p && b.city => {}
            _ => return Err("A city wall goes around one of your cities".into()),
        }
        if self.has_wall(v) {
            return Err("That city already has a wall".into());
        }
        if !self.players[p].hand.covers(&COST_WALL) {
            return Err("A city wall costs 1 brick, 1 lumber, 1 ore, 1 grain and 1 wool".into());
        }
        self.pay(p, &COST_WALL);
        self.walls.push(v);
        self.players[p].walls_left -= 1;
        self.log(LogEvent::BuiltWall { player: p });
        self.add_bonus();
        Ok(())
    }
}
