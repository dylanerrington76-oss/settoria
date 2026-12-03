#!/usr/bin/env python3
"""Optimize Settoria BotWeights using Optuna + target/release/eval_bot.

Setup:
    cargo build --release --bin eval_bot
    pip install optuna cmaes

Run:
    python3 scripts/tune_bots.py --trials 200 --boards 100 --validate-boards 500
"""

import argparse
import json
import subprocess
import sys
from pathlib import Path

import optuna


def run_eval(
    binary: str,
    weights: dict,
    boards: int,
    players: int,
    map_id: str,
    seed: int,
    opponents: list[str],
    alchemist: bool,
    bridges: bool,
) -> dict:
    cmd = [
        binary,
        "--boards",
        str(boards),
        "--players",
        str(players),
        "--map",
        map_id,
        "--seed",
        str(seed),
    ]
    for opp in opponents:
        cmd.extend(["--opponent", opp])
    if alchemist:
        cmd.append("--alchemist")
    if bridges:
        cmd.append("--bridges")

    proc = subprocess.run(
        cmd,
        input=json.dumps(weights),
        text=True,
        capture_output=True,
        check=True,
    )
    return json.loads(proc.stdout)


def suggest_weights(trial: optuna.Trial, tune_alchemist: bool) -> dict:
    w = {
        "pip": trial.suggest_int("pip", 8, 50),
        "new_resource_bonus": trial.suggest_int("new_resource_bonus", 5, 50),
        "harbour_match_bonus": trial.suggest_int("harbour_match_bonus", 0, 45),
        "harbour_any_bonus": trial.suggest_int("harbour_any_bonus", 5, 32),
        "road_lookahead": trial.suggest_int("road_lookahead", 1, 3),
        "road_when_settling_divisor": trial.suggest_int("road_when_settling_divisor", 1, 8),
        "dev_base": trial.suggest_int("dev_base", 25, 150),
        "dev_spare_bonus": trial.suggest_int("dev_spare_bonus", 0, 80),
        "dev_idle_bonus": trial.suggest_int("dev_idle_bonus", 0, 80),
        "roll_score": trial.suggest_int("roll_score", 10, 120),
        "knight_base": trial.suggest_int("knight_base", 0, 60),
        "trade_share_tenths": trial.suggest_int("trade_share_tenths", 1, 10),
        "trade_min_target": trial.suggest_int("trade_min_target", 10, 120),
        "plenty_share_tenths": trial.suggest_int("plenty_share_tenths", 3, 12),
        "monopoly_min": trial.suggest_int("monopoly_min", 10, 80),
        "road_building_min": trial.suggest_int("road_building_min", 1, 50),
    }
    if tune_alchemist:
        w["alchemist_min_gain"] = trial.suggest_int("alchemist_min_gain", 1, 8)
        w["alchemist_gain_score"] = trial.suggest_int("alchemist_gain_score", 1, 20)
    return w


def main() -> None:
    ap = argparse.ArgumentParser(description="Optimize Settoria BotWeights with Optuna")
    ap.add_argument("--bin", default="./target/release/eval_bot.exe", help="Path to eval_bot binary")
    ap.add_argument("--trials", type=int, default=200, help="Number of optimization trials")
    ap.add_argument("--boards", type=int, default=100, help="Boards per trial (x players = games)")
    ap.add_argument("--validate-boards", type=int, default=500, help="Held-out boards for top-K validation")
    ap.add_argument("--top-k", type=int, default=5, help="Top candidates to re-evaluate on held-out boards")
    ap.add_argument("--players", type=int, default=4, help="Players per game")
    ap.add_argument("--map", default="standard", help="Built-in map id")
    ap.add_argument("--seed", type=int, default=42, help="Base seed")
    ap.add_argument("--sampler", choices=["cmaes", "tpe"], default="cmaes")
    ap.add_argument("--opponent", action="append", default=[], help="Opponent JSON path (repeatable)")
    ap.add_argument("--alchemist", action="store_true", help="Enable Alchemist and tune its weights")
    ap.add_argument("--bridges", action="store_true", help="Enable bridges")
    ap.add_argument("--storage", default=None, help="Optional Optuna storage URL (e.g. sqlite:///tuning.db)")
    ap.add_argument("--study-name", default="settoria-bot-tuning")
    ap.add_argument("--out", default="best_bot_weights.json", help="Where to write validated best weights")
    args = ap.parse_args()

    if not Path(args.bin).exists():
        sys.exit(f"Binary not found at {args.bin}. Run: cargo build --release --bin eval_bot")

    sampler = (
        optuna.samplers.CmaEsSampler(seed=args.seed)
        if args.sampler == "cmaes"
        else optuna.samplers.TPESampler(seed=args.seed)
    )
    study = optuna.create_study(
        study_name=args.study_name,
        storage=args.storage,
        load_if_exists=True,
        direction="maximize",
        sampler=sampler,
    )

    def objective(trial: optuna.Trial) -> float:
        w = suggest_weights(trial, args.alchemist)
        res = run_eval(
            args.bin,
            w,
            boards=args.boards,
            players=args.players,
            map_id=args.map,
            seed=args.seed + trial.number,
            opponents=args.opponent,
            alchemist=args.alchemist,
            bridges=args.bridges,
        )
        trial.set_user_attr("avg_vp_diff", res["avg_vp_diff"])
        trial.set_user_attr("timeouts", res["timeouts"])
        trial.set_user_attr("refused", res["refused"])
        if res["refused"] > 0:
            return 0.0
        return res["win_rate"]

    study.optimize(objective, n_trials=args.trials)

    completed = [t for t in study.trials if t.state == optuna.trial.TrialState.COMPLETE]
    completed.sort(key=lambda t: t.value or 0.0, reverse=True)
    top = completed[: args.top_k]

    print(f"\nValidating top {len(top)} candidates on {args.validate_boards * args.players} held-out games...")
    best_validated = None
    for rank, trial in enumerate(top, start=1):
        res = run_eval(
            args.bin,
            trial.params,
            boards=args.validate_boards,
            players=args.players,
            map_id=args.map,
            seed=args.seed + 1_000_000 + rank,
            opponents=args.opponent,
            alchemist=args.alchemist,
            bridges=args.bridges,
        )
        print(
            f"  #{rank} (trial {trial.number}): win_rate={res['win_rate']:.4f} +/- {res['se']:.4f} "
            f"(vp_diff={res['avg_vp_diff']:+.2f}, timeouts={res['timeouts']}, {res['elapsed_ms']}ms)"
        )
        if best_validated is None or res["win_rate"] > best_validated[0]["win_rate"]:
            best_validated = (res, trial.params)

    if best_validated is not None:
        res, params = best_validated
        Path(args.out).write_text(json.dumps(params, indent=2) + "\n")
        print(f"\nSaved best validated weights ({res['win_rate']:.4f} +/- {res['se']:.4f}) to {args.out}")


if __name__ == "__main__":
    main()
