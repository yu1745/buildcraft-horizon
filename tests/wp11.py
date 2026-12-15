#!/usr/bin/env python3
"""Work package 11 (power pipes: MJ and FE) in a real client, driven over the control socket.

  rates      every one of the 18 power pipes, seeded with enough power, delivers its BCCE rate
             into a real MJ/FE consumer in one tick (loss off, then loss on)
  smoke      a creative engine pushes through two power pipes into a converter
  connect    flow/family/wood/machine connection rules
  split      weighted allocation across two and three consumers; a loop does not multiply
  chain      64 cobblestone pipes: first arrival and steady rate against the one-pipe-a-tick model
  fe         MJ pipe into an FE machine (whole FE, no micro dust); FE pipe into FE; engine/dynamo
  wrench     real wrench clicks cycle the seven limits and show the action bar messages
  txn        a transaction that pushes into a pipe and aborts leaves the buffer unchanged
  persist    quit/reopen in a new process: buffers, FE remainder, limit shift
  unload     walk far away so the chunk unloads, come back: buffers and remainder survive
  dims       the same coordinates in two dimensions do not share a pipe
  render     screenshots of the flow column at 0, 25 and 100 percent, both directions
  perf       200 pipes loaded and 200 idle: tick time and frame time

  python3 -B tests/wp11.py [--task wp11] [--only rates,smoke,...]

Evidence goes to evidence/wp11/. The exit code is 1 when a check fails.
"""
import argparse
import json
import math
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

EVIDENCE = ROOT / "evidence" / "wp11"
NS = "buildcrafttransport"
PIPE = f"{NS}:pipe_holder"
CONVERTER = "buildcraftcompat:mj_converter"
ENGINE = "buildcraftcore:engine"
TOP = 200
SOCKET_ERRORS = (ControlError, OSError, ValueError)
WRENCH = "buildcraftcore:wrench"
SIDES = ("down", "up", "north", "south", "west", "east")

# BCCE's table (docs/wp11.md 1.1): kind -> (medium, base microMJ or FE, resistance ppm).
KINDS = [
    ("wood_power", "mj", 16_000_000, 5_000),
    ("cobblestone_power", "mj", 4_000_000, 20_000),
    ("stone_power", "mj", 8_000_000, 10_000),
    ("sandstone_power", "mj", 16_000_000, 10_000),
    ("quartz_power", "mj", 32_000_000, 5_000),
    ("iron_power", "mj", 32_000_000, 5_000),
    ("gold_power", "mj", 64_000_000,2_500),
    ("diamond_power", "mj", 256_000_000, 1_000),
    ("diamond_wood_power", "mj", 256_000_000, 1_000),
    ("wood_fe", "fe", 160, 5_000),
    ("cobblestone_fe", "fe", 40, 20_000),
    ("stone_fe", "fe", 80, 10_000),
    ("sandstone_fe", "fe", 160, 10_000),
    ("quartz_fe", "fe", 320, 5_000),
    ("iron_fe", "fe", 320, 5_000),
    ("gold_fe", "fe", 1_280, 2_500),
    ("diamond_fe", "fe", 2_560, 1_000),
    ("diamond_wood_fe", "fe", 2_560, 1_000),
]
PARTS = ("smoke", "rates", "loss", "connect", "chain", "split", "fe", "wrench", "txn",
         "recipes", "persist", "unload", "dims", "render", "perf")


class Game:
    def __init__(self, task):
        self.task = task
        self.dir = game_dir(task)
        self.hdb = Hdb(control_socket(task), trace=self.trace)
        self.process = None
        self.output = None
        self.worlds = []
        self.log = open(EVIDENCE / "commands.log", "a")

    def trace(self, command, reply):
        self.log.write(f"{time.strftime('%H:%M:%S')} {command}\n    {json.dumps(reply, ensure_ascii=False)[:900]}\n")
        self.log.flush()

    def say(self, text):
        print(text, flush=True)
        self.log.write(f"## {text}\n")

    def raw(self, *words, timeout=120):
        return self.hdb.request(" ".join(str(word) for word in words), timeout)

    def command(self, text):
        lines = self.raw("command", text, timeout=120)["chat"]
        if not lines:
            raise SystemExit(f"no answer to {text!r}: the mod's group may have been stopped "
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
        options = self.dir / "options.txt"
        lines = options.read_text().splitlines() if options.exists() else []
        lines = [line for line in lines if not line.startswith("guiScale:")] + ["guiScale:2"]
        options.write_text("\n".join(lines) + "\n")
        self.output = open(EVIDENCE / "client.log", "a")
        self.process = subprocess.Popen(
            [str(ROOT / "scripts" / "run.sh"), self.task, "--no-pause"],
            stdout=self.output, stderr=subprocess.STDOUT, start_new_session=True,
            env=dict(os.environ, BC_WIDTH="960", BC_HEIGHT="540",
                     BC_CLIENT_CPUS=os.environ.get("BC_CLIENT_CPUS", "4-7")))
        (EVIDENCE / "client.pid").write_text(f"{self.process.pid}\n")
        self.hdb.ready(120)
        for key, value in (("tutorialStep", "none"), ("chatVisibility", "2"), ("enableVsync", "false"),
                           ("maxFps", "260"), ("inactivityFpsLimit", "minimized"),
                           ("pauseOnLostFocus", "false")):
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
        if self.output:
            self.output.close()
            self.output = None

    def stop(self):
        if self.running():
            os.kill(self.process.pid, signal.SIGTERM)
            self.wait_gone(20)
        if self.output:
            self.output.close()
            self.output = None
        self.log.close()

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

    def player(self):
        return self.raw("state", timeout=30)["player"]

    def new_world(self, tag):
        if self.in_world():
            self.title()
        name = f"Wp11-{tag}-{os.getpid() % 100000}"
        self.raw("open", name, 0, "creative", timeout=60)
        self.hdb.loaded(300)
        self.worlds.append(name)
        self.command("gamerule minecraft:spawn_mobs false")
        self.raw("fill", -16, TOP - 1, -12, 64, TOP - 1, 84, "minecraft:stone", timeout=90)
        self.raw("fill", -16, TOP, -12, 64, TOP + 24, 84, "minecraft:air", timeout=90)
        self.raw("time", 6000)
        self.wait(10)
        self.stand(0.5, TOP, 4.5)
        return name

    def open_world(self, name):
        if self.in_world():
            self.title()
        self.raw("open", name, 0, "creative", timeout=60)
        self.hdb.loaded(300)
        self.wait(10)

    def wait(self, ticks):
        try:
            return int(self.raw("wait", ticks, timeout=ticks / 20 + 180).get("ticks", 0))
        except ControlError as error:
            if "not advancing" not in str(error):
                raise
            try:
                self.raw("click-button", "Back to Game", timeout=30)
                self.raw("options-set", "pauseOnLostFocus", "false", timeout=20)
                self.wait(5)
            except SOCKET_ERRORS:
                pass
            return int(self.raw("wait", ticks, timeout=ticks / 20 + 180).get("ticks", 0))

    def stand(self, x, y, z):
        position = None
        for _ in range(6):
            self.raw("tp", x, y, z, timeout=30)
            self.wait(3)
            position = self.player()["position"]
            if all(abs(position[axis] - want) < 0.08 for axis, want in enumerate((x, y, z))):
                return position
            self.raw("tp", x, y + 3, z, timeout=30)
            self.wait(12)
        raise SystemExit(f"could not stand the player at {x} {y} {z}: {position}")

    def look_at(self, point):
        eye = self.player()["eye"]
        dx, dy, dz = (point[axis] - eye[axis] for axis in range(3))
        yaw = math.degrees(math.atan2(-dx, dz))
        pitch = -math.degrees(math.atan2(dy, math.hypot(dx, dz)))
        self.raw("look", f"{yaw:.4f}", f"{pitch:.4f}", timeout=30)

    def aim(self, pos):
        self.look_at([pos[axis] + 0.5 for axis in range(3)])
        self.wait(3)
        return self.raw("looking-at", timeout=30)

    def click(self, pos=None, face=None, item=None):
        if pos is not None:
            if item is not None:
                self.raw("give", item, 1, timeout=30)
                self.wait(2)
            cross = self.aim(pos)
            if (cross.get("block") or {}).get("pos") != list(pos):
                raise SystemExit(f"not aiming at {pos}: {cross}")
        self.wait(2)
        reply = self.raw("mouse", "right", "click", timeout=30)
        self.wait(2)
        return reply

    def block(self, *pos):
        return self.raw("getblock", *pos, timeout=30)["block"]

    def setblock(self, pos, state):
        self.raw("setblock", *pos, state, timeout=30)

    def shot(self, name):
        path = EVIDENCE / name
        path.unlink(missing_ok=True)
        self.raw("screenshot", path, timeout=30)
        deadline = time.monotonic() + 15
        while not path.exists():
            if time.monotonic() > deadline:
                raise SystemExit(f"no screenshot came for {name}")
            time.sleep(0.05)
        time.sleep(0.2)
        return path

    def bench(self, seconds=5):
        reply = self.raw("bench", seconds, "raw", timeout=seconds + 60)
        return {"frames": reply["frames"], "avg_fps": reply["avg_fps"], "low_1pct_fps": reply["low_1pct_fps"],
                "frame_p50_ms": reply["p50_ms"], "frame_p95_ms": reply["p95_ms"],
                "frame_p99_ms": reply["p99_ms"], "frame_max_ms": reply["max_ms"]}

    def profile(self, ticks=200):
        self.bc("perf", ticks)
        self.wait(ticks + 10)
        report = None
        for _ in range(40):
            lines = self.raw("command", "bc perf", timeout=120).get("chat") or []
            if lines:
                report = lines[-1]
                break
            self.wait(5)
        if report is None:
            raise SystemExit("bc perf gave no report")
        hooks = {hook: {"calls": int(calls), "total_ms": float(total)} for hook, calls, total in
                 re.findall(r"(\S+) calls=(\d+) total_ms=([\d.]+) mean_us=[\d.]+", report)}
        return {"report": report, "hooks": hooks}

    def title(self):
        if not self.in_world():
            return
        try:
            self.raw("close", timeout=20)
            self.raw("pause", timeout=20)
            self.raw("click-button", "Save and Quit to Title", timeout=120)
        except SOCKET_ERRORS:
            pass
        for _ in range(60):
            if not self.in_world():
                return
            time.sleep(1)

    def delete_worlds(self):
        self.title()
        for world in self.raw("worlds", timeout=30)["worlds"]:
            if world["folder"] in self.worlds or world["folder"].startswith("Wp11-"):
                self.raw("world-delete", world["folder"], "--confirm", timeout=120)


class Checks:
    def __init__(self, game):
        self.game, self.results = game, []

    def that(self, name, ok, detail=""):
        self.results.append({"check": name, "ok": bool(ok),
                             "detail": detail if isinstance(detail, dict) else str(detail)[:600]})
        self.game.say(f"{'PASS' if ok else 'FAIL'} {name}" + ("" if ok else f": {str(detail)[:400]}"))

    def aimed(self, name, pos):
        cross = self.game.aim(pos)
        block = cross.get("block") or {}
        ok = block.get("pos") == list(pos)
        self.that(name, ok, f"crosshair={cross}")
        return ok

    def failed(self):
        return [result for result in self.results if not result["ok"]]


def pipe(kind):
    return f"{PIPE}[kind={kind}]"


PROBE = re.compile(
    r"kind=(?P<kind>\S+) max=(?P<max>-?\d+) shift=(?P<shift>\d+) disabled=(?P<disabled>\w+) "
    r"conn=(?P<conn>\w+) idle=(?P<idle>\w+) (?P<rest>.*)")
SECTION = re.compile(r"(down|up|north|south|west|east)=(-?\d+)/(-?\d+) d=(-?\d+) f=(-?\d+)")


def probe(game, pos):
    line = game.bc("ppipe", *pos)
    match = PROBE.search(line)
    if match is None:
        return {"line": line, "error": "not a power pipe"}
    out = {key: (int(value) if key in ("max", "shift") else value) for key, value in match.groupdict().items()}
    out["sections"] = {name: {"power": int(power), "next": int(next_power), "display": int(display), "flow": int(flow)}
                       for name, power, next_power, display, flow in SECTION.findall(line)}
    out["line"] = line
    return out


def converter(game, pos):
    line = game.bc("mj", *pos)
    match = re.search(r"fe=(\d+)/(\d+)", line)
    fe = int(match[1]) if match else -1
    cap = int(match[2]) if match else -1
    return {"fe": fe, "capacity": cap, "line": line}


def set_converter(game, pos, fe):
    game.bc("mj", "fe", *pos, fe)
    return converter(game, pos)


def setup_converter(game, pos):
    game.setblock(pos, CONVERTER)
    game.wait(2)
    set_converter(game, pos, 0)


def run_part(game, checks, part):
    if part == "smoke":
        part_smoke(game, checks)
    elif part == "rates":
        part_rates(game, checks)
    elif part == "loss":
        part_loss(game, checks)
    elif part == "connect":
        part_connect(game, checks)
    elif part == "chain":
        part_chain(game, checks)
    elif part == "split":
        part_split(game, checks)
    elif part == "fe":
        part_fe(game, checks)
    elif part == "wrench":
        part_wrench(game, checks)
    elif part == "txn":
        part_txn(game, checks)
    elif part == "recipes":
        part_recipes(game, checks)
    elif part == "persist":
        part_persist(game, checks)
    elif part == "unload":
        part_unload(game, checks)
    elif part == "dims":
        part_dims(game, checks)
    elif part == "render":
        part_render(game, checks)
    elif part == "perf":
        part_perf(game, checks)
    else:
        raise SystemExit(f"unknown part {part}")


def part_smoke(game, checks):
    """A creative engine pushes through a wooden and a cobblestone power pipe into a converter."""
    game.new_world("smoke")
    # The engine faces east into the wooden pipe at (1,200,0); the stone pipe at (2,200,0) reaches
    # the converter at (3,200,0).
    engine = (0, TOP, 0)
    wood = (1, TOP, 0)
    stone = (2, TOP, 0)
    sink = (3, TOP, 0)
    game.setblock(engine, f"{ENGINE}[type=creative,facing=east]")
    game.setblock(wood, pipe("wood_power"))
    game.setblock(stone, pipe("cobblestone_power"))
    game.setblock(sink, CONVERTER)
    game.wait(8)
    game.bc("ppipe", "loss", "off")
    checks.that("smoke.wood_connected", "east=true" in game.block(*wood) and "west=true" in game.block(*wood),
                game.block(*wood))
    checks.that("smoke.stone_connected", "east=true" in game.block(*stone) and "west=true" in game.block(*stone),
                game.block(*stone))
    before = converter(game, sink)
    game.wait(80)
    after = converter(game, sink)
    checks.that("smoke.engine_pushed", after["fe"] > before["fe"],
                {"before": before["line"], "after": after["line"], "wood": probe(game, wood)["line"]})
    # A seeded pipe pushes its whole capacity through the real distribute path.
    set_converter(game, sink, 0)
    game.bc("ppipe", "seed", *wood, "west", 8_000_000)
    game.wait(5)
    got = converter(game, sink)
    checks.that("smoke.seeded_delivery", got["fe"] == 80,
                {"got": got["line"], "wood": probe(game, wood)["line"], "stone": probe(game, stone)["line"]})


def run_rate_case(game, checks, kind, medium, base, ppm, name, loss=False):
    pos = (0, TOP, 0)
    sink = (1, TOP, 0)
    game.setblock(pos, pipe(kind))
    setup_converter(game, sink)
    game.wait(4)
    game.bc("ppipe", "loss", "on" if loss else "off")
    set_converter(game, sink, 0)
    amount = base
    game.bc("ppipe", "seed", *pos, "west", amount)
    game.wait(6)
    got = converter(game, sink)
    if medium == "mj":
        delivered_micro = got["fe"] * 100_000
        if loss:
            resistance = ppm
            expected_micro = base - (base * resistance // 1_000_000)
            # Whole-FE boundary: only whole FE cross into the converter.
            expected_micro = (expected_micro // 100_000) * 100_000
        else:
            expected_micro = base
        delivered = delivered_micro
        expected = expected_micro
    else:
        delivered = got["fe"]
        if loss:
            lost = (base * ppm) // 1_000_000
            expected = base - lost
        else:
            expected = base
    ok = expected > 0 and abs(delivered - expected) <= max(1, expected * 0.01)
    checks.that(name, ok, {"kind": kind, "expected": expected, "delivered": delivered,
                           "probe": probe(game, pos)["line"], "converter": got["line"]})
    # Reset the pipe for the next case.
    game.setblock(pos, "minecraft:air")
    game.setblock(sink, "minecraft:air")
    game.wait(2)


def part_rates(game, checks):
    game.new_world("rates")
    for kind, medium, base, ppm in KINDS:
        run_rate_case(game, checks, kind, medium, base, ppm, f"rates.{kind}")
    # A freshly placed pipe shows clean state again after the last removal.
    game.bc("ppipe", "loss", "off")


def part_loss(game, checks):
    game.new_world("loss")
    for kind, medium, base, ppm in KINDS:
        run_rate_case(game, checks, kind, medium, base, ppm, f"loss.{kind}", loss=True)
    game.bc("ppipe", "loss", "off")


# The remaining parts are implemented below; until then they report as not run.
def _todo(part):
    def run(game, checks):
        checks.that(f"{part}.todo", False, "not implemented yet")
    return run


part_connect = _todo("connect")
part_chain = _todo("chain")
part_split = _todo("split")
part_fe = _todo("fe")
part_wrench = _todo("wrench")
part_txn = _todo("txn")
part_recipes = _todo("recipes")
part_persist = _todo("persist")
part_unload = _todo("unload")
part_dims = _todo("dims")
part_render = _todo("render")
part_perf = _todo("perf")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--task", default="wp11")
    parser.add_argument("--only", default="")
    args = parser.parse_args()
    parts = [word for word in args.only.split(",") if word] or list(PARTS)
    for part in parts:
        if part not in PARTS:
            raise SystemExit(f"unknown part {part}")
    EVIDENCE.mkdir(parents=True, exist_ok=True)
    game = Game(args.task)
    checks = Checks(game)
    try:
        game.start()
        for part in parts:
            game.say(f"===== {part} =====")
            run_part(game, checks, part)
            (EVIDENCE / "summary.json").write_text(json.dumps(checks.results, indent=2, ensure_ascii=False))
        game.delete_worlds()
    finally:
        game.stop()
    failed = checks.failed()
    game.say(f"{len(checks.results) - len(failed)}/{len(checks.results)} checks passed")
    if failed:
        sys.exit(1)


if __name__ == "__main__":
    main()
