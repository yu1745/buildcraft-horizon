#!/usr/bin/env python3
"""Work package 14 (the tank) in a real client, driven over the control socket.

  column     one vertical column: a liquid fills from the bottom and drains from the top, a gas
             the other way; the one-pass balance compacts it; two incompatible fluids do not share
             a column even through an empty tank; a dug-out tank breaks and rejoins the column
  conserve   every millibucket stays somewhere: handler moves, an aborted transaction, a target
             that takes only part, a full target, a bucket, and the shards a broken tank drops
  hand       survival and creative right clicks with real buckets, a refused bucket, an empty
             hand, an ordinary item, and the fluid_storage advancement
  menu       the gauge clicked with full, empty, stacked and creative buckets, shift-clicked
             buckets, fluid shards, and an item the tank has no use for
  light      a tank of lava lights the cells beside it, one of water or oil does not
  persist    the column's contents and owner survive leaving the world, quitting the client and
             opening the world in a new process
  compare    the comparator level at every band, and a real comparator block beside the tank
  surface    the world: a half-full tank, a fluid surface continuous across a tank boundary, a
             half-alpha surface, and a gas hanging from the ceiling, each checked at fixed pixels
  gui        the 176x181 panel against ui-baseline/bcce/tank at 1280x720, GUI scale 2, empty and
             with water; the gauge tooltip and both ledgers
  stress     100 tanks in ten columns moving 2 000 mB a tick through the fluid capability: the
             server's MSPT, the level tick callback, and the same world idle

  tests/wp14.py [--task wp14] [--only column,conserve,...]

The package is built first (./scripts/build.sh wp14). Every part gets a new flat world; the worlds
are deleted at the end. Screenshots, command logs and every metric go to evidence/wp14/. The exit
code is 1 when a check fails. The client is pinned to BC_CLIENT_CPUS (default 0-3,8-9) and stopped by
its own pid, never by name.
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

EVIDENCE = ROOT / "evidence" / "wp14"
BCCE = ROOT.parent / "ui-baseline" / "bcce" / "tank"
TANK = "buildcraftfactory:tank"
CAP = 16000
TOP = 64
SOCKET_ERRORS = (ControlError, OSError, ValueError)
SHARD = "buildcraftcore:fragile_fluid_shard"
PARTS = ("column", "conserve", "hand", "menu", "light", "persist", "compare", "surface", "gui", "stress")


class Game:
    """The task client: started, driven and stopped here."""

    def __init__(self, task, log):
        self.task, self.log = task, log
        self.dir = game_dir(task)
        self.hdb = Hdb(control_socket(task), trace=self.trace)
        self.process = None
        self.worlds = []
        self.output = None
        self.window = (1280, 720)
        self.scale = 2

    def trace(self, command, reply):
        self.log.write(f"{time.strftime('%H:%M:%S')} {command}\n    {json.dumps(reply, ensure_ascii=False)[:900]}\n")
        self.log.flush()

    def say(self, text):
        print(text, flush=True)
        self.log.write(f"## {text}\n")

    def raw(self, *words, timeout=120):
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
        options = self.dir / "options.txt"
        lines = options.read_text().splitlines() if options.exists() else []
        lines = [line for line in lines if not line.startswith("guiScale:")] + [f"guiScale:{self.scale}"]
        options.write_text("\n".join(lines) + "\n")
        self.output = open(EVIDENCE / "client.log", "a")
        self.process = subprocess.Popen(
            [str(ROOT / "scripts" / "run.sh"), self.task, "--no-pause"],
            stdout=self.output, stderr=subprocess.STDOUT, start_new_session=True,
            env=dict(os.environ, BC_WIDTH=str(self.window[0]), BC_HEIGHT=str(self.window[1]),
                     BC_CLIENT_CPUS=os.environ.get("BC_CLIENT_CPUS", "0-3,8-9")))
        (EVIDENCE / "client.pid").write_text(f"{self.process.pid}\n")
        self.hdb.ready(120)
        for key, value in (("tutorialStep", "none"), ("chatVisibility", "2"), ("enableVsync", "false"),
                           ("maxFps", "260"), ("inactivityFpsLimit", "minimized")):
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
        return self.raw("state", timeout=30)

    def player(self):
        return self.status()["player"]

    def in_world(self):
        return bool((self.raw("status", timeout=30).get("server") or {}).get("loaded", False))

    def wait(self, ticks):
        self.raw("wait", ticks, timeout=ticks / 20 + 90)

    def new_world(self, tag):
        if self.in_world():
            self.title()
        name = f"Wp14-{tag}-{os.getpid() % 100000}"
        self.raw("open", name, 0, "creative", timeout=120)
        self.hdb.loaded(300)
        self.worlds.append(name)
        self.command("gamerule doMobSpawning false")
        self.command("time set day")
        self.command("weather clear")
        self.command("gamerule doWeatherCycle false")
        self.command("gamerule doDaylightCycle false")
        self.raw("fill", -8, TOP - 1, -8, 24, TOP - 1, 16, "minecraft:stone", timeout=60)
        self.raw("fill", -8, TOP, -8, 24, TOP + 14, 16, "minecraft:air", timeout=60)
        self.stand(8, TOP, 12)
        return name

    def open_world(self, name):
        if self.in_world():
            self.title()
        self.raw("open", name, 0, "creative", timeout=120)
        self.hdb.loaded(300)
        self.wait(10)
        self.stand(8, TOP, 12)

    def stand(self, x, y, z):
        position = None
        for _ in range(5):
            self.command(f"tp @s {x + 0.5} {y} {z + 0.5}")
            self.wait(2)
            position = self.player()["position"]
            if abs(position[0] - x - 0.5) < 0.6 and abs(position[2] - z - 0.5) < 0.6 and abs(position[1] - y) < 1.6:
                return
            self.command(f"tp @s {x + 0.5} {y + 30} {z + 0.5}")
        raise SystemExit(f"could not stand the player at {x} {y} {z} (last position {position})")

    def look_at(self, point):
        eye = self.player()["eye"]
        dx, dy, dz = (point[axis] - eye[axis] for axis in range(3))
        yaw = math.degrees(math.atan2(-dx, dz))
        pitch = -math.degrees(math.atan2(dy, math.hypot(dx, dz)))
        self.raw("look", f"{yaw:.4f}", f"{pitch:.4f}", timeout=30)

    def aim(self, pos):
        """Look at the middle of a block and return the crosshair's view."""
        self.look_at([pos[axis] + 0.5 for axis in range(3)])
        self.wait(2)
        return (self.status().get("looking_at") or {}).get("block") or {}

    def block(self, pos):
        return self.raw("getblock", *pos, timeout=30)["block"]

    def set(self, pos, block):
        self.raw("setblock", *pos, block, timeout=30)
        self.wait(2)

    def give(self, item, count=1, select=True):
        self.raw("give", item, count, timeout=30)
        self.wait(4)
        if select:
            self.raw("select", item, timeout=30)
            self.wait(4)

    def place(self, pos, item):
        """Put an item down as the player's right click does, from the block beside it."""
        self.stand(pos[0] + 1, pos[1], pos[2])
        for attempt in range(4):
            try:
                self.raw("close", timeout=20)
            except SOCKET_ERRORS:
                pass
            self.look_at([pos[axis] + 0.5 for axis in range(3)])
            try:
                self.raw("place", *pos, "--item", item, timeout=30)
                return
            except ControlError:
                if attempt == 3:
                    raise
                self.wait(10)

    def shot(self, name):
        path = EVIDENCE / name
        path.unlink(missing_ok=True)
        self.raw("screenshot", path, timeout=60)
        deadline = time.monotonic() + 20
        while not path.exists():
            if time.monotonic() > deadline:
                raise SystemExit(f"no screenshot came for {name}")
            time.sleep(0.05)
        time.sleep(0.4)
        return path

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
            if world["folder"] in self.worlds or world["folder"].startswith("Wp14-"):
                try:
                    self.raw("world-delete", world["folder"], "--confirm", timeout=180)
                except SOCKET_ERRORS:
                    pass


class Checks:
    def __init__(self, game):
        self.game, self.results = game, []

    def that(self, name, ok, detail=""):
        self.results.append({"check": name, "ok": bool(ok), "detail": detail if isinstance(detail, dict) else str(detail)[:600]})
        self.game.say(f"{'PASS' if ok else 'FAIL'} {name}" + ("" if ok else f": {str(detail)[:400]}"))

    def aimed(self, name, pos):
        cross = self.game.aim(pos)
        self.that(name, cross.get("pos") == list(pos), f"crosshair={cross}")
        return cross.get("pos") == list(pos)

    def failed(self):
        return [result for result in self.results if not result["ok"]]


INFO = re.compile(
    r"local=(?P<local_fluid>.+?):(?P<local_amount>\d+)/(?P<local_cap>\d+) "
    r"column=(?P<column_fluid>.+?):(?P<column_amount>\d+)/(?P<column_cap>\d+) "
    r"members=(?P<members>\d+) joined_below=(?P<joined>\w+) signal=(?P<signal>\d+) light=(?P<light>\S+) owner=(?P<owner>.*)")


def info(game, pos):
    line = game.bc("tank", "info", *pos)
    match = INFO.fullmatch(line.removeprefix("bc tank info: "))
    if match is None:
        return {"line": line, "error": "not the expected answer"}
    return {
        "line": line,
        "local_fluid": None if match["local_fluid"] == "empty" else match["local_fluid"],
        "local_amount": int(match["local_amount"]),
        "local_cap": int(match["local_cap"]),
        "fluid": None if match["column_fluid"] == "empty" else match["column_fluid"],
        "amount": int(match["column_amount"]),
        "capacity": int(match["column_cap"]),
        "members": int(match["members"]),
        "joined": match["joined"] == "true",
        "signal": int(match["signal"]),
        "light": match["light"],
        "owner": match["owner"].strip('"'),
    }


def put(game, pos, fluid, amount):
    line = game.bc("fluid", "put", *pos, fluid, amount)
    match = re.search(r"put=(\d+)", line)
    return int(match[1]) if match else None


def take(game, pos, amount):
    line = game.bc("fluid", "take", *pos, amount)
    match = re.search(r"took=(\d+)", line)
    return int(match[1]) if match else None


def locals_of(game, positions):
    return [info(game, pos)["local_amount"] for pos in positions]


def column_total(game, positions):
    return info(game, positions[0])["amount"]


def column(game, checks):
    """One vertical column: both fill orders, the balance, incompatible fluids, dug and replaced."""
    game.new_world("column")
    bottom = (4, TOP, 4)
    tanks = [(4, TOP + index, 4) for index in range(5)]
    for pos in tanks:
        game.set(pos, TANK)
    game.wait(20)
    checks.that("five tanks form one ten-tank column's base", info(game, bottom)["members"] == 5,
                info(game, bottom))
    checks.that("only the floor tank is not joined below",
                [info(game, pos)["joined"] for pos in tanks] == [False, True, True, True, True],
                [info(game, pos)["joined"] for pos in tanks])

    # A liquid goes in from the bottom: each tank fills before the one above it.
    checks.that("the handler takes 50 000 mB", put(game, bottom, "oil", 50000) == 50000,
                info(game, bottom)["line"])
    game.wait(4)
    after_fill = locals_of(game, tanks)
    checks.that("a liquid fills bottom-up, each tank before the next",
                after_fill == [16000, 16000, 16000, 2000, 0], after_fill)
    checks.that("the column reports the sum it holds",
                info(game, bottom)["amount"] == 50000 and info(game, bottom)["capacity"] == 80000,
                info(game, bottom))

    # A liquid comes out from the top: the partial top tank empties first.
    checks.that("the handler gives 6 000 mB", take(game, tanks[4], 6000) == 6000, info(game, tanks[4])["line"])
    game.wait(4)
    after_take = locals_of(game, tanks)
    checks.that("a liquid drains top-down, the highest tank first",
                after_take == [16000, 16000, 12000, 0, 0], after_take)

    # A hole is compacted by the next balance pass. A tank placed on top runs `balanceTankFluids`.
    game.command(f"bc fluid set 4 {TOP} 4 oil 0")
    game.command(f"bc fluid set 4 {TOP + 1} 4 oil 8000")
    before_balance = locals_of(game, tanks[:4])
    game.set((4, TOP + 5, 4), TANK)
    game.wait(10)
    after_balance = locals_of(game, tanks)
    checks.that("the next balance pass compacts the column towards the floor",
                before_balance == [0, 8000, 12000, 0] and after_balance == [16000, 4000, 0, 0, 0],
                (before_balance, after_balance))
    checks.that("no millibucket was made or lost by the balance",
                sum(before_balance) == sum(after_balance), (sum(before_balance), sum(after_balance)))

    # A gas is the other way round both ways.
    checks.that("a full column drains to empty", take(game, tanks[4], 100000) == 20000,
                info(game, bottom)["line"])
    game.wait(4)
    checks.that("the handler takes 50 000 mB of gas", put(game, bottom, "fuel_gaseous", 50000) == 50000,
                info(game, bottom)["line"])
    game.wait(4)
    gas_fill = locals_of(game, tanks)
    checks.that("a gas fills top-down, each tank before the one below",
                gas_fill == [0, 0, 2000, 16000, 16000], gas_fill)
    checks.that("the handler gives 6 000 mB of gas", take(game, bottom, 6000) == 6000,
                info(game, bottom)["line"])
    game.wait(4)
    gas_take = locals_of(game, tanks)
    checks.that("a gas drains bottom-up, the lowest tank first",
                gas_take == [0, 0, 0, 12000, 16000], gas_take)

    # Two incompatible fluids, an empty tank between them: the column must not bridge them.
    split = [(9, TOP, 1), (9, TOP + 1, 1), (9, TOP + 2, 1)]
    for pos in split:
        game.set(pos, TANK)
    game.wait(10)
    game.command(f"bc fluid set 9 {TOP} 1 oil 1000")
    game.set((9, TOP + 1, 1), "minecraft:air")
    game.set((9, TOP + 1, 1), TANK)
    game.set((9, TOP + 2, 1), TANK)
    game.command(f"bc fluid set 9 {TOP + 2} 1 fuel_light 1000")
    game.wait(6)
    game.command(f"bc fluid put 9 {TOP} 1 oil 8000")
    game.wait(6)
    game.command(f"bc fluid put 9 {TOP + 2} 1 fuel_light 8000")
    game.wait(6)
    split_info = [info(game, pos) for pos in split]
    checks.that("an empty tank does not join two incompatible fluids",
                [entry["members"] for entry in split_info] == [1, 1, 1], split_info)
    checks.that("the oil stayed in the oil end and the fuel in the fuel end",
                split_info[0]["fluid"] == "buildcraftenergy:oil" and split_info[0]["local_amount"] == 9000
                and split_info[1]["local_amount"] == 0
                and split_info[2]["fluid"] == "buildcraftenergy:fuel_light" and split_info[2]["local_amount"] == 9000,
                split_info)
    checks.that("the two ends together hold exactly what was put in",
                sum(entry["local_amount"] for entry in split_info) == 18000, split_info)
    # The frames follow the fluids when a neighbour changes (`canJoinTankBelow`).
    for pos in split:
        game.set((10, pos[1], 1), "minecraft:stone")
    game.wait(6)
    checks.that("three tanks that share no column are drawn apart",
                [info(game, pos)["joined"] for pos in split] == [False, False, False],
                [info(game, pos)["joined"] for pos in split])
    take(game, split[2], 100000)
    for pos in split:
        game.set((10, pos[1], 1), "minecraft:air")
    game.wait(6)
    checks.that("with the fuel gone they are drawn as one column",
                [info(game, pos)["joined"] for pos in split] == [False, True, True],
                [info(game, pos)["joined"] for pos in split])

    # Dig out the middle tank of a fresh column: it splits, the block above loses `joined_below`,
    # and a placed tank brings the parts back together.
    dig = [(13, TOP, 0), (13, TOP + 1, 0), (13, TOP + 2, 0)]
    for pos in dig:
        game.set(pos, TANK)
    game.wait(10)
    game.command(f"bc fluid set 13 {TOP} 0 oil 3000")
    game.command(f"bc fluid set 13 {TOP + 1} 0 oil 3400")
    game.wait(6)
    game.stand(13, TOP, 2)
    game.command("gamemode survival")
    game.wait(4)
    checks.aimed("the crosshair is on the tank about to be dug out", dig[1])
    reply = game.raw("break", *dig[1], timeout=60)
    game.wait(10)
    drops = reply.get("drops") or {}
    checks.that("digging a tank drops the tank and its own 3 400 mB as shards",
                drops.get(TANK) == 1 and drops.get("buildcraftcore:fragile_fluid_shard") == 7, drops)
    (EVIDENCE / "column-break.json").write_text(json.dumps(reply, indent=2, ensure_ascii=False) + "\n")
    game.wait(6)
    checks.that("the column is split by the missing tank",
                info(game, dig[0])["members"] == 1 and info(game, dig[2])["members"] == 1,
                (info(game, dig[0]), info(game, dig[2])))
    checks.that("the tank above the hole no longer says it is joined below",
                not info(game, dig[2])["joined"], info(game, dig[2]))
    game.command("clear")
    game.wait(2)
    game.command("gamemode creative")
    game.wait(4)
    # `/setblock` runs the same `block_changed` path a player's placement does; the item's own
    # placement is checked separately in `persist`, on open ground.
    game.set(dig[1], TANK)
    game.wait(20)
    checks.that("a tank placed back in the hole rejoins the column",
                info(game, dig[1])["members"] == 3 and info(game, dig[2])["joined"],
                (info(game, dig[1]), info(game, dig[2])))
    checks.that("the rejoined column keeps the fluid that did not drop",
                sum(locals_of(game, dig)) == 3000, locals_of(game, dig))


def conserve(game, checks):
    """Every millibucket stays somewhere, through every path that can move fluid."""
    game.new_world("conserve")
    a = [(3, TOP + index, 3) for index in range(3)]
    b = [(10, TOP + index, 7) for index in range(2)]
    for pos in a + b:
        game.set(pos, TANK)
    game.wait(20)
    checks.that("the source column takes 30 000 mB",
                put(game, a[0], "oil", 30000) == 30000, info(game, a[0])["line"])
    game.wait(6)
    total_before = column_total(game, a)

    moved = game.command(f"bc fluid move {a[0][0]} {a[0][1]} {a[0][2]} north "
                         f"{b[0][0]} {b[0][1]} {b[0][2]} south 5000")[-1]
    game.wait(6)
    checks.that("a handler move carries exactly the amount asked", "moved=5000" in moved, moved)
    checks.that("the move keeps every millibucket",
                column_total(game, a) == 25000 and column_total(game, b) == 5000
                and column_total(game, a) + column_total(game, b) == total_before,
                (info(game, a[0]), info(game, b[0])))

    aborted = game.command(f"bc fluid abort {a[0][0]} {a[0][1]} {a[0][2]} north "
                           f"{b[0][0]} {b[0][1]} {b[0][2]} south 5000")[-1]
    game.wait(6)
    checks.that("an aborted transaction changes nothing at all",
                "kept=true" in aborted and column_total(game, a) == 25000 and column_total(game, b) == 5000,
                aborted)

    # A target with room for only 2 000 of the 5 000 asked.
    game.command(f"bc fluid set {b[0][0]} {b[0][1]} {b[0][2]} oil 16000")
    game.command(f"bc fluid set {b[1][0]} {b[1][1]} {b[1][2]} oil 14000")
    game.wait(4)
    full_ish = game.command(f"bc fluid move {a[0][0]} {a[0][1]} {a[0][2]} north "
                            f"{b[0][0]} {b[0][1]} {b[0][2]} south 5000")[-1]
    game.wait(6)
    checks.that("a target with 2 000 room takes exactly 2 000, not the whole ask",
                "moved=2000" in full_ish and column_total(game, a) == 23000
                and column_total(game, b) == 32000, (full_ish, info(game, a[0]), info(game, b[0])))
    checks.that("the partial move conserves the total",
                column_total(game, a) + column_total(game, b) == 55000, (info(game, a[0]), info(game, b[0])))

    # A full target takes nothing.
    checks.aimed("the crosshair is on the full target", b[1])
    refused = game.command(f"bc fluid move {a[0][0]} {a[0][1]} {a[0][2]} north "
                           f"{b[0][0]} {b[0][1]} {b[0][2]} south 4000")[-1]
    checks.that("a full target takes nothing and nothing is lost",
                "moved=0" in refused and column_total(game, a) == 23000 and column_total(game, b) == 32000,
                refused)

    # A target that takes only a part of each call (wp05's debug tank, 250 mB a call).
    part = (14, TOP, 2)
    game.set(part, "buildcraftlib:fluid_partial")
    game.command(f"bc fluid set {a[0][0]} {a[0][1]} {a[0][2]} oil 16000")
    game.wait(4)
    partial = game.command(f"bc fluid move {a[0][0]} {a[0][1]} {a[0][2]} north "
                           f"{part[0]} {part[1]} {part[2]} south 4000")[-1]
    partial_held = 0
    for word in game.bc("fluid", "contents", *part).split():
        if word.startswith("tank") and "=" in word:
            partial_held = int(word.rsplit(":", 1)[1].split("/")[0])
    checks.that("a target that takes 250 a call takes exactly 250, not the whole ask",
                "moved=250" in partial and partial_held == 250, (partial, partial_held))

    # The face handler: one logical slot, whose amount is the whole column.
    probe = game.bc("fluid", "probe", *a[0], "south")
    checks.that("a tank face answers one handler whose amount is the column's",
                "slots=1" in probe and probe.rstrip().endswith(f":{column_total(game, a)}"), probe)

    # A bucket: the tank's 1 000 mB becomes a full bucket, and back.
    game.command("gamemode survival")
    game.command("clear")
    game.wait(4)
    game.give("buildcraftenergy:oil_bucket", 1)
    take(game, a[0], 100000)
    game.wait(4)
    game.stand(a[0][0], TOP, a[0][2] + 2)
    checks.aimed("the crosshair is on the tank a bucket is used on", a[0])
    game.raw("interact", *a[0], "south", timeout=60)
    game.wait(10)
    held = (game.raw("inventory", timeout=30).get("held") or {}).get("item")
    checks.that("a full bucket gives the tank 1 000 mB and becomes an empty bucket",
                column_total(game, a) == 1000 and held == "minecraft:bucket", (info(game, a[0]), held))
    game.raw("interact", *a[0], "south", timeout=60)
    game.wait(10)
    held = (game.raw("inventory", timeout=30).get("held") or {}).get("item")
    checks.that("an empty bucket takes the 1 000 mB back and becomes a full bucket",
                column_total(game, a) == 0 and held == "buildcraftenergy:oil_bucket",
                (info(game, a[0]), held))

    # A broken tank drops its own fluid as shards: 3 400 mB is six 500s and one 400.
    broken = (5, TOP, 10)
    game.set(broken, TANK)
    game.wait(6)
    game.command(f"bc fluid set {broken[0]} {broken[1]} {broken[2]} oil 3400")
    game.wait(4)
    game.stand(broken[0], TOP, broken[2] + 4)
    checks.aimed("the crosshair is on the tank about to be broken", broken)
    reply = game.raw("break", *broken, timeout=60)
    game.wait(10)
    (EVIDENCE / "conserve-break.json").write_text(json.dumps(reply, indent=2, ensure_ascii=False) + "\n")
    ground = game.command("execute as @e[type=minecraft:item] run data get entity @s Item")
    shards = [line for line in ground if "buildcraftcore:fragile_fluid_shard" in line]
    amounts = [int(match[1]) for line in shards
               if (match := re.search(r"amount: (\d+)", line)) is not None]
    checks.that("a broken tank drops its fluid as 500 mB shards and a last remainder",
                sorted(amounts) == [400, 500, 500, 500, 500, 500, 500], amounts)
    checks.that("the shards carry exactly the tank's millibuckets",
                sum(amounts) == 3400, (amounts, reply.get("drops")))


def bags(game):
    inventory = game.raw("inventory", timeout=30)
    counts = {}
    for entry in inventory["hotbar"] + inventory["main"]:
        if entry.get("item"):
            counts[entry["item"]] = counts.get(entry["item"], 0) + entry["count"]
    return counts, (inventory.get("held") or {}).get("item")


def hand(game, checks):
    """Real right clicks: survival and creative buckets, a refused bucket, the menu, advancement."""
    game.new_world("hand")
    tank = (4, TOP, 4)
    game.set(tank, TANK)
    game.wait(10)

    fill = "buildcraftenergy:oil_bucket"
    empty = "minecraft:bucket"
    game.command("gamemode survival")
    game.command("clear")
    game.wait(4)
    game.give(fill, 1)
    game.stand(tank[0], TOP, tank[2] + 2)
    checks.aimed("the crosshair is on the tank a full bucket is used on", tank)
    before, _ = bags(game)
    game.raw("interact", *tank, "south", timeout=60)
    game.wait(10)
    after, held = bags(game)
    checks.that("in survival a full bucket fills the tank by 1 000 mB",
                column_total(game, [tank]) == 1000, info(game, tank))
    checks.that("in survival the full bucket becomes the empty one",
                held == empty and after.get(fill, 0) == before.get(fill, 0) - 1
                and after.get(empty, 0) == before.get(empty, 0) + 1,
                (before, after, held))
    awarded = game.bc("advancement")
    checks.that("storing fluid awards the fluid_storage advancement",
                "fluid_storage" in awarded, awarded)

    # The full bucket just became the empty one in hand: use that same stack.
    game.stand(tank[0], TOP, tank[2] + 2)
    checks.aimed("the crosshair is on the tank an empty bucket is used on", tank)
    before, _ = bags(game)
    game.raw("interact", *tank, "south", timeout=60)
    game.wait(10)
    after, held = bags(game)
    checks.that("in survival an empty bucket drains the tank by 1 000 mB",
                column_total(game, [tank]) == 0, info(game, tank))
    checks.that("in survival the empty bucket becomes the full one",
                held == fill and after.get(empty, 0) == before.get(empty, 0) - 1
                and after.get(fill, 0) == before.get(fill, 0) + 1,
                (before, after, held))

    # Creative: the held stack does not change, the other joins the inventory.
    game.command("gamemode creative")
    game.command("clear")
    game.wait(4)
    game.give(fill, 1)
    game.stand(tank[0], TOP, tank[2] + 2)
    checks.aimed("the crosshair is on the tank a creative bucket is used on", tank)
    before, _ = bags(game)
    game.raw("interact", *tank, "south", timeout=60)
    game.wait(10)
    after, held = bags(game)
    checks.that("in creative a full bucket fills the tank by 1 000 mB",
                column_total(game, [tank]) == 1000, info(game, tank))
    checks.that("in creative the held full bucket stays and an empty one joins the inventory",
                held == fill and after.get(empty, 0) == before.get(empty, 0) + 1,
                (before, after, held))
    game.command("clear")
    game.wait(4)
    game.give(empty, 1)
    game.stand(tank[0], TOP, tank[2] + 2)
    before, _ = bags(game)
    game.raw("interact", *tank, "south", timeout=60)
    game.wait(10)
    after, held = bags(game)
    checks.that("in creative an empty bucket drains the tank by 1 000 mB",
                column_total(game, [tank]) == 0, info(game, tank))
    checks.that("in creative the held empty bucket stays and a full one joins the inventory",
                held == empty and after.get(fill, 0) == before.get(fill, 0) + 1,
                (before, after, held))

    # A bucket of another fluid is refused: the tank keeps its oil and the bucket does not pour
    # its fluid into the world beside the tank.
    other = "buildcraftenergy:fuel_light_bucket"
    game.command(f"bc fluid set {tank[0]} {tank[1]} {tank[2]} oil 2000")
    game.wait(4)
    game.command("gamemode survival")
    game.give(other, 1)
    game.stand(tank[0], TOP, tank[2] + 2)
    checks.aimed("the crosshair is on the tank a refused bucket is used on", tank)
    before, hand_before = bags(game)
    game.raw("interact", *tank, "south", timeout=60)
    game.wait(10)
    after, hand_after = bags(game)
    around = [game.block((tank[0], tank[1] + 1, tank[2])), game.block((tank[0], tank[1], tank[2] + 1)),
              game.block((tank[0], tank[1], tank[2] - 1))]
    checks.that("a bucket of another fluid is refused by the tank",
                column_total(game, [tank]) == 2000, info(game, tank))
    checks.that("a refused bucket does not pour into the world",
                all("minecraft:air" in block for block in around)
                and hand_before == hand_after and before == after, (around, before, after))

    # An empty hand opens the menu; so does an ordinary item in hand.
    game.command("gamemode creative")
    game.command("clear")
    game.wait(4)
    game.stand(tank[0], TOP, tank[2] + 2)
    checks.aimed("the crosshair is on the tank an empty hand opens", tank)
    reply = game.raw("interact", *tank, "south", timeout=60)
    game.wait(20)
    screen = game.raw("screen", timeout=30)
    checks.that("an empty hand on the tank opens the tank menu",
                reply.get("screen") == "container" and screen.get("screen") == "container"
                and screen.get("title") == [{"bold": False, "color": None, "italic": False, "text": "Tank"}],
                (reply.get("screen"), screen.get("screen"), screen.get("title")))
    game.raw("close", timeout=30)
    game.wait(4)
    # A stick places no block, so the tank's own use opens the menu (BCCE's `onActivated`).
    game.give("minecraft:stick", 1)
    game.stand(tank[0], TOP, tank[2] + 2)
    checks.aimed("the crosshair is on the tank a stick is used on", tank)
    game.raw("interact", *tank, "south", timeout=60)
    game.wait(20)
    checks.that("an ordinary item on the tank opens the menu too",
                game.raw("screen", timeout=30).get("screen") == "container",
                game.raw("screen", timeout=30).get("screen"))
    checks.that("the open menu shows the inventory as it is", bags(game)[0] == {"minecraft:stick": 1}, bags(game)[0])
    game.raw("close", timeout=30)
    game.wait(4)
    # So does a tank in hand, and it is not placed; with sneak held it is (`persist`).
    game.command("clear")
    game.command("gamemode survival")
    game.wait(4)
    game.give(TANK, 2)
    game.stand(tank[0], TOP, tank[2] + 2)
    checks.aimed("the crosshair is on the tank a tank is used on", tank)
    game.raw("interact", *tank, "south", timeout=60)
    game.wait(20)
    counts, _ = bags(game)
    checks.that("a tank in hand opens the menu and is not placed",
                game.raw("screen", timeout=30).get("screen") == "container" and counts.get(TANK) == 2
                and "minecraft:air" in game.block((tank[0], tank[1], tank[2] + 1)),
                (game.raw("screen", timeout=30).get("screen"), counts, game.block((tank[0], tank[1], tank[2] + 1))))
    game.raw("close", timeout=30)


def slot_of(game, item):
    inventory = game.raw("inventory", timeout=30)
    for entry in inventory["hotbar"] + inventory["main"]:
        if entry.get("item") == item:
            return entry["slot"]
    raise SystemExit(f"{item} is not in the inventory: {inventory.get('counts')}")


def menu(game, checks):
    """`Tank.onGuiClicked` and `ContainerTank.quickMoveStack`."""
    game.new_world("menu")
    tank = (4, TOP, 4)
    oil, empty, fuel = "buildcraftenergy:oil_bucket", "minecraft:bucket", "buildcraftenergy:fuel_light_bucket"
    game.set(tank, TANK)
    game.wait(10)

    def fresh(mode, amount, *items):
        # No answer comes when the mode is already this one.
        game.raw("command", f"gamemode {mode}", timeout=30)
        game.command("clear")
        game.command(f"bc fluid take {tank[0]} {tank[1]} {tank[2]} 100000")
        if amount:
            put(game, tank, "oil", amount)
        for item, count in items:
            game.give(item, count, select=False)
        game.wait(4)
        game.stand(tank[0], TOP, tank[2] + 2)
        game.raw("interact", *tank, "south", timeout=60)
        game.wait(20)

    def held():
        carried = game.raw("menu", timeout=30)["carried"]
        return (carried["item"], carried["count"]) if carried else None

    def state():
        return column_total(game, [tank]), held(), bags(game)[0]

    def gauge():
        game.raw("click-at", 320, 139, timeout=30)
        game.wait(8)

    def pick(item):
        game.raw("click-slot", slot_of(game, item), timeout=30)
        game.wait(4)

    def shift(item):
        game.raw("click-slot", slot_of(game, item), "shift", timeout=30)
        game.wait(8)

    def done():
        game.raw("close", timeout=30)
        game.wait(4)

    # The menu opens on an ordinary slot, so the click that opens it moves nothing.
    stone = ("minecraft:stone", 1)
    fresh("survival", 0, stone, (oil, 1))
    pick(oil)
    gauge()
    got = state()
    checks.that("the gauge takes a full bucket and leaves the empty one on the cursor",
                got[0] == 1000 and got[1] == (empty, 1), got)
    gauge()
    got = state()
    checks.that("the gauge fills the empty bucket on the cursor", got[0] == 0 and got[1] == (oil, 1), got)
    done()

    fresh("survival", 5000, stone, (empty, 3))
    pick(empty)
    gauge()
    got = state()
    checks.that("one of three buckets is filled and goes to the inventory",
                got[0] == 4000 and got[1] == (empty, 2) and got[2].get(oil) == 1, got)
    done()

    fresh("survival", 2000, stone, (fuel, 1))
    pick(fuel)
    gauge()
    got = state()
    checks.that("the gauge refuses another fluid", got[0] == 2000 and got[1] == (fuel, 1), got)
    done()

    fresh("creative", 1000, stone, (oil, 1), (empty, 1))
    pick(oil)
    gauge()
    got = state()
    checks.that("in creative a full bucket fills the tank and stays", got[0] == 2000 and got[1] == (oil, 1), got)
    done()
    fresh("creative", 2000, stone, (empty, 1))
    pick(empty)
    gauge()
    got = state()
    checks.that("in creative the gauge does not drain the tank", got[0] == 2000 and got[1] == (empty, 1), got)
    done()

    fresh("survival", 0, stone, (oil, 1))
    shift(oil)
    got = state()
    checks.that("a shift-clicked full bucket empties into the tank, in its slot",
                got[0] == 1000 and got[2].get(empty) == 1 and oil not in got[2], got)
    shift(empty)
    got = state()
    checks.that("a shift-clicked empty bucket is filled from the tank",
                got[0] == 0 and got[2].get(oil) == 1 and empty not in got[2], got)
    shift("minecraft:stone")
    got = state()
    checks.that("a shift-clicked stone stays", got[2].get("minecraft:stone") == 1, got)
    done()
    fresh("survival", 3000, stone, (empty, 2))
    shift(empty)
    got = state()
    checks.that("a shift-clicked stack of buckets fills one a click",
                got[0] == 2000 and got[2].get(empty) == 1 and got[2].get(oil) == 1, got)
    done()

    # Shards: 500 mB each, used up by the tank, and only as much as there is room for.
    shard = SHARD + "[minecraft:custom_data={fluid:{id:\"buildcraftenergy:oil\",amount:500}}]"
    fresh("survival", 1000, stone)
    game.command(f"give @s {shard}")
    game.wait(6)
    shift(SHARD)
    got = state()
    checks.that("a shift-clicked shard goes into the tank whole and its slot is empty",
                got[0] == 1500 and SHARD not in got[2] and got[2].get("minecraft:stone") == 1, got)
    game.command(f"give @s {shard}")
    game.wait(6)
    pick(SHARD)
    gauge()
    got = state()
    checks.that("the gauge uses up a shard on the cursor", got[0] == 2000 and got[1] is None, got)
    done()
    fresh("survival", 15800, stone)
    game.command(f"give @s {shard}")
    game.wait(6)
    shift(SHARD)
    got = state()
    left = " ".join(game.command("data get entity @s Inventory"))
    checks.that("a shard keeps what the tank has no room for",
                got[0] == 16000 and got[2].get(SHARD) == 1 and "amount: 300" in left, (got, left))
    done()


def light(game, checks):
    """`BlockTank.getLightEmission`: the tank gives off its fluid's light."""
    game.new_world("light")
    tank = (4, TOP, 4)
    game.set(tank, TANK)
    game.command("time set midnight")
    game.wait(20)

    def beside():
        reply = game.raw("light", tank[0], tank[1], tank[2] + 1, tank[0], tank[1], tank[2] + 1, timeout=30)
        return reply

    def block_light():
        found = re.search(r'"block": "([0-9a-f])"', json.dumps(beside()))
        return int(found[1], 16) if found else beside()

    game.stand(4, TOP, 12)
    game.look_at([4.5, TOP + 0.5, 4.5])
    game.wait(10)

    def ground(name):
        shot = picture(game.shot(name)).crop((400, 420, 880, 520)).convert("L")
        return sum(shot.getdata()) / (shot.width * shot.height)

    dark, dark_ground = block_light(), ground("light-empty.png")
    checks.that("an empty tank gives no light", dark == 0, dark)
    game.command(f"bc fluid set {tank[0]} {tank[1]} {tank[2]} water 8000")
    game.wait(20)
    checks.that("water gives no light", block_light() == 0, block_light())
    game.command(f"bc fluid take {tank[0]} {tank[1]} {tank[2]} 100000")
    put(game, tank, "lava", 1000)
    game.wait(40)
    lit, lit_ground = block_light(), ground("light-lava.png")
    checks.that("a tank of lava lights the cell beside it to 14", lit == 14, (lit, info(game, tank)["light"]))
    checks.that("the client draws the ground round it lit", lit_ground > dark_ground + 15, (dark_ground, lit_ground))
    game.command(f"bc fluid take {tank[0]} {tank[1]} {tank[2]} 100000")
    game.wait(40)
    out, out_ground = block_light(), ground("light-out.png")
    checks.that("the light goes with the lava", out == 0 and abs(out_ground - dark_ground) < 8, (out, dark_ground, out_ground))
    put(game, tank, "lava", 1000)
    game.wait(10)
    game.set(tank, "minecraft:air")
    game.wait(20)
    checks.that("the light goes with the tank", block_light() == 0, block_light())


def persist(game, checks):
    """The contents and owner survive a new client process."""
    name = game.new_world("persist")
    tanks = [(4, TOP + index, 4) for index in range(3)]
    game.command("clear")
    game.wait(4)
    game.give(TANK, 1)
    game.place(tanks[0], TANK)
    # A second tank goes on the first with sneak held; without it the click opens the menu.
    game.raw("key", "shift", "down", timeout=20)
    game.wait(4)
    game.place(tanks[1], TANK)
    game.raw("key", "shift", "up", timeout=20)
    game.wait(4)
    checks.that("a tank placed on another stacks and joins it", info(game, tanks[1])["joined"],
                info(game, tanks[1]))
    # The rest of the column is laid out directly; their contents and the column's truth are
    # what this part saves and reloads.
    game.set(tanks[2], TANK)
    game.wait(20)
    owner = info(game, tanks[0])["owner"]
    checks.that("the player-placed tank records an owner", bool(owner), info(game, tanks[0]))
    checks.that("the player-placed column takes 40 000 mB",
                put(game, tanks[0], "oil", 40000) == 40000, info(game, tanks[0])["line"])
    game.wait(10)
    before = [info(game, tanks[0]), locals_of(game, tanks)]
    game.title()
    game.quit()
    game.start()
    game.open_world(name)
    game.wait(20)
    after = [info(game, tanks[0]), locals_of(game, tanks)]
    checks.that("after a new process opens the world the column holds the same amount",
                after[0]["amount"] == before[0]["amount"], (before, after))
    checks.that("after a new process the same fluid is in the same tanks",
                after[1] == before[1] and after[0]["fluid"] == before[0]["fluid"], (before, after))
    checks.that("the owner survives too", after[0]["owner"] == owner, (owner, after[0]["owner"]))


def compare(game, checks):
    """The comparator level at every band, and a real comparator block beside the tank."""
    game.new_world("compare")
    tank = (4, TOP, 4)
    game.set(tank, TANK)
    game.set((4, TOP, 5), "minecraft:comparator[facing=north]")
    game.wait(10)
    rounds = []
    for amount, want in ((0, 0), (1, 1), (1142, 1), (1143, 2), (4000, 4),
                         (8000, 8), (12000, 11), (16000, 15)):
        game.command(f"bc fluid take {tank[0]} {tank[1]} {tank[2]} 100000")
        game.wait(2)
        if amount:
            put(game, tank, "water", amount)
        game.wait(6)
        data = game.command(f"data get block 4 {TOP} 5")[-1]
        match = re.search(r"OutputSignal: (\d+)", data)
        signal = info(game, tank)["signal"]
        comparator = int(match[1]) if match else None
        rounds.append({"amount": amount, "want": want, "signal": signal, "comparator": comparator})
        checks.that(f"the comparator signal at {amount} mB is {want}", signal == want, signal)
        checks.that(f"a real comparator beside the tank reads {want} at {amount} mB",
                    comparator == want, (comparator, data))
    (EVIDENCE / "compare-rounds.json").write_text(json.dumps(rounds, indent=2, ensure_ascii=False) + "\n")


def picture(path):
    return Image.open(path).convert("RGB")


def fluid_row_list(shot, empty, box):
    fluid, plain = picture(shot), picture(empty)
    rows = []
    for y in range(box[1], box[3]):
        differs = 0
        for x in range(box[0], box[2]):
            a, b = fluid.getpixel((x, y)), plain.getpixel((x, y))
            if max(abs(a[i] - b[i]) for i in range(3)) > 24:
                differs += 1
        if differs > 3:
            rows.append(y)
    return rows


def fluid_rows(shot, empty, box):
    rows = fluid_row_list(shot, empty, box)
    return (rows[0], rows[-1]) if rows else None


def surface(game, checks):
    """The drawn world: heights, a surface across a boundary, half alpha, and a gas."""
    game.new_world("surface")
    tanks = [(4, TOP + index, 4) for index in range(4)]
    for pos in tanks:
        game.set(pos, TANK)
    game.wait(20)
    # A stone wall behind the open frame, and a fixed camera.
    game.raw("fill", 0, TOP, 0, 8, TOP + 10, 1, "minecraft:stone", timeout=60)
    game.raw("fill", 0, TOP, 2, 8, TOP + 10, 2, "minecraft:stone", timeout=60)
    game.wait(4)
    game.stand(4, TOP, 10)
    game.look_at([4.5, TOP + 2.0, 4.5])
    game.wait(20)
    try:
        game.raw("key", "f1", "tap", timeout=20)
    except SOCKET_ERRORS:
        pass
    game.wait(6)
    box = (560, 120, 720, 560)

    game.command(f"bc fluid take {tanks[0][0]} {tanks[0][1]} {tanks[0][2]} 100000")
    game.wait(10)
    empty = game.shot("surface-empty.png")

    # Half full: the fluid stands on the floor of the bottom tank.
    put(game, tanks[0], "water", 8000)
    game.wait(30)
    half = game.shot("surface-half.png")
    rows = fluid_rows(half, empty, box)
    checks.that("the half-full tank draws a surface in its lower half",
                rows is not None and rows[1] > (box[1] + box[3]) // 2, rows)

    # Across a tank boundary: 40 000 mB fill two tanks and half of the third. The pixels on both
    # sides of the first boundary are water, and the top of the third tank is not.
    take(game, tanks[3], 100000)
    game.wait(4)
    put(game, tanks[0], "water", 40000)
    game.wait(40)
    across = game.shot("surface-across.png")
    rows = fluid_rows(across, empty, box)
    row_list = fluid_row_list(across, empty, box)
    gaps = [later - earlier for earlier, later in zip(row_list, row_list[1:])]
    checks.that("the surface is continuous across a tank boundary",
                rows is not None and rows[1] - rows[0] > 150 and max(gaps, default=0) <= 3,
                (rows, max(gaps, default=0)))
    checks.that("the water stands above the lowest tank's ceiling and stops in the third",
                rows is not None and rows[1] > (box[1] + box[3]) // 2 and rows[0] < (box[1] + box[3]) // 2,
                rows)
    across_picture, empty_picture = picture(across), picture(empty)
    # Ten pixels left of the box's centre: the centre column carries the gauge's bright markings.
    middle_point = ((box[0] + box[2]) // 2 - 5, (rows[0] + rows[1]) // 2)
    above_point = ((box[0] + box[2]) // 2 - 5, rows[0] - 10)
    middle_delta = max(abs(across_picture.getpixel(middle_point)[i] - empty_picture.getpixel(middle_point)[i])
                       for i in range(3))
    above_delta = max(abs(across_picture.getpixel(above_point)[i] - empty_picture.getpixel(above_point)[i])
                      for i in range(3))
    checks.that("the fixed pixel in the middle of the column is water and the one above its surface is not",
                middle_delta > 24 and above_delta < 24, (middle_point, middle_delta, above_point, above_delta))

    # Half alpha: the same water from the half-alpha sprite is pulled towards the wall.
    game.raw("command", "bc fluid alpha half", timeout=30)
    game.wait(30)
    ghost = game.shot("surface-across-half.png")
    game.raw("command", "bc fluid alpha full", timeout=30)
    game.wait(30)
    rows = fluid_rows(across, empty, box)
    plain, blended = picture(across), picture(ghost)
    band = ((box[0] + box[2]) // 2, (box[1] + box[3]) // 2)
    a, b = plain.getpixel(band), blended.getpixel(band)
    checks.that("half alpha really blends the water with what is behind it",
                max(abs(a[i] - b[i]) for i in range(3)) > 20, (a, b))

    # A gas hangs from the ceiling of the top tank.
    take(game, tanks[3], 100000)
    game.wait(4)
    put(game, tanks[0], "fuel_gaseous", 40000)
    game.wait(40)
    gas = game.shot("surface-gas.png")
    gas_rows = fluid_rows(gas, empty, box)
    checks.that("a gas is drawn from the top of the column, not the floor",
                gas_rows is not None and gas_rows[0] < (box[1] + box[3]) // 2, gas_rows)

    # Fixed pixels, as the requirement says: sample the drawn fluid at a point in the bottom tank
    # and at a point above the third tank's fluid, and compare with the empty reference.
    half = picture(EVIDENCE / "surface-half.png")
    plain = picture(empty)
    bottom_point = ((box[0] + box[2]) // 2, box[3] - 30)
    top_point = ((box[0] + box[2]) // 2, box[1] + 30)
    bottom_delta = max(abs(half.getpixel(bottom_point)[i] - plain.getpixel(bottom_point)[i]) for i in range(3))
    top_delta = max(abs(half.getpixel(top_point)[i] - plain.getpixel(top_point)[i]) for i in range(3))
    checks.that("at the fixed floor pixel the half-full tank's water is drawn",
                bottom_delta > 24, (bottom_point, bottom_delta))
    checks.that("at the fixed top pixel, above the water, nothing is drawn",
                top_delta < 24, (top_point, top_delta))


def ui_compare(tag, baseline, horizon):
    metrics = EVIDENCE / f"{tag}.json"
    command = [sys.executable, str(ROOT / "tools" / "ui-compare"), str(baseline), str(horizon),
               str(EVIDENCE / f"{tag}-compare.png"), "--baseline-screen", str(BCCE),
               "--current-body", "232", "89", "176", "181",
               "--extents", "24", "5", "24", "0", "--metrics", str(metrics)]
    subprocess.run(command, check=True, stdout=subprocess.DEVNULL)
    return json.loads(metrics.read_text())["rects"][0]


def gui(game, checks):
    """The panel against the BCCE baseline, its gauge tooltip, help and owner ledgers."""
    game.new_world("gui")
    tank = (4, TOP, 4)
    game.set(tank, TANK)
    game.wait(20)
    game.command("clear")
    game.wait(4)
    game.stand(tank[0], TOP, tank[2] + 2)
    checks.aimed("the crosshair is on the tank whose menu is opened", tank)
    game.raw("interact", *tank, "south", timeout=60)
    game.wait(40)
    empty = game.shot("gui-empty.png")
    rect = ui_compare("gui-empty", BCCE / "empty-window.png", empty)
    checks.that(f"the empty tank panel matches the baseline ({rect['pixel_match']:.4f})",
                rect["pixel_match"] >= 0.97, rect)

    # The gauge tooltip: the game's cursor over the gauge; the tooltip appears above it.
    game.wait(10)
    plain = game.shot("gui-empty-nohover.png")
    # `scroll-at` moves the game's own cursor over the gauge without clicking it (wp05's
    # `gui` test does the same); an xdotool pointer move was measured to lose the hover when
    # another window took focus.
    for steps in (1, -1):
        game.raw("scroll-at", 320, 139, steps, timeout=30)
        game.wait(15)
    game.wait(20)
    tipped = game.shot("gui-empty-tooltip.png")
    # The tooltip is drawn above the pointer (the measured box is x 656..961, y 246..277).
    region = (620, 210, 1000, 300)
    changed = picture(tipped).crop(region).tobytes() != picture(plain).crop(region).tobytes()
    checks.that("the gauge answers a hover with a tooltip", changed, region)

    # Both ledgers: the purple help tab on the left, the owner tab on the right.
    game.raw("click-at", 221, 104, timeout=30)
    game.wait(30)
    helped = game.shot("gui-help.png")
    purple = sum(1 for pixel in picture(helped).crop((360, 160, 464, 600)).getdata()
                 if pixel[0] > 105 and pixel[2] > 170 and pixel[2] > pixel[1] + 40)
    checks.that("the help ledger opens with its purple panel", purple > 500, purple)
    game.raw("click-at", 221, 104, timeout=30)
    game.wait(20)
    game.raw("click-at", 419, 104, timeout=30)
    game.wait(30)
    owned = game.shot("gui-owner.png")
    light = sum(1 for pixel in picture(owned).crop((900, 160, 1000, 600)).getdata()
                if 130 < pixel[0] < 180 and 150 < pixel[1] < 200 and 170 < pixel[2] < 225)
    checks.that("the owner ledger opens with its light panel", light > 500, light)

    # With water: the same 4 000 mB as the baseline's active window.
    game.command(f"bc fluid set {tank[0]} {tank[1]} {tank[2]} water 4000")
    game.wait(20)
    active = game.shot("gui-active.png")
    rect = ui_compare("gui-active", BCCE / "active-window.png", active)
    checks.that(f"the tank panel with 4 000 mB matches the baseline ({rect['pixel_match']:.4f})",
                rect["pixel_match"] >= 0.97, rect)
    game.raw("close", timeout=30)


def stats(game):
    line = game.bc("stats")
    return {key: float(value) for key, value in re.findall(r"(\w+)=([\d.]+)", line.rsplit("|", 1)[-1])}


def profile(game, ticks):
    game.bc("perf", ticks)
    game.wait(ticks + 10)
    return game.bc("perf")


def hook_mean_us(line, name):
    match = re.search(rf"{name} calls=(\d+) total_ms=([\d.]+)", line)
    if match is None or int(match[1]) == 0:
        return None, None
    return int(match[1]), float(match[2]) / int(match[1]) * 1000.0


def stress(game, checks):
    """100 tanks: the server tick, the level callback, and the same world idle."""
    game.new_world("stress")
    for column in range(10):
        x = column * 2
        game.raw("fill", x, TOP, 6, x, TOP + 9, 6, TANK, timeout=60)
    game.wait(40)
    bottoms = [(column * 2, TOP, 6) for column in range(10)]
    checks.that("ten ten-tank columns exist", all(info(game, pos)["members"] == 10 for pos in bottoms),
                [info(game, pos)["members"] for pos in bottoms])
    game.wait(200)

    # Idle: the same 100 block entities, nothing moving.
    idle_profile = profile(game, 200)
    idle_stats = [stats(game) for _ in range(4)]
    idle_calls, idle_us = hook_mean_us(idle_profile, "level_tick_post")
    idle_mspt = sum(clock["mspt"] for clock in idle_stats) / len(idle_stats)

    # Moving: ten columns each take or give 2 000 mB a tick through the fluid capability.
    checks.that("the 100-tank stress starts",
                "stress started columns=10 ticks=400" in game.bc("tank", "stress", 0, TOP, 6, 10, 400),
                game.bc("tank", "stress"))
    busy_profile = profile(game, 420)
    report = game.bc("tank", "stress")
    busy_stats = [stats(game) for _ in range(4)]
    busy_calls, busy_us = hook_mean_us(busy_profile, "level_tick_post")
    busy_mspt = sum(clock["mspt"] for clock in busy_stats) / len(busy_stats)
    worst = max(clock["tick_max_ms"] for clock in busy_stats)
    moved_in = int(re.search(r"moved_in=(\d+)", report)[1]) if "moved_in=" in report else 0
    moved_out = int(re.search(r"moved_out=(\d+)", report)[1]) if "moved_out=" in report else 0
    final = sum(column_total(game, [pos]) for pos in bottoms)
    game.shot("stress-100.png")
    (EVIDENCE / "stress.json").write_text(json.dumps({
        "idle": {"profile": idle_profile, "stats": idle_stats, "mean_us": idle_us, "mspt": idle_mspt},
        "busy": {"profile": busy_profile, "stats": busy_stats, "mean_us": busy_us, "mspt": busy_mspt,
                 "worst_ms": worst, "report": report, "moved_in": moved_in, "moved_out": moved_out,
                 "final": final, "load": " ".join(f"{value:.2f}" for value in os.getloadavg())},
    }, indent=2, ensure_ascii=False) + "\n")
    checks.that("the stress moved fluid in and out", moved_in > 0 and moved_out > 0, report)
    checks.that("the stress conserved every millibucket",
                final == moved_in - moved_out, (final, moved_in, moved_out))
    checks.that("100 tanks moving keep the server under the 50 ms stop threshold",
                worst < 50.0 and busy_mspt < 15.0, (busy_mspt, worst, busy_stats))
    checks.that(f"the idle level tick is near zero next to the busy one ({idle_us or 0:.1f} us vs "
                f"{busy_us or 0:.1f} us)", idle_us is not None and busy_us is not None
                and idle_us < 200.0 and idle_us < busy_us * 0.1, (idle_us, busy_us))
    checks.that("the idle world's server tick stays under 10 ms", idle_mspt < 10.0, idle_mspt)


PARTS_RUN = {
    "column": column, "conserve": conserve, "hand": hand, "menu": menu, "light": light, "persist": persist,
    "compare": compare, "surface": surface, "gui": gui, "stress": stress,
}


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--task", default="wp14")
    parser.add_argument("--only", default=",".join(PARTS))
    args = parser.parse_args()
    only = tuple(word.strip() for word in args.only.split(",") if word.strip())
    for word in only:
        if word not in PARTS_RUN:
            raise SystemExit(f"no part {word!r}; the parts are {', '.join(PARTS)}")
    EVIDENCE.mkdir(parents=True, exist_ok=True)
    log = open(EVIDENCE / "run.log", "a")
    game = Game(args.task, log)
    checks = Checks(game)
    started = time.monotonic()
    try:
        game.start()
        for word in only:
            game.say(f"== {word}")
            try:
                PARTS_RUN[word](game, checks)
            except (SystemExit, *SOCKET_ERRORS) as error:
                checks.that(f"{word} ran to the end", False, error)
    finally:
        try:
            game.delete_worlds()
        except (SystemExit, *SOCKET_ERRORS):
            pass
        game.quit()
        log.close()
    failed = checks.failed()
    total = len(checks.results)
    print(f"\n{total - len(failed)}/{total} checks passed in {time.monotonic() - started:.0f}s")
    (EVIDENCE / "results.json").write_text(json.dumps(checks.results, indent=2, ensure_ascii=False) + "\n")
    if failed:
        print("FAILED:", ", ".join(result["check"] for result in failed))
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
