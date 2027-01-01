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
from PIL import Image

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
PARTS = ("smoke", "rates", "loss", "account", "engines", "connect", "chain", "split", "fe", "wrench", "txn",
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
        if not self.log.closed:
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
            env=dict(os.environ, BC_WIDTH="960", BC_HEIGHT="540"))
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

    def stats(self):
        line = self.bc("stats")
        clock = {key: float(value) for key, value in re.findall(r"(\w+)=([\d.]+)", line.rsplit("|", 1)[-1])}
        return {"line": line, "clock": clock}

    def profile(self, ticks=200, frames=None):
        self.bc("perf", ticks)
        if frames is not None:
            frames.append(self.bench())
        self.wait(ticks + 10 if frames is None else ticks - 100)
        report = None
        for _ in range(40):
            lines = self.raw("command", "bc perf", timeout=120).get("chat") or []
            if lines and "running=false" in lines[-1]:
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
    r"conn=(?P<conn>\w+) idle=(?P<idle>\w+) rem=(?P<rem>-?\d+) (?P<rest>.*)")
SECTION = re.compile(r"(down|up|north|south|west|east)=(-?\d+)/(-?\d+) d=(-?\d+) f=(-?\d+)")


def probe(game, pos):
    line = game.bc("ppipe", *pos)
    match = PROBE.search(line)
    if match is None:
        return {"line": line, "error": "not a power pipe"}
    out = {key: (int(value) if key in ("max", "shift", "rem") else value) for key, value in match.groupdict().items()}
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
    elif part == "account":
        part_account(game, checks)
    elif part == "engines":
        part_engines(game, checks)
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
    game.setblock((engine[0], TOP - 1, engine[2]), "minecraft:redstone_block")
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
    if loss:
        game.bc("ppipe", "seed", *pos, "west", base)
    else:
        game.bc("ppipe", "feed", *pos, "west", base * 2, 3)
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
    if not loss:
        delivered /= 3
    ok = expected > 0 and abs(delivered - expected) <= expected * 0.01
    if loss:
        state = probe(game, pos)
        lost, remainder = divmod(base * ppm, 1_000_000)
        if medium == "mj" and delivered < base - lost:
            consumed = (delivered * 1_000_000 + 999_999 - ppm) // (1_000_000 - ppm)
            lost = consumed - delivered
        checks.that(f"ledger.{kind}", delivered + held(state) + lost == base
                    and state["rem"] == (remainder if medium == "fe" else 0),
                    {"input": base, "delivered": delivered, "lost": lost, "state": state["line"]})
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


def held(probe_result):
    """The power buffered across one pipe's six faces, both current and next."""
    return sum(section["power"] + section["next"] for section in probe_result.get("sections", {}).values())


def wait_until(game, predicate, tries=40, wait=2):
    for _ in range(tries):
        value = predicate()
        if value:
            return value
        game.wait(wait)
    return None


def engine_line(game, pos):
    return parse_engine(game.bc("engine", *pos))


def parse_engine(line):
    def num(key):
        match = re.search(rf"(?:^|\s){key}=(-?\d+)", line)
        return int(match[1]) if match else -1
    return {"line": line, "gen": num("gen"), "pushed": num("pushed"), "power": num("power"), "part": num("part")}


def part_account(game, checks):
    """What the engine generated is what the pipes hold plus what the consumer got; and an engine
    spends nothing without demand, with a full consumer, or with the limiter disabled."""
    game.new_world("account")
    y = TOP
    engine = (0, y, 0)
    wood = (1, y, 0)
    line_pipe = (2, y, 0)
    sink = (3, y, 0)
    game.setblock(engine, f"{ENGINE}[type=creative,facing=east]")
    game.setblock((engine[0], y - 1, engine[2]), "minecraft:redstone_block")
    game.setblock(wood, pipe("wood_power"))
    game.setblock(line_pipe, pipe("cobblestone_power"))
    setup_converter(game, sink)
    game.wait(120)
    source_line, region, sink_line = game.bc("ppipe", "ledger", *engine, *sink).split(" | ")
    e = parse_engine(source_line)
    pipes = int(re.search(r"micro=(\d+)", region)[1])
    fe = int(re.search(r"fe=(\d+)/", sink_line)[1]) * 100_000
    checks.that("account.generated_equals_buffers_plus_consumer",
                e["pushed"] > 0 and fe > 0 and "count=2 " in region
                and e["gen"] == e["power"] + pipes + fe and e["pushed"] == pipes + fe,
                {"engine": e["line"], "pipes": pipes, "consumer_micro": fe,
                 "wood": probe(game, wood)["line"], "cobblestone": probe(game, line_pipe)["line"]})

    # A full consumer: the engine pushes nothing more.
    set_converter(game, sink, 10000)
    game.wait(10)
    before = engine_line(game, engine)
    game.wait(60)
    after = engine_line(game, engine)
    checks.that("account.full_consumer_engine_pays_zero", after["pushed"] == before["pushed"],
                {"before": before["line"], "after": after["line"]})

    # No consumer at all: the engine still pushes nothing.
    game.setblock(sink, "minecraft:air")
    game.wait(10)
    before = engine_line(game, engine)
    game.wait(60)
    after = engine_line(game, engine)
    checks.that("account.no_consumer_engine_pays_zero", after["pushed"] == before["pushed"],
                {"before": before["line"], "after": after["line"]})

    # The limiter's highest stop (shift 6) disables the whole pipe.
    game.setblock(line_pipe, pipe("iron_power"))
    setup_converter(game, sink)
    set_converter(game, sink, 0)
    game.wait(10)
    game.bc("ppipe", "shift", *line_pipe, 6)
    game.wait(10)
    before = engine_line(game, engine)
    game.wait(60)
    after = engine_line(game, engine)
    checks.that("account.disabled_limiter_engine_pays_zero", after["pushed"] == before["pushed"],
                {"before": before["line"], "after": after["line"], "pipe": probe(game, line_pipe)["line"]})
    game.bc("ppipe", "shift", *line_pipe, 0)
    game.wait(100)
    resumed = engine_line(game, engine)
    checks.that("account.reenabled_limiter_resumes", resumed["pushed"] > after["pushed"],
                {"after": after["line"], "resumed": resumed["line"]})
    source = (0, y, 5)
    single = (1, y, 5)
    destination = (2, y, 5)
    game.bc("ppipe", "loss", "on")
    game.setblock(source, f"{ENGINE}[type=creative,facing=east]")
    game.setblock(single, pipe("wood_power"))
    setup_converter(game, destination)
    game.setblock((0, y - 1, 5), "minecraft:redstone_block")
    wait_until(game, lambda: converter(game, destination)["fe"] > 0, tries=60)
    source_line, region, sink_line = game.bc("ppipe", "ledger", *source, *destination).split(" | ")
    paid = parse_engine(source_line)["pushed"]
    stored = int(re.search(r"micro=(\d+)", region)[1])
    received = int(re.search(r"fe=(\d+)/", sink_line)[1]) * 100_000
    gross = (received * 1_000_000 + 994_999) // 995_000
    checks.that("account.engine_loss_matches_partial_acceptance", paid > 0 and received > 0
                and gross > received and paid == stored + gross,
                {"paid": paid, "stored": stored, "received": received, "loss": gross - received})
    game.bc("ppipe", "loss", "off")


def part_engines(game, checks):
    game.new_world("engines")
    for kind, row in (("stone", 0), ("iron", 4), ("converter", 8)):
        source = (0, TOP, row)
        game.setblock(source, CONVERTER if kind == "converter" else f"{ENGINE}[type={kind},facing=east]")
        game.setblock((1, TOP, row), pipe("wood_power"))
        game.setblock((2, TOP, row), pipe("gold_power"))
        game.setblock((3, TOP, row), "buildcraftenergy:mj_dynamo[facing=east]")
        game.setblock((3, TOP - 1, row), "minecraft:redstone_block")
        game.setblock((4, TOP, row), CONVERTER)
        if kind == "stone":
            game.raw("container", *source, "minecraft:coal", 1)
        elif kind == "iron":
            game.bc("engine_tank", *source, 0, "oil", 1000)
            game.bc("engine_tank", *source, 1, "water", 1000)
        else:
            set_converter(game, source, 500)
        if kind != "converter":
            game.setblock((0, TOP - 1, row), "minecraft:redstone_block")
    game.wait(160)
    for kind, row in (("stone", 0), ("iron", 4), ("converter", 8)):
        source = (0, TOP, row)
        output = converter(game, (4, TOP, row))["fe"]
        details = {"output_fe": output, "dynamo": game.bc("dynamo", 3, TOP, row),
                   "wood": probe(game, (1, TOP, row))["line"], "gold": probe(game, (2, TOP, row))["line"]}
        if kind == "converter":
            details["source"] = converter(game, source)
            checks.that("engines.wood_extracts_passive_mj", details["source"]["fe"] == 0 and output == 500, details)
        else:
            details["engine"] = engine_line(game, source)
            checks.that(f"engines.{kind}_runs_dynamo", details["engine"]["pushed"] > 0 and output > 0, details)


def part_connect(game, checks):
    game.new_world("connect")
    y = TOP

    def pair(a, b):
        game.setblock((0, y, 0), a)
        game.setblock((1, y, 0), b)
        game.wait(5)
        first = game.block(0, y, 0)
        second = game.block(1, y, 0)
        for expected, actual in ((a, first), (b, second)):
            block, _, props = expected.partition("[")
            if block != actual.partition("[")[0] or props.removesuffix("]") not in actual:
                raise SystemExit(f"unexpected block {actual} for {expected}")
        east = "east=true" in first
        if not east:
            cross = game.aim((0, y, 0))
            if "east=false" not in first or (cross.get("block") or {}).get("pos") != [0, y, 0]:
                raise SystemExit(f"unconfirmed rejection {first} {second} {cross}")
        game.setblock((0, y, 0), "minecraft:air")
        game.setblock((1, y, 0), "minecraft:air")
        game.wait(2)
        return east

    checks.that("connect.wood_to_gold", pair(pipe("wood_power"), pipe("gold_power")), "")
    checks.that("connect.wood_to_wood", not pair(pipe("wood_power"), pipe("diamond_wood_power")), "")
    checks.that("connect.fe_wood_to_wood", not pair(pipe("wood_fe"), pipe("diamond_wood_fe")))
    checks.that("connect.stone_to_stone", pair(pipe("stone_power"), pipe("stone_power")), "")
    checks.that("connect.stone_to_cobble", not pair(pipe("stone_power"), pipe("cobblestone_power")), "")
    checks.that("connect.quartz_to_quartz", pair(pipe("quartz_power"), pipe("quartz_power")), "")
    checks.that("connect.quartz_to_stone", not pair(pipe("quartz_power"), pipe("stone_power")), "")
    checks.that("connect.open_to_open", pair(pipe("iron_power"), pipe("gold_power")), "")
    checks.that("connect.mj_to_fe", not pair(pipe("iron_power"), pipe("iron_fe")), "")
    checks.that("connect.power_to_item", not pair(pipe("iron_power"), pipe("wood_item")), "")
    checks.that("connect.power_to_plain_block", not pair(pipe("iron_power"), "minecraft:stone"), "")
    checks.that("connect.fe_to_plain_block", not pair(pipe("iron_fe"), "minecraft:stone"), "")
    checks.that("connect.fe_to_fe", pair(pipe("stone_fe"), pipe("stone_fe")), "")
    checks.that("connect.fe_stone_to_cobble", not pair(pipe("stone_fe"), pipe("cobblestone_fe")), "")
    checks.that("connect.fe_to_mj", not pair(pipe("stone_fe"), pipe("gold_power")), "")
    for kind in ("gold_fe", "gold_power"):
        for other in ("wood_fluid", "wood_item"):
            checks.that(f"connect.{kind}_rejects_{other}", not pair(pipe(kind), pipe(other)))

    # The engine's facing face only joins a receiving (wooden) MJ pipe.
    game.setblock((0, y, 0), f"{ENGINE}[type=creative,facing=east]")
    game.setblock((1, y, 0), pipe("wood_power"))
    game.wait(5)
    checks.that("connect.engine_to_wood", "west=true" in game.block(1, y, 0), game.block(1, y, 0))
    game.setblock((1, y, 0), "minecraft:air")
    game.setblock((0, y, 0), f"{ENGINE}[type=creative,facing=east]")
    game.setblock((1, y, 0), pipe("cobblestone_power"))
    game.wait(5)
    checks.aimed("connect.nonwood_target", (1, y, 0))
    checks.that("connect.engine_to_nonwood", "west=false" in game.block(1, y, 0), game.block(1, y, 0))
    game.setblock((0, y, 0), "minecraft:air")
    game.setblock((1, y, 0), "minecraft:air")
    game.wait(2)

    # A power pipe does not connect to a wooden item pipe, so it cannot power one.
    checks.that("connect.wood_item_not_powered_by_power",
                not pair(pipe("gold_power"), pipe("wood_item")), "")

    # The FE side: an FE pipe joins a converter (ENERGY), and a wood FE pipe accepts a push from
    # an FE engine's ENERGY face.
    checks.that("connect.fe_to_converter", pair(pipe("stone_fe"), CONVERTER), "")
    checks.that("connect.wood_fe_to_converter", pair(pipe("wood_fe"), CONVERTER), "")
    game.setblock((0, y, 0), f"{ENGINE}[type=fe,facing=north]")
    game.bc("freeze", 0, y, 0)
    game.setblock((1, y, 0), pipe("wood_fe"))
    game.wait(5)
    checks.that("connect.fe_engine_to_wood_fe", "west=true" in game.block(1, y, 0), game.block(1, y, 0))


def part_chain(game, checks):
    game.new_world("chain")
    y = TOP
    length = 64
    for x in range(length):
        game.setblock((x, y, 0), pipe("cobblestone_power"))
    game.setblock((length, y, 0), CONVERTER)
    # Let the sink's demand walk all 64 pipes back to the head first (one pipe a tick), then feed
    # the head at its full 4 MJ/t: energy now takes 64 ticks to cross the chain.
    game.wait(80)
    set_converter(game, (length, y, 0), 0)
    feed = game.bc("ppipe", "feed", 0, y, 0, "west", 4_000_000, 160)
    start = int(re.search(r"tick=(\d+)", feed)[1])

    def meter():
        line = game.bc("ppipe", "meter", length, y, 0)
        return int(re.search(r"tick=(\d+)", line)[1]) - start, int(re.search(r"fe=(\d+)/", line)[1])

    game.wait(58)
    samples = [meter()]
    while samples[-1][0] < 68:
        samples.append(meter())
    first = next(((tick, fe) for tick, fe in samples if fe > 0), None)
    tick_a, steady_a = samples[-1]
    game.wait(20)
    tick_b, steady_b = meter()
    rate = (steady_b - steady_a) / (tick_b - tick_a)
    checks.that("chain.first_arrival_after_demand_and_energy",
                first == (64, 40) and (63, 0) in samples, {"samples": samples, "first": first})
    checks.that("chain.steady_rate_is_one_pipe_capacity", abs(rate - 40.0) <= 1.0,
                {"fe_per_tick": rate, "a": steady_a, "b": steady_b,
                 "head": probe(game, (0, y, 0))["line"], "tail": probe(game, (length - 1, y, 0))["line"]})


def part_split(game, checks):
    game.new_world("split")
    y = TOP
    junction = (0, y, 0)
    east = (1, y, 0)
    south = (0, y, 1)
    north = (0, y, -1)
    game.setblock(junction, pipe("gold_power"))
    for pos in (east, south, north):
        setup_converter(game, pos)
    # Different demands below the pipe's capacity: 400, 200 and 100 FE (40, 20 and 10 MJ).
    set_converter(game, east, 9600)
    set_converter(game, south, 9800)
    set_converter(game, north, 9900)
    game.wait(8)
    game.bc("ppipe", "seed", *junction, "west", 64_000_000)
    game.wait(8)
    a, b, c = (converter(game, pos)["fe"] - start for pos, start in ((east, 9600), (south, 9800), (north, 9900)))
    total = a + b + c
    checks.that("split.three_consumers_total", abs(total - 640) <= 2,
                {"a": a, "b": b, "c": c, "total": total, "probe": probe(game, junction)["line"]})
    checks.that("split.three_consumers_ratio_4_2_1",
                abs(a / max(1, c) - 4.0) <= 0.15 and abs(b / max(1, c) - 2.0) <= 0.15,
                {"a": a, "b": b, "c": c})

    # Remove the largest consumer: the remaining two share the whole 64 MJ in their own ratio.
    game.setblock(east, "minecraft:air")
    set_converter(game, south, 9500)
    set_converter(game, north, 9750)
    game.wait(10)
    game.bc("ppipe", "seed", *junction, "west", 64_000_000)
    game.wait(8)
    b2 = converter(game, south)["fe"] - 9500
    c2 = converter(game, north)["fe"] - 9750
    checks.that("split.one_disconnected_other_takes_over",
                abs((b2 + c2) - 640) <= 2 and abs(b2 / max(1, c2) - 2.0) <= 0.1,
                {"b": b2, "c": c2, "total": b2 + c2})

    # A ring does not multiply the energy it holds.
    ring = [(10, y, 10), (11, y, 10), (11, y, 11), (10, y, 11)]
    for pos in ring:
        game.setblock(pos, pipe("gold_power"))
    ring_sink = (12, y, 10)
    setup_converter(game, ring_sink)
    set_converter(game, ring_sink, 0)
    game.wait(10)
    game.bc("ppipe", "seed", *ring[0], "west", 64_000_000)
    game.wait(200)
    initial = game.bc("ppipe", "region", *ring[0], *ring[2])
    delivered = converter(game, ring_sink)["fe"] * 100_000
    game.setblock(ring_sink, "minecraft:air")
    game.wait(10)
    final = game.bc("ppipe", "region", *ring[0], *ring[2])
    stored = int(re.search(r"micro=(\d+)", final)[1])
    checks.that("split.loop_conserves_energy", initial == final and "count=4 " in final
                and delivered > 0 and stored + delivered == 64_000_000,
                {"before": initial, "after": final, "stored": stored, "delivered": delivered, "sum": stored + delivered,
                 "ring": [probe(game, pos)["line"] for pos in ring]})


def part_fe(game, checks):
    game.new_world("fe")
    y = TOP
    # An MJ pipe into an FE-only machine (an FE engine's non-facing side has ENERGY, not MJ).
    pipe_pos = (0, y, 0)
    machine = (1, y, 0)
    game.setblock(pipe_pos, pipe("gold_power"))
    game.setblock(machine, f"{ENGINE}[type=fe,facing=north]")
    game.wait(8)
    game.bc("ppipe", "seed", *pipe_pos, "south", 1_234_567)
    game.wait(8)
    # `bc mj` reports an engine's CurrentFE as fe=.
    line = game.bc("mj", *machine)
    match = re.search(r"fe=(\d+)/(\d+)", line)
    fe_after = int(match[1]) if match else -1
    checks.that("fe.mj_pipe_to_fe_machine_whole_fe", fe_after == 12,
                {"engine": line, "probe": probe(game, pipe_pos)["line"]})
    towards = held(probe(game, pipe_pos))
    checks.that("fe.mj_dust_stays_in_the_pipe", towards == 1_234_567 - 12 * 100_000,
                {"held": towards, "expected": 1_234_567 - 1_200_000})

    # An FE pipe into an FE machine.
    game.setblock((0, y, 0), "minecraft:air")
    game.setblock(machine, "minecraft:air")
    game.setblock(pipe_pos, pipe("diamond_fe"))
    game.setblock(machine, f"{ENGINE}[type=fe,facing=north]")
    game.wait(8)
    game.bc("ppipe", "seed", *pipe_pos, "south", 2560)
    game.wait(8)
    line = game.bc("mj", *machine)
    match = re.search(r"fe=(\d+)/(\d+)", line)
    fe_after = int(match[1]) if match else -1
    checks.that("fe.fe_pipe_to_fe_machine", fe_after == 2560,
                {"engine": line, "probe": probe(game, pipe_pos)["line"]})

    # A dynamo pushes into a wooden FE pipe, which carries it to a converter.
    game.setblock((0, y, 0), "minecraft:air")
    game.setblock(machine, "minecraft:air")
    dynamo = (0, y, 0)
    pipe_pos = (1, y, 0)
    sink = (2, y, 0)
    game.setblock(dynamo, "buildcraftenergy:mj_dynamo[facing=east]")
    game.setblock((dynamo[0], y - 1, dynamo[2]), "minecraft:redstone_block")
    game.setblock(pipe_pos, pipe("wood_fe"))
    setup_converter(game, sink)
    game.wait(8)
    # The dynamo converts its stored MJ to FE and pushes it out of its facing face.
    game.bc("mj", "set", *dynamo, 10_000_000)
    reached = wait_until(game, lambda: converter(game, sink)["fe"] > 0, tries=30, wait=4)
    checks.that("fe.dynamo_into_wood_fe", bool(reached),
                {"sink": converter(game, sink)["line"], "pipe": probe(game, pipe_pos)["line"],
                 "dynamo": game.bc("mj", *dynamo)})


def part_txn(game, checks):
    game.new_world("txn")
    y = TOP
    pos = (0, y, 0)
    sink = (1, y, 0)
    game.setblock(pos, pipe("wood_power"))
    setup_converter(game, sink)
    game.wait(8)
    before = probe(game, pos)
    reply = game.bc("ppipe", "abort", *pos, "west", 1_000_000)
    game.wait(4)
    after = probe(game, pos)
    checks.that("txn.aborted_insert_leaves_pipe_unchanged",
                "inserted=1000000" in reply and held(before) == 0 and held(after) == 0
                and converter(game, sink)["fe"] == 0,
                {"reply": reply, "before": before["line"], "after": after["line"]})
    game.bc("mj", "push", *pos, "west", 500_000)
    game.wait(4)
    committed = probe(game, pos)
    checks.that("txn.committed_insert_is_kept_or_delivered",
                held(committed) + converter(game, sink)["fe"] * 100_000 == 500_000,
                {"probe": committed["line"], "sink": converter(game, sink)["line"]})
    fe_pipe = (0, y, 4)
    fe_sink = (1, y, 4)
    game.setblock(fe_pipe, pipe("wood_fe"))
    setup_converter(game, fe_sink)
    game.wait(5)
    reply = game.bc("ppipe", "abort", *fe_pipe, "west", 123)
    game.wait(4)
    state = probe(game, fe_pipe)
    checks.that("txn.fe_abort_rolls_back", "inserted=123" in reply and held(state) == 0
                and converter(game, fe_sink)["fe"] == 0, {"reply": reply, "state": state["line"]})


def part_wrench(game, checks):
    game.new_world("wrench")
    y = TOP
    pos = (0, y, 0)
    game.setblock(pos, pipe("iron_power"))
    game.wait(4)
    game.stand(0.5, y, 3.5)
    game.raw("give", WRENCH, 1, timeout=30)
    game.wait(4)
    game.raw("select", WRENCH, timeout=30)
    game.wait(2)
    expected = [(1, 16), (2, 8), (3, 4), (4, 2), (5, 1), (6, 0), (0, 32)]
    all_ok = True
    details = []
    for shift, mj in expected:
        game.click(pos)
        game.wait(3)
        info = probe(game, pos)
        reply = game.raw("messages", 6, timeout=30)
        text = json.dumps(reply, ensure_ascii=False)
        wanted = f"Set MJ limit to {mj} MJ/t" if shift != 6 else "Set MJ limit to 0 MJ/t"
        ok = info.get("shift") == shift and wanted in text
        all_ok &= ok
        details.append({"shift": info.get("shift"), "expect": shift, "msg": wanted, "reply": text[:400]})
    checks.that("wrench.seven_clicks_cycle_and_action_bar", all_ok, {"clicks": details})

    # The FE limiter's message and its seven stops.
    fe_pos = (4, y, 0)
    game.setblock(fe_pos, pipe("iron_fe"))
    game.wait(4)
    game.stand(4.5, y, 3.5)
    for shift, mj in expected:
        game.click(fe_pos)
        game.wait(3)
        text = json.dumps(game.raw("messages", 6, timeout=30), ensure_ascii=False)
        state = probe(game, fe_pos)
        checks.that(f"wrench.fe_limit_{shift}", f"Set FE limit to {mj * 10} FE/t" in text
                    and state.get("shift") == shift, {"msg": text[:400], "probe": state["line"]})


def part_recipes(game, checks):
    """The 36 upgrade/undo recipes exist as vanilla shapeless crafting and name the right ids."""
    ok = True
    details = []
    for family in ("wood", "stone", "cobblestone", "quartz", "gold", "sandstone", "iron", "diamond", "diamond_wood"):
        for from_kind, to_kind in ((f"{family}_item", f"{family}_power"), (f"{family}_power", f"{family}_fe")):
            path = ROOT / "data" / NS / "recipe" / f"{to_kind}.json"
            undo = ROOT / "data" / NS / "recipe" / f"{to_kind}_undo.json"
            if not path.is_file() or not undo.is_file():
                ok = False
                details.append(f"missing {to_kind}")
                continue
            doc = json.loads(path.read_text())
            reverse = json.loads(undo.read_text())
            good = (doc.get("type") == "minecraft:crafting_shapeless"
                    and doc.get("result", {}).get("id") == f"{NS}:{to_kind}"
                    and doc.get("ingredients") == [f"{NS}:{from_kind}", "minecraft:redstone"]
                    and reverse.get("type") == "minecraft:crafting_shapeless"
                    and reverse.get("result", {}).get("id") == f"{NS}:{from_kind}"
                    and reverse.get("ingredients") == [f"{NS}:{to_kind}"])
            if not good:
                ok = False
                details.append(f"bad {to_kind}: {doc} / {reverse}")
    checks.that("recipes.36_upgrade_and_undo", ok, details[:6])


def part_persist(game, checks):
    world = game.new_world("persist")
    y = TOP
    buffered = (0, y, 0)
    fe_pipe = (3, y, 0)
    fe_sink = (4, y, 0)
    limited = (6, y, 0)
    game.setblock(buffered, pipe("gold_power"))
    game.setblock(fe_pipe, pipe("cobblestone_fe"))
    setup_converter(game, fe_sink)
    game.setblock(limited, pipe("iron_power"))
    game.wait(6)
    game.bc("ppipe", "seed", *buffered, "west", 5_000_000)
    game.bc("ppipe", "loss", "on")
    set_converter(game, fe_sink, 0)
    game.bc("ppipe", "seed", *fe_pipe, "west", 25)
    game.wait(8)
    game.setblock(fe_sink, "minecraft:air")
    game.bc("ppipe", "shift", *limited, 3)
    game.wait(30)
    before = {"buffer": probe(game, buffered), "fe": probe(game, fe_pipe), "limit": probe(game, limited)}
    game.quit()
    game.start()
    game.open_world(world)
    game.wait(10)
    after = {"buffer": probe(game, buffered), "fe": probe(game, fe_pipe), "limit": probe(game, limited)}
    checks.that("persist.buffer_after_new_process", held(before["buffer"]) == 5_000_000 and held(after["buffer"]) == 5_000_000,
                {"before": before["buffer"]["line"], "after": after["buffer"]["line"]})
    checks.that("persist.fe_remainder_after_new_process", before["fe"].get("rem") == 500_000 and after["fe"].get("rem") == 500_000,
                {"before": before["fe"]["line"], "after": after["fe"]["line"]})
    checks.that("persist.limit_shift_after_new_process", after["limit"].get("shift") == 3,
                {"before": before["limit"]["line"], "after": after["limit"]["line"]})
    game.bc("ppipe", "loss", "off")


def part_unload(game, checks):
    world = game.new_world("unload")
    y = TOP
    buffered = (0, y, 0)
    fe_pipe = (3, y, 0)
    fe_sink = (4, y, 0)
    limited = (6, y, 0)
    game.setblock(limited, pipe("diamond_fe"))
    game.setblock(buffered, pipe("gold_power"))
    game.setblock(fe_pipe, pipe("cobblestone_fe"))
    setup_converter(game, fe_sink)
    game.wait(8)
    game.bc("ppipe", "seed", *buffered, "west", 5_000_000)
    game.bc("ppipe", "loss", "on")
    set_converter(game, fe_sink, 0)
    game.bc("ppipe", "seed", *fe_pipe, "west", 25)
    game.wait(8)
    game.setblock(fe_sink, "minecraft:air")
    game.bc("ppipe", "shift", *limited, 4)
    game.wait(30)
    before = (probe(game, buffered), probe(game, fe_pipe))
    # Walk far enough away that the server drops the origin chunk.
    game.raw("tp", 2000.5, y, 2000.5, timeout=30)
    game.wait(30)
    gone = game.bc("ppipe", *buffered)
    checks.that("unload.chunk_really_unloaded", "no power pipe there" in gone, gone)
    game.raw("tp", 0.5, y, 4.5, timeout=30)
    game.wait(20)
    after = (probe(game, buffered), probe(game, fe_pipe))
    checks.that("unload.buffer_survives_unload", held(before[0]) == 5_000_000 and held(after[0]) == 5_000_000,
                {"before": before[0]["line"], "after": after[0]["line"]})
    checks.that("unload.remainder_survives_unload", after[1].get("rem") == 500_000,
                {"before": before[1]["line"], "after": after[1]["line"]})
    limit = probe(game, limited)
    checks.that("unload.limit_survives_unload", limit.get("shift") == 4 and limit["max"] == 160, limit["line"])
    game.bc("ppipe", "loss", "off")


def part_dims(game, checks):
    game.new_world("dims")
    y = TOP
    pos = (0, y, 4)
    nether = "execute in minecraft:the_nether run "
    game.command(nether + "forceload add 0 0 15 15")
    game.wait(30)
    game.setblock(pos, pipe("gold_power"))
    game.command(nether + f"setblock {pos[0]} {pos[1]} {pos[2]} {pipe('gold_power')}")
    game.wait(20)
    game.bc("ppipe", "seed", *pos, "west", 5_000_000)
    game.command(nether + f"bc ppipe seed {pos[0]} {pos[1]} {pos[2]} west 3000000")
    game.wait(30)
    overworld = probe(game, pos)
    nether_line = game.command(nether + f"bc ppipe {pos[0]} {pos[1]} {pos[2]}")[-1]
    nether_match = PROBE.search(nether_line)
    nether_held = sum(int(power) + int(next_power)
                      for _, power, next_power, _, _ in SECTION.findall(nether_line)) if nether_match else -1
    checks.that("dims.same_coordinates_are_separate",
                held(overworld) == 5_000_000 and nether_held == 3_000_000,
                {"overworld": overworld["line"], "nether": nether_line})

def camera(game, at, point):
    dx, dy, dz = (point[axis] - at[axis] for axis in range(3))
    yaw = math.degrees(math.atan2(-dx, dz))
    pitch = -math.degrees(math.atan2(dy, math.hypot(dx, dz)))
    game.raw("camera", "pose", *at, f"{yaw:.4f}", f"{pitch:.4f}", timeout=30)
    game.wait(4)


def part_render(game, checks):
    game.new_world("render")
    game.stand(12.5, TOP, 4.5)
    y = TOP
    pipes = []
    consumers = []
    for row, medium in enumerate(("mj", "fe")):
        height = y + 2 + row * 4
        for index in range(9):
            x = index * 3
            kind = [k for k, m, _, _ in KINDS if m == medium][index]
            base = [entry for entry in KINDS if entry[0] == kind][0][2]
            pos = (x, height, 0)
            game.setblock(pos, pipe(kind))
            for cell in ((x, height + 1, 0), (x, height - 1, 0), (x, height, -1),
                         (x - 1, height, 0), (x + 1, height, 0)):
                game.setblock(cell, f"{ENGINE}[type=fe,facing=north]")
                consumers.append(cell)
            pipes.append((kind, medium, base, pos))
    game.wait(12)
    camera(game, (12.5, y + 4.5, 13.5), (12.5, y + 4.5, 0.5))
    game.raw("time", 6000, timeout=30)
    game.wait(6)
    for label in (0, 25, 100):
        if label == 100:
            for x, height, depth in consumers:
                game.raw("command", f"data merge block {x} {height} {depth} {{CurrentFE:0}}")
            amounts = [converter(game, pos)["fe"] for pos in consumers]
            checks.that("render.empty_before_full_load", amounts == [0] * 90, {"stored": amounts})
        if label:
            load = game.bc("ppipe", "load", 0, y + 2, 0, 24, y + 6, 0, "south", label, 25)
            checks.that(f"render.load_{label}_sources", "count=18 " in load, load)
            game.wait(10)
        expected = int(math.sqrt(label / 100) * 1_000_000)
        samples = []
        for sample in range(11 if label else 1):
            if sample:
                game.wait(1)
            line = game.bc("ppipe", "displays", 0, y + 2, 0, 24, y + 6, 0)
            observed = {tuple(map(int, coords.split(","))): int(value)
                        for coords, value in re.findall(r"([\d,-]+)=(\d+)", line)}
            values = {kind: observed.get(pos, -1) for kind, medium, base, pos in pipes}
            samples.append(values)
            if sample in (1, 5, 9):
                game.bc("ppipe", 24, y + 6, 0)
                game.bc("ppipe", 21, y + 6, 0)
            if all(abs(value - expected) <= expected * 0.01 for value in values.values()):
                break
        game.shot(f"render-load-{label}.png")
        checks.that(f"render.load_{label}_display", all(abs(value - expected) <= expected * 0.01
                    for value in values.values()), {"samples": samples})
        game.wait(24)

    # Both flow directions on one pipe: eastwards (feed west, sink east) and westwards (feed
    # east, sink west) show opposite flow signs on the two faces.
    pos = (0, y, 9)
    game.setblock(pos, pipe("gold_power"))
    setup_converter(game, (1, y, 9))
    setup_converter(game, (-1, y, 9))
    camera(game, (0.5, y + 1.2, 12.5), (0.5, y + 0.5, 9.5))
    game.wait(8)
    game.bc("ppipe", "feed", *pos, "west", 16_000_000, 40)
    game.wait(10)
    forward = game.raw("command", f"bc ppipe client {pos[0]} {pos[1]} {pos[2]}", timeout=30)["chat"][-1]
    game.shot("render-forward.png")
    game.wait(50)
    game.bc("ppipe", "feed", *pos, "east", 16_000_000, 40)
    game.wait(16)
    reverse = game.raw("command", f"bc ppipe client {pos[0]} {pos[1]} {pos[2]}", timeout=30)["chat"][-1]
    game.shot("render-reverse.png")
    checks.that("render.flow_direction_reaches_client",
                "flow=[0,0,0,0,1,-1]" in forward.replace(" ", "")
                and "flow=[0,0,0,0,-1,1]" in reverse.replace(" ", ""),
                {"forward": forward, "reverse": reverse})

    # The limiter's seven textures: a close camera on an iron_power pipe.
    iron = (20, y, 9)
    game.setblock(iron, pipe("iron_power"))
    game.wait(6)
    camera(game, (20.5, y + 1.5, 12.5), (20.5, y + 0.5, 9.5))
    texts = []
    textures = []
    for shift in range(7):
        game.bc("ppipe", "shift", *iron, shift)
        game.wait(8)
        path = game.shot(f"render-iron-shift{shift}.png")
        with Image.open(path) as image:
            textures.append(list(image.convert("RGB").crop((440, 230, 520, 310)).getdata()))
        texts.append(game.raw("command", f"bc ppipe client {iron[0]} {iron[1]} {iron[2]}", timeout=30)["chat"][-1])
    checks.that("render.shift_textures_set", probe(game, iron).get("shift") == 6
                and all(f"limit={shift}" in text for shift, text in enumerate(texts)), {"client": texts})
    differences = [sum(first != second for first, second in zip(left, right))
                   for index, left in enumerate(textures) for right in textures[index + 1:]]
    checks.that("render.seven_distinct_iron_textures", min(differences) > 100, {"different_pixels": differences})
    game.raw("camera", "off", timeout=30)
    game.wait(2)

def part_perf(game, checks):
    game.new_world("perf")
    game.raw("fill", -16, TOP - 1, -12, 40, TOP - 1, 60, "minecraft:stone", timeout=90)
    game.raw("fill", -16, TOP, -12, 40, TOP + 12, 60, "minecraft:air", timeout=90)
    camera(game, (10.0, TOP + 19, 17.5), (10.0, TOP, 13.5))
    ticks = 200

    def hook_ms(profile):
        match = re.search(r"level_tick_post calls=(\d+) total_ms=([\d.]+)", profile["report"])
        if match is None or f"ticks={ticks} running=false" not in profile["report"]:
            raise RuntimeError(profile["report"])
        return float(match[2]) / ticks

    frames = []

    def windows(count=3, with_clock=False):
        runs, clocks = [], []
        for index in range(count):
            if with_clock:
                for row in range(4, 24, 2):
                    set_converter(game, (20, TOP, row), 0)
                load = game.bc("ppipe", "load", 0, TOP, 4, 0, TOP, 22, "west", 100, 249)
                checks.that(f"perf.window_{index}_10_sources", "count=10 " in load, load)
                game.wait(32)
                if index == 0:
                    game.shot("perf-200-power-pipes.png")
                rendered = game.bc("ppipe", "stats")
                checks.that(f"perf.window_{index}_visible_columns", "visible=190 rejected=0" in rendered, rendered)
                state = game.bc("ppipe", "region", 0, TOP, 4, 19, TOP, 22)
                checks.that(f"perf.window_{index}_200_loaded", "count=200 micro=760000000 " in state, state)
            runs.append(game.profile(ticks, frames if with_clock else None))
            if with_clock:
                clocks.append(game.stats()["clock"])
                state = game.bc("ppipe", "region", 0, TOP, 4, 19, TOP, 22)
                sinks = [converter(game, (20, TOP, row))["fe"] for row in range(4, 24, 2)]
                checks.that(f"perf.window_{index}_full_rate", all(8000 <= value < 10000 for value in sinks)
                            and "count=200 micro=760000000 " in state, {"sinks": sinks, "region": state})
                game.wait(35)
        values = [hook_ms(run) for run in runs]
        ordered = sorted(values)
        return {"runs": [{"report": run["report"], "ms_per_tick": value} for run, value in zip(runs, values)],
                "values": values, "median_ms": ordered[len(ordered) // 2], "clocks": clocks}

    baseline = windows()
    game.say(f"空场每 tick 毫秒 {baseline['values']}")
    isolated = [(x, TOP, z) for z in range(4, 24, 2) for x in range(0, 40, 2)]
    for pos in isolated[:200]:
        game.setblock(pos, pipe("gold_power"))
    game.wait(40)
    stats = game.bc("ppipe", "stats")
    idle = windows()
    # The mainline already costs ~0.1 ms/tick with nothing placed (entity hooks, mob_despawn); the
    # idle gate is the pipes' own share: each window minus the same-world empty baseline.
    deltas = sorted(i - b for i, b in zip(idle["values"], baseline["values"]))
    idle_ms = deltas[len(deltas) // 2]
    checks.that("perf.idle_200_under_0_1ms", idle_ms <= 0.1 and "pipes=200 awake=0 " in stats,
                {"stats": stats, "median_ms": idle_ms, "values": idle["values"], "baseline": baseline["values"]})
    for pos in isolated[:200]:
        game.setblock(pos, "minecraft:air")

    for row in range(4, 24, 2):
        game.raw("fill", 0, TOP, row, 19, TOP, row, pipe("cobblestone_power"))
        game.setblock((20, TOP, row), CONVERTER)
    game.wait(30)
    flowing = windows(with_clock=True)
    (EVIDENCE / "profiles.json").write_text(json.dumps(
        {"ticks": ticks, "baseline": baseline, "idle": idle, "flowing": flowing, "frames": frames}, indent=2))
    flowing_ms = flowing["median_ms"]
    rows_stats = game.bc("ppipe", "stats")
    checks.that("perf.flowing_200_under_1ms", flowing_ms <= 1.0,
                {"stats": rows_stats, "median_ms": flowing_ms, "values": flowing["values"], "clocks": flowing["clocks"]})
    median = sorted(frame["frame_p95_ms"] for frame in frames)[1]
    checks.that("perf.frame_p95_under_5ms", median <= 5.0, {"frames": frames, "p95": median})
    game.raw("camera", "off", timeout=30)


def main():
    global EVIDENCE
    parser = argparse.ArgumentParser()
    parser.add_argument("--task", default="wp11")
    parser.add_argument("--only", default="")
    args = parser.parse_args()
    if args.only:
        EVIDENCE = EVIDENCE / ("parts-" + args.only.replace(",", "-"))
    parts = [word for word in args.only.split(",") if word] or list(PARTS)
    for part in parts:
        if part not in PARTS:
            raise SystemExit(f"unknown part {part}")
    EVIDENCE.mkdir(parents=True, exist_ok=True)
    for name in ("client.log", "commands.log"):
        (EVIDENCE / name).unlink(missing_ok=True)
    game = Game(args.task)
    checks = Checks(game)
    try:
        game.start()
        for part in parts:
            game.say(f"===== {part} =====")
            run_part(game, checks, part)
            if "stopped its group" in (EVIDENCE / "client.log").read_text():
                checks.that("runtime.group_active", False, part)
                (EVIDENCE / "summary.json").write_text(json.dumps(checks.results, indent=2, ensure_ascii=False))
                raise SystemExit("模组回调停组")
            (EVIDENCE / "summary.json").write_text(json.dumps(checks.results, indent=2, ensure_ascii=False))
        game.delete_worlds()
        game.quit()
        checks.that("runtime.group_active", "stopped its group" not in (EVIDENCE / "client.log").read_text())
        (EVIDENCE / "summary.json").write_text(json.dumps(checks.results, indent=2, ensure_ascii=False))
    finally:
        failed = checks.failed()
        game.say(f"{len(checks.results) - len(failed)}/{len(checks.results)} checks passed")
        game.stop()
    if failed:
        sys.exit(1)


if __name__ == "__main__":
    main()
