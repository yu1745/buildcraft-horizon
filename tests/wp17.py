#!/usr/bin/env python3
"""Work package 17 (distiller and heat exchanger) in a real client.

  split    a powered distiller turns oil into its recipe's gas and liquid, with the engine's
           generated and pushed uMJ matching the machine battery plus the recipe's energy

  tests/wp17.py [--task wp17] [--only split,...]

The player is driven over the control socket on the isolated 103 runner. Screenshots, command
traces and every metric go to evidence/wp17/. The exit code is 1 when a check fails.
"""
import argparse
import json
import os
import re
import signal
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
from hdb import ControlError, Hdb, control_socket, game_dir  # noqa: E402

EVIDENCE = ROOT / "evidence" / "wp17"
DISTILLER = "buildcraftfactory:distiller"
ENGINE = "buildcraftcore:engine"
TOP = 64
PARTS = ("split",)
SOCKET_ERRORS = (ControlError, OSError, ValueError)
MICRO = 1_000_000


class Game:
    def __init__(self, task, log):
        self.task, self.log = task, log
        self.dir = game_dir(task)
        self.hdb = Hdb(control_socket(task), trace=self.trace)
        self.process = None
        self.worlds = []
        self.output = None

    def trace(self, command, reply):
        self.log.write(f"{time.strftime('%H:%M:%S')} {command}\n    {json.dumps(reply, ensure_ascii=False)[:1200]}\n")
        self.log.flush()

    def say(self, text):
        print(text, flush=True)
        self.log.write(f"## {text}\n")

    def raw(self, *words, timeout=90):
        return self.hdb.request(" ".join(str(word) for word in words), timeout)

    def command(self, text):
        lines = self.raw("command", text)["chat"]
        if not lines and not text.startswith("gamerule"):
            raise SystemExit(f"no answer to {text!r}: the mod group may have been stopped "
                             f"(see {EVIDENCE / 'client.log'})")
        return lines

    def bc(self, *words):
        return self.command("bc " + " ".join(str(word) for word in words))[-1]

    def start(self):
        if self.running():
            raise SystemExit("the client is running")
        try:
            self.hdb.ready(2)
        except (TimeoutError, *SOCKET_ERRORS):
            pass
        else:
            raise SystemExit(f"a client of task {self.task} is already running; stop it first")
        self.output = open(EVIDENCE / "client.log", "a")
        self.process = subprocess.Popen(
            [str(ROOT / "scripts" / "run.sh"), self.task, "--no-pause"],
            stdout=self.output, stderr=subprocess.STDOUT, start_new_session=True,
            env=dict(os.environ, BC_WIDTH="960", BC_HEIGHT="540"))
        (EVIDENCE / "client.pid").write_text(f"{self.process.pid}\n")
        self.hdb.ready(120)
        for key, value in (("tutorialStep", "none"), ("chatVisibility", "2"), ("enableVsync", "false"),
                           ("maxFps", "260"), ("lang", "en_us")):
            try:
                self.raw("options-set", key, value, timeout=20)
            except SOCKET_ERRORS:
                pass

    def running(self):
        return self.process is not None and self.process.poll() is None

    def quit(self):
        if not self.running():
            return
        try:
            self.raw("quit", timeout=40)
        except SOCKET_ERRORS:
            pass
        self.wait_gone(60)
        self.stop()

    def stop(self):
        if self.running():
            os.kill(self.process.pid, signal.SIGTERM)
            self.wait_gone(20)
        if self.output:
            self.output.close()
            self.output = None

    def wait_gone(self, seconds):
        try:
            self.process.wait(seconds)
        except subprocess.TimeoutExpired:
            os.kill(self.process.pid, signal.SIGKILL)
            self.process.wait(10)

    def status(self):
        return self.raw("status", timeout=30)

    def in_world(self):
        return bool((self.status().get("server") or {}).get("loaded", False))

    def wait(self, ticks):
        return self.raw("wait", ticks, timeout=ticks / 20 + 90)

    def new_world(self, tag):
        if self.in_world():
            self.title()
        name = f"Wp17-{tag}-{os.getpid() % 100000}"
        self.raw("open", name, 0, "creative", timeout=120)
        self.hdb.loaded(300)
        self.worlds.append(name)
        self.command("gamerule doMobSpawning false")
        self.command("time set day")
        self.command("weather clear")
        self.command("gamerule doWeatherCycle false")
        self.command("gamerule doDaylightCycle false")
        self.raw("fill", -4, TOP - 1, -4, 12, TOP - 1, 12, "minecraft:stone", timeout=60)
        self.raw("fill", -4, TOP, -4, 12, TOP + 10, 12, "minecraft:air", timeout=60)
        self.stand(0, TOP, 0)
        return name

    def stand(self, x, y, z):
        position = None
        for _ in range(5):
            self.command(f"tp @s {x + 0.5} {y} {z + 0.5}")
            self.wait(2)
            position = self.status()["player"]["position"]
            if abs(position[0] - x - 0.5) < 0.6 and abs(position[2] - z - 0.5) < 0.6 and abs(position[1] - y) < 1.6:
                return
            self.command(f"tp @s {x + 0.5} {y + 30} {z + 0.5}")
        raise SystemExit(f"could not stand the player at {x} {y} {z} (last position {position})")

    def set(self, pos, block):
        self.raw("setblock", *pos, block, timeout=30)
        self.wait(2)

    def block(self, pos):
        return self.raw("getblock", *pos, timeout=30)["block"]

    def title(self):
        if not self.in_world():
            return
        try:
            self.raw("close", timeout=20)
            self.raw("pause", timeout=20)
            try:
                self.raw("click-button", "Save and Quit to Title", timeout=180)
            except SOCKET_ERRORS:
                self.raw("click-button", "保存并退回", timeout=180)
        except SOCKET_ERRORS:
            pass
        for _ in range(90):
            if not self.in_world():
                return
            time.sleep(1)

    def delete_worlds(self):
        self.title()
        for world in self.raw("worlds", timeout=60)["worlds"]:
            if world["folder"] in self.worlds or world["folder"].startswith("Wp17-"):
                try:
                    self.raw("world-delete", world["folder"], "--confirm", timeout=180)
                except SOCKET_ERRORS:
                    pass


class Checks:
    def __init__(self, game):
        self.game, self.results = game, []

    def that(self, name, ok, detail=""):
        self.results.append({
            "check": name,
            "ok": bool(ok),
            "detail": detail if isinstance(detail, dict) else str(detail)[:900],
        })
        self.game.say(f"{'PASS' if ok else 'FAIL'} {name}" + ("" if ok else f": {str(detail)[:500]}"))

    def note(self, text):
        self.game.say(text)
        self.results.append({"check": "note", "ok": True, "detail": text})

    def failed(self):
        return [result for result in self.results if not result["ok"]]


def recipe(name, fluid):
    data = json.loads((ROOT / "data/buildcraftfactory/refinery/recipe" / name).read_text())
    return next(entry for entry in data["recipes"]
                if entry["input"]["fluid"] == fluid and entry.get("industry") in ("modern", "any"))


def contents(game, pos):
    line = game.bc("fluid", "contents", *pos)
    tanks, told = {}, None
    for word in line.split():
        if word.startswith("told="):
            told = word[5:]
        elif word.startswith("tank") and "=" in word:
            name, value = word[4:].split("=", 1)
            head, tail = value.rsplit(":", 1)
            amount, capacity = tail.split("/")
            tanks[name] = (None if head == "empty" else head, int(amount), int(capacity))
    return tanks, told


def mj(game, pos):
    line = game.command(f"bc mj {pos[0]} {pos[1]} {pos[2]}")[0]
    match = re.search(r"mj=(\d+)/(\d+)", line)
    return (int(match[1]), int(match[2])) if match else None


def engine(game, pos):
    line = game.command(f"bc engine {pos[0]} {pos[1]} {pos[2]}")[0]
    found = dict(re.findall(r"(\w+)=([^\s]+)", line))
    for key in ("power", "output", "part", "stage", "ticks", "gen", "pushed", "signal"):
        found[key] = int(found[key])
    return found


def machine_state(game, pos):
    text = game.hdb.data(" ".join(str(value) for value in pos))

    def first(pattern, default=0):
        match = re.search(pattern, text)
        return int(match.group(1)) if match else default

    recipe_match = re.search(r'distillRecipeKey:(?:"([^"]*)"|([^,}]+))', text)
    return {
        "battery": first(r"battery:\{stored:(-?\d+)L?"),
        "distill_power": first(r"distillPower:(-?\d+)L?"),
        "pending": first(r"pendingPowerRefund:(-?\d+)L?"),
        "recipe": (recipe_match.group(1) or recipe_match.group(2)).strip() if recipe_match else "",
    }


def split(game, checks):
    wanted = recipe("distiller.json", "buildcraftenergy:oil")
    game.new_world("split")
    distiller = (4, TOP, 4)
    engine_pos = (4, TOP, 5)
    power = (4, TOP - 1, 5)
    game.set(distiller, f"{DISTILLER}[facing=west]")
    game.set(engine_pos, f"{ENGINE}[type=creative,facing=north]")
    game.command(f"data merge block {engine_pos[0]} {engine_pos[1]} {engine_pos[2]} {{CurrentOutputIndex:1}}")
    game.set(power, "minecraft:stone")
    game.bc("fluid", "set", *distiller, "oil", wanted["input"]["amount_mb"])
    game.wait(3)

    before_engine = engine(game, engine_pos)
    before_tanks, _ = contents(game, distiller)
    before_mj = mj(game, distiller)
    before_state = machine_state(game, distiller)
    checks.that("split: the distiller starts with only its input oil",
                before_tanks.get("in") == ("buildcraftenergy:oil", wanted["input"]["amount_mb"], 4000)
                and before_tanks.get("gasOut", (None, 0, 4000))[1] == 0
                and before_tanks.get("liquidOut", (None, 0, 4000))[1] == 0,
                before_tanks)

    game.set(power, "minecraft:redstone_block")
    completed = False
    for _ in range(80):
        game.wait(2)
        tanks, _ = contents(game, distiller)
        if (tanks.get("gasOut", (None, 0, 0))[0:2] == (wanted["gas"]["fluid"], wanted["gas"]["amount_mb"])
                and tanks.get("liquidOut", (None, 0, 0))[0:2] == (wanted["liquid"]["fluid"], wanted["liquid"]["amount_mb"])):
            completed = True
            break

    game.set(power, "minecraft:stone")
    game.wait(4)
    after_tanks, told = contents(game, distiller)
    after_engine = engine(game, engine_pos)
    after_mj = mj(game, distiller)
    after_state = machine_state(game, distiller)
    generated = after_engine["gen"] - before_engine["gen"]
    pushed = after_engine["pushed"] - before_engine["pushed"]
    spent = pushed - after_state["battery"] - after_state["distill_power"] - after_state["pending"]
    recipe_power = wanted["power_uj"]

    checks.that("split: the powered distiller completes the oil recipe",
                completed and after_tanks.get("in", (None, 0, 0))[1] == 0, (completed, after_tanks))
    checks.that("split: the gas tank holds the recipe's gas",
                after_tanks.get("gasOut") == (wanted["gas"]["fluid"], wanted["gas"]["amount_mb"], 4000),
                after_tanks.get("gasOut"))
    checks.that("split: the liquid tank holds the recipe's liquid",
                after_tanks.get("liquidOut") == (wanted["liquid"]["fluid"], wanted["liquid"]["amount_mb"], 4000),
                after_tanks.get("liquidOut"))
    checks.that("split: the creative engine generated exactly what it pushed",
                generated == pushed and after_engine["power"] == 0, (before_engine, after_engine))
    checks.that("split: the machine's MJ capability and saved battery agree",
                after_mj is not None and after_mj[0] == after_state["battery"]
                and after_mj[1] == 1_024_000_000, (before_mj, after_mj, after_state))
    checks.that("split: engine push = machine battery + pending/distill power + 32 MJ recipe",
                pushed == after_state["battery"] + after_state["distill_power"] + after_state["pending"] + recipe_power
                and spent == recipe_power,
                {"generated": generated, "pushed": pushed, "state": after_state, "spent": spent,
                 "recipe_power": recipe_power, "mj": after_mj, "told": told})


RUN = {"split": split}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--task", default="wp17")
    parser.add_argument("--only", default=",".join(PARTS))
    args = parser.parse_args()
    parts = [part.strip() for part in args.only.split(",") if part.strip()]
    unknown = [part for part in parts if part not in RUN]
    if unknown:
        raise SystemExit(f"unknown parts: {', '.join(unknown)}")

    EVIDENCE.mkdir(parents=True, exist_ok=True)
    (EVIDENCE / "client.log").unlink(missing_ok=True)
    log = open(EVIDENCE / "run.log", "w")
    game = Game(args.task, log)
    checks = Checks(game)
    started = time.monotonic()
    error = None
    try:
        game.start()
        for part in parts:
            RUN[part](game, checks)
    except BaseException as exc:
        error = f"{type(exc).__name__}: {exc}"
        raise
    finally:
        try:
            game.delete_worlds()
        finally:
            game.quit()
            log.close()
        summary = {
            "task": args.task,
            "parts": parts,
            "seconds": round(time.monotonic() - started, 1),
            "error": error,
            "results": checks.results,
        }
        (EVIDENCE / "summary.json").write_text(json.dumps(summary, ensure_ascii=False, indent=2) + "\n")
    stopped = ""
    client_log = EVIDENCE / "client.log"
    if client_log.exists():
        stopped = "\n".join(line for line in client_log.read_text(errors="replace").splitlines()
                            if "stopped its group" in line)
    if stopped:
        print(f"FAIL the mod group was stopped:\n{stopped}")
        return 1
    failed = checks.failed()
    print(f"{len(checks.results) - len(failed)} passed, {len(failed)} failed in "
          f"{round(time.monotonic() - started, 1)} s")
    return 1 if failed or error else 0


if __name__ == "__main__":
    raise SystemExit(main())
