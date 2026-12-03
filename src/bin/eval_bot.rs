//! Headless seat-rotated tournament harness for evaluating `BotWeights`.
//!
//! Usage:
//!   cargo build --release --bin eval_bot
//!   ./target/release/eval_bot --print-default
//!   echo '{"pip": 14}' | ./target/release/eval_bot --boards 100 --players 4 --seed 42
//!   ./target/release/eval_bot --candidate cand.json --opponent opp1.json --boards 250

use rand::rngs::StdRng;
use rand::SeedableRng;
use serde::Serialize;
use settoria_lan::bot::{choose_with, BotWeights};
use settoria_lan::builtin::builtin;
use settoria_lan::game::{Action, Game, Phase, Settings, TimerMode, PALETTE};
use settoria_lan::types::PlayerId;
use std::fs;
use std::io::{self, IsTerminal, Read};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

struct Config {
    boards: usize,
    players: usize,
    map: String,
    seed: u64,
    max_actions: usize,
    threads: usize,
    candidate_path: Option<String>,
    opponent_paths: Vec<String>,
    use_default: bool,
    print_default: bool,
    alchemist: bool,
    bridges: bool,
}

impl Default for Config {
    fn default() -> Self {
        let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
        Config {
            boards: 100,
            players: 4,
            map: "standard".to_string(),
            seed: 1,
            max_actions: 3000,
            threads,
            candidate_path: None,
            opponent_paths: Vec::new(),
            use_default: false,
            print_default: false,
            alchemist: false,
            bridges: false,
        }
    }
}

fn parse_args() -> Result<Config, String> {
    let mut cfg = Config::default();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--boards" => {
                let v = args.next().ok_or("--boards requires a value")?;
                cfg.boards = v.parse().map_err(|_| format!("invalid --boards: {v}"))?;
            }
            "--players" => {
                let v = args.next().ok_or("--players requires a value")?;
                cfg.players = v.parse().map_err(|_| format!("invalid --players: {v}"))?;
            }
            "--map" => {
                cfg.map = args.next().ok_or("--map requires a value")?;
            }
            "--seed" => {
                let v = args.next().ok_or("--seed requires a value")?;
                cfg.seed = v.parse().map_err(|_| format!("invalid --seed: {v}"))?;
            }
            "--max-actions" => {
                let v = args.next().ok_or("--max-actions requires a value")?;
                cfg.max_actions = v.parse().map_err(|_| format!("invalid --max-actions: {v}"))?;
            }
            "--threads" => {
                let v = args.next().ok_or("--threads requires a value")?;
                cfg.threads = v.parse::<usize>().map_err(|_| format!("invalid --threads: {v}"))?.max(1);
            }
            "--candidate" => {
                cfg.candidate_path = Some(args.next().ok_or("--candidate requires a path")?);
            }
            "--opponent" => {
                cfg.opponent_paths.push(args.next().ok_or("--opponent requires a path")?);
            }
            "--default" => cfg.use_default = true,
            "--print-default" => cfg.print_default = true,
            "--alchemist" => cfg.alchemist = true,
            "--bridges" => cfg.bridges = true,
            "-h" | "--help" => {
                eprintln!(
                    "Usage: eval_bot [OPTIONS]\n\
                     \n\
                     Reads candidate BotWeights JSON from stdin unless --candidate or --default is given.\n\
                     \n\
                     Options:\n\
                       --boards <N>        Distinct boards to play, rotated across all seats (default: 100)\n\
                       --players <N>       Seats per game (default: 4)\n\
                       --map <ID>          Built-in map id (default: standard)\n\
                       --seed <U64>        Base seed for bot tie-breaking RNG (default: 1)\n\
                       --max-actions <N>   Action cap per game before timeout (default: 3000)\n\
                       --threads <N>       Worker threads (default: CPU count)\n\
                       --candidate <FILE>  Path to candidate BotWeights JSON\n\
                       --opponent <FILE>   Path to opponent BotWeights JSON (repeatable for a pool)\n\
                       --default           Use BotWeights::DEFAULT as candidate (ignore stdin)\n\
                       --alchemist         Enable Alchemist dev cards in Settings\n\
                       --bridges           Enable bridges in Settings\n\
                       --print-default     Print BotWeights::DEFAULT as JSON and exit"
                );
                std::process::exit(0);
            }
            other => return Err(format!("unknown argument: {other}")),
        }
    }
    if cfg.boards == 0 {
        return Err("--boards must be >= 1".to_string());
    }
    Ok(cfg)
}

fn load_weights_file(path: &str) -> Result<BotWeights, String> {
    let raw = fs::read_to_string(path).map_err(|e| format!("failed to read {path}: {e}"))?;
    serde_json::from_str(&raw).map_err(|e| format!("invalid BotWeights JSON in {path}: {e}"))
}

fn load_candidate(cfg: &Config) -> Result<BotWeights, String> {
    if let Some(path) = &cfg.candidate_path {
        return load_weights_file(path);
    }
    if cfg.use_default || io::stdin().is_terminal() {
        return Ok(BotWeights::DEFAULT);
    }
    let mut buf = String::new();
    io::stdin().read_to_string(&mut buf).map_err(|e| format!("failed to read stdin: {e}"))?;
    if buf.trim().is_empty() {
        return Ok(BotWeights::DEFAULT);
    }
    serde_json::from_str(&buf).map_err(|e| format!("invalid BotWeights JSON on stdin: {e}"))
}

struct MatchOutcome {
    finished: bool,
    refused: bool,
    cand_won: bool,
    cand_vp: usize,
    opp_vp_avg: f64,
    rolls: u32,
}

fn play_match(
    base_game: &Game,
    weights: &[BotWeights],
    cand_seat: usize,
    seed: u64,
    max_actions: usize,
) -> MatchOutcome {
    let mut g = base_game.clone();
    let mut rng = StdRng::seed_from_u64(seed);
    let now = Instant::now();
    let mut acted = vec![0u32; g.n];

    for _ in 0..max_actions {
        if g.phase == Phase::GameOver {
            break;
        }
        for p in PlayerId::range(g.n) {
            if p != g.current {
                acted[p.index()] = 0;
            }
        }
        let mut moved = false;
        for p in PlayerId::range(g.n) {
            let Some(action) = choose_with(&g, p, acted[p.index()], &weights[p.index()], &mut rng) else {
                continue;
            };
            let ends = matches!(action, Action::EndTurn);
            let on_turn = p == g.current;
            if g.apply_at(p, action, now).is_err() {
                return MatchOutcome {
                    finished: false,
                    refused: true,
                    cand_won: false,
                    cand_vp: g.vp_total(PlayerId::new(cand_seat)),
                    opp_vp_avg: 0.0,
                    rolls: g.roll_counts.iter().sum(),
                };
            }
            acted[p.index()] = if ends { 0 } else { acted[p.index()] + u32::from(on_turn) };
            moved = true;
            break;
        }
        if !moved {
            break;
        }
    }

    let finished = g.phase == Phase::GameOver;
    let cand_id = PlayerId::new(cand_seat);
    let cand_won = finished && g.winner == Some(cand_id);
    let cand_vp = g.vp_total(cand_id);
    let opp_count = g.n.saturating_sub(1).max(1) as f64;
    let opp_vp_sum: usize = PlayerId::range(g.n)
        .filter(|&p| p != cand_id)
        .map(|p| g.vp_total(p))
        .sum();
    MatchOutcome {
        finished,
        refused: false,
        cand_won,
        cand_vp,
        opp_vp_avg: opp_vp_sum as f64 / opp_count,
        rolls: g.roll_counts.iter().sum(),
    }
}

#[derive(Default)]
struct Tally {
    games: usize,
    finished: usize,
    timeouts: usize,
    refused: usize,
    wins: usize,
    vp_sum: f64,
    vp_diff_sum: f64,
    rolls_sum: f64,
    seat_wins: Vec<usize>,
}

impl Tally {
    fn new(players: usize) -> Self {
        Tally { seat_wins: vec![0; players], ..Self::default() }
    }

    fn merge(&mut self, other: Tally) {
        self.games += other.games;
        self.finished += other.finished;
        self.timeouts += other.timeouts;
        self.refused += other.refused;
        self.wins += other.wins;
        self.vp_sum += other.vp_sum;
        self.vp_diff_sum += other.vp_diff_sum;
        self.rolls_sum += other.rolls_sum;
        for (a, b) in self.seat_wins.iter_mut().zip(other.seat_wins) {
            *a += b;
        }
    }
}

#[derive(Serialize)]
struct EvalReport {
    games: usize,
    finished: usize,
    timeouts: usize,
    refused: usize,
    wins: usize,
    win_rate: f64,
    se: f64,
    avg_vp: f64,
    avg_vp_diff: f64,
    avg_rolls: f64,
    seat_wins: Vec<usize>,
    elapsed_ms: u128,
}

fn main() {
    if let Err(err) = run() {
        eprintln!("eval_bot error: {err}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let cfg = parse_args()?;
    if cfg.print_default {
        let out = serde_json::to_string_pretty(&BotWeights::DEFAULT).map_err(|e| e.to_string())?;
        println!("{out}");
        return Ok(());
    }

    let candidate = load_candidate(&cfg)?;
    let opponents: Vec<BotWeights> = if cfg.opponent_paths.is_empty() {
        vec![BotWeights::DEFAULT]
    } else {
        cfg.opponent_paths.iter().map(|p| load_weights_file(p)).collect::<Result<_, _>>()?
    };

    let def = builtin(&cfg.map).ok_or_else(|| format!("unknown built-in map: {}", cfg.map))?;
    let settings = Settings {
        alchemist: cfg.alchemist,
        bridges: cfg.bridges,
        ..Settings::default()
    };
    settings.validate().map_err(|e| format!("invalid settings: {e}"))?;

    let names: Vec<String> = (0..cfg.players).map(|i| format!("B{i}")).collect();
    let colors: Vec<String> = PALETTE.iter().cycle().take(cfg.players).map(|c| (*c).to_string()).collect();

    // Validate once up front so worker threads never fail on player count / map mismatch.
    Game::try_with_def(names.clone(), colors.clone(), TimerMode::Normal, settings, &cfg.map, def)
        .map_err(|e| format!("cannot start game on `{}` with {} players: {e}", cfg.map, cfg.players))?;

    let started = Instant::now();
    let next_board = AtomicUsize::new(0);
    let workers = cfg.threads.min(cfg.boards);

    let total = std::thread::scope(|scope| {
        let mut handles = Vec::with_capacity(workers);
        for _ in 0..workers {
            let next_board = &next_board;
            let opponents = &opponents;
            let names = &names;
            let colors = &colors;
            let map = &cfg.map;
            let players = cfg.players;
            let boards = cfg.boards;
            let base_seed = cfg.seed;
            let max_actions = cfg.max_actions;

            handles.push(scope.spawn(move || {
                let mut tally = Tally::new(players);
                loop {
                    let b = next_board.fetch_add(1, Ordering::Relaxed);
                    if b >= boards {
                        break;
                    }
                    let base_game = Game::try_with_def(
                        names.clone(),
                        colors.clone(),
                        TimerMode::Normal,
                        settings,
                        map,
                        def,
                    )
                    .expect("validated game setup");

                    for cand_seat in 0..players {
                        let mut weights = Vec::with_capacity(players);
                        for seat in 0..players {
                            if seat == cand_seat {
                                weights.push(candidate);
                            } else {
                                let opp_idx = (b.wrapping_mul(31) + seat) % opponents.len();
                                weights.push(opponents[opp_idx]);
                            }
                        }
                        let game_seed = base_seed
                            .wrapping_mul(0x9E37_79B9_7F4A_7C15)
                            ^ ((b as u64) << 8)
                            ^ (cand_seat as u64);
                        let outcome = play_match(&base_game, &weights, cand_seat, game_seed, max_actions);
                        tally.games += 1;
                        if outcome.refused {
                            tally.refused += 1;
                        } else if outcome.finished {
                            tally.finished += 1;
                            if outcome.cand_won {
                                tally.wins += 1;
                                tally.seat_wins[cand_seat] += 1;
                            }
                            tally.vp_sum += outcome.cand_vp as f64;
                            tally.vp_diff_sum += outcome.cand_vp as f64 - outcome.opp_vp_avg;
                            tally.rolls_sum += outcome.rolls as f64;
                        } else {
                            tally.timeouts += 1;
                        }
                    }
                }
                tally
            }));
        }

        let mut merged = Tally::new(cfg.players);
        for h in handles {
            merged.merge(h.join().expect("worker panicked"));
        }
        merged
    });

    let denom = total.finished.max(1) as f64;
    let win_rate = total.wins as f64 / denom;
    let se = (win_rate * (1.0 - win_rate) / denom).sqrt();
    let report = EvalReport {
        games: total.games,
        finished: total.finished,
        timeouts: total.timeouts,
        refused: total.refused,
        wins: total.wins,
        win_rate,
        se,
        avg_vp: total.vp_sum / denom,
        avg_vp_diff: total.vp_diff_sum / denom,
        avg_rolls: total.rolls_sum / denom,
        seat_wins: total.seat_wins,
        elapsed_ms: started.elapsed().as_millis(),
    };
    println!("{}", serde_json::to_string(&report).map_err(|e| e.to_string())?);
    Ok(())
}
