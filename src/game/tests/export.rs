//! The map and settings downloaded after a game must give back the board and rules that were played.

use crate::board::Board;
use crate::builtin::{builtin, BUILTIN_MAPS};
use crate::game::{Game, Phase, Settings, TimerMode};
use crate::map_def::{MapDef, PortKind};
use crate::types::Resource;
use crate::validate::validate;

fn finished(def: &MapDef, settings: Settings, players: usize) -> Game {
    let names = (0..players).map(|i| format!("P{i}")).collect();
    let colors = crate::game::PALETTE.iter().take(players).map(|c| c.to_string()).collect();
    let mut g = Game::try_with_def(names, colors, TimerMode::Normal, settings, "test", def).unwrap();
    g.phase = Phase::GameOver;
    g
}

fn layout(b: &Board) -> (Vec<String>, Vec<(usize, usize, Option<Resource>)>, usize) {
    let hexes = b.hexes.iter().map(|h| format!("{} {} {:?} {:?} {}", h.q, h.r, h.terrain, h.number, h.mist)).collect();
    (hexes, b.ports.iter().map(|p| (p.a, p.b, p.resource)).collect(), b.desert)
}

#[test]
fn the_downloaded_map_deals_the_board_that_was_played_on_every_map() {
    let examples = [
        include_str!("../../../examples/maps/archipelago.json"),
        include_str!("../../../examples/maps/fog-isles.json"),
    ];
    let maps = BUILTIN_MAPS
        .iter()
        .map(|&(id, _)| builtin(id).unwrap().clone())
        .chain(examples.iter().map(|t| MapDef::from_json(t).unwrap()));
    for def in maps {
        for _ in 0..20 {
            let mut game = finished(&def, Settings::default(), def.players.min);
            // The download says where the robber started, not where it was left.
            game.robber = (game.board.desert + 1) % game.board.hexes.len();
            let text = serde_json::to_string_pretty(&game.played().unwrap().map).unwrap();
            let read = MapDef::from_json(&text).unwrap();
            let report = validate(&read, &read.recommended_settings.unwrap_or_default());
            assert!(report.is_ok(), "{}: {:?}", def.name, report.errors);
            let again = Board::from_def(&read, "test", &mut rand::thread_rng()).unwrap();
            assert_eq!(layout(&again), layout(&game.board), "{}", def.name);
            assert_eq!(again.style, game.board.style);
            assert_eq!((read.name, read.players, read.constraints), (def.name.clone(), def.players, def.constraints));
        }
    }
}

#[test]
fn the_downloaded_settings_are_the_rules_the_game_was_played_with() {
    let chosen = Settings { points_to_win: 8, bridges: true, speed: true, ..Settings::default() };
    let def = builtin("earth").unwrap();
    let game = finished(def, chosen, 6);
    let text = serde_json::to_string(&game.played().unwrap().settings).unwrap();
    let read: Settings = serde_json::from_str(&text).unwrap();
    // with the bank and deck as sized for six players
    assert_eq!(read, chosen.scaled_for(6));
}

#[test]
fn nothing_can_be_downloaded_before_the_game_is_over() {
    let mut game = finished(builtin("standard").unwrap(), Settings::default(), 3);
    game.phase = Phase::Main;
    assert!(game.played().is_none());
}

#[test]
fn every_kind_of_harbour_is_written_back_as_itself() {
    for kind in [PortKind::Any, PortKind::Brick, PortKind::Lumber, PortKind::Ore, PortKind::Grain, PortKind::Wool] {
        assert_eq!(PortKind::from_resource(kind.resource()), kind);
    }
}
