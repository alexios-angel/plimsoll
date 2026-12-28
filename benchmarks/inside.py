"""Runs in the judges' container: asks Plimsoll and a judge in turns, and prints lines of JSON.

Every question gets a process of its own, so that the peak memory belongs to that question alone.
From Sorrel, benchmarks/inside.py (Alexios Angel, 2026, LGPL-3.0-or-later), with other programs.
"""

import argparse
import json
import os
import signal
import subprocess
import sys
from pathlib import Path

FOLDER = Path(__file__).parent
NOT_SUPPORTED = 3


def ask(command: list[str], timeout: float) -> dict[str, object]:
    """One run: seconds, kilobytes and answer, or why there is none."""
    try:
        done = subprocess.run(command, capture_output=True, text=True, timeout=timeout)
    except FileNotFoundError:
        return {"error": "not supported"}
    except subprocess.TimeoutExpired:
        return {"error": "too slow"}
    if done.returncode == NOT_SUPPORTED:
        return {"error": "not supported"}
    if done.returncode == -signal.SIGKILL:
        # That is how the container stops what needs too much.
        return {"error": "out of memory"}
    if done.returncode:
        reason = done.stderr.strip().splitlines()[-1:] or [f"stopped with code {done.returncode}"]
        return {"error": reason[0]}
    seconds, memory, answer = done.stdout.split()
    return {"seconds": float(seconds), "memory": int(memory), "answer": answer}


def best_of(runs: list[dict[str, object]]) -> dict[str, object]:
    """The fastest run and the lowest peak. One failure counts, because it may be a wrong answer."""
    failed = [run for run in runs if "error" in run]
    if failed:
        return failed[0]
    answers = {run["answer"] for run in runs}
    if len(answers) > 1:
        return {"error": "gives different answers"}
    seconds = min(float(str(run["seconds"])) for run in runs)
    memory = min(int(str(run["memory"])) for run in runs)
    return {"seconds": seconds, "memory": memory, "answer": answers.pop()}


def commands(setting: str, question: list[str]) -> dict[str, list[str]]:
    """How to ask Plimsoll and the judge."""
    if question[0].startswith("call_"):
        calls = [sys.executable, str(FOLDER / "calls.py"), *question]
        return {"plimsoll": [*calls, "plimsoll"], "judge": [*calls, "gmpy2"]}
    return {
        "plimsoll": ["/plimsoll/bin/time", *question],
        "judge": [f"/judges/{setting}/bin/time", *question],
    }


def take_turns(players: dict[str, list[str]], rounds: int, timeout: float) -> dict[str, object]:
    """Ask in turns, so that a slow moment of the machine hits both."""
    runs: dict[str, list[dict[str, object]]] = {player: [] for player in players}
    for player in [player for _ in range(rounds) for player in players]:
        # Whoever has failed once is not asked again.
        if not runs[player] or "error" not in runs[player][-1]:
            runs[player].append(ask(players[player], timeout))
    return {player: best_of(tries) for player, tries in runs.items()}


def main() -> None:
    """Ask every question, and print a line for each."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("setting", choices=["best", "small"])
    parser.add_argument("--rounds", type=int, default=3)
    parser.add_argument("--seconds", default="0.05")
    parser.add_argument("--timeout", type=float, default=300)
    parser.add_argument("questions", nargs="+", help="NAME-BITS")
    options = parser.parse_args()
    os.environ["PYTHONPATH"] = f"/plimsoll/python:/judges/{options.setting}/python"
    for question in options.questions:
        players = commands(options.setting, [*question.split("-"), options.seconds])
        result = take_turns(players, options.rounds, options.timeout)
        print(json.dumps({"name": question, **result}), flush=True)


if __name__ == "__main__":
    main()
