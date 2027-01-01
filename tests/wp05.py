#!/usr/bin/env python3
"""Work package 05 (the fluid commons) in a real client, driven over the control socket.

  conserve  fluid is never lost or made: a move between two tanks, the three boundary cases
            (a destination that takes less than it says, a source that runs dry mid-move, an
            aborted transaction), a machine own handler, and the face rules
  persist   what a tank held is still there after the world is saved, left and entered again
  block     a fluid block: placed, it flows into its neighbour; a bucket takes it back up
  surface   the fluid surface at two heights for water, oil, fuel and a gas, each at full and
            at half alpha: the drawn surface sits at the share of the tank the fluid holds,
            liquids on the floor and the gas under the ceiling, and half alpha really blends
  item      a broken tank drops its fluid rather than nothing

  tests/wp05.py [--task wp05] [--only conserve,persist,block,surface,item]

The package is built first (./scripts/build.sh wp05). Every part gets a new world with a stone
platform at y=64; the worlds are deleted at the end. Screenshots, the measured heights and every
command with its reply go to evidence/wp05/. The exit code is 1 when a check fails. The client is
started here and stopped by its own pid, never by name.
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

from PIL import Image

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
from hdb import ControlError, Hdb, control_socket, game_dir  # noqa: E402

EVIDENCE = ROOT / "evidence" / "wp05"
BCCE_TANK = ROOT.parent / "ui-baseline" / "bcce" / "tank"
TANK = "buildcraftlib:fluid_tank"
# `FluidType.BUCKET_VOLUME`: what one full bucket drop carries.
BUCKET = 1000
PORT = "buildcraftlib:fluid_port"
PARTIAL = "buildcraftlib:fluid_partial"
TOTAL = "buildcraftlib:fluid_totalcap"
PARTIAL_STEP = 250
TOP = 64
SOCKET_ERRORS = (ControlError, OSError, ValueError)
PARTS = ("conserve", "persist", "block", "surface", "item", "animate", "tooltip", "gui")
# The two amounts a surface is measured at.
LOW, HIGH = 4000, 12000
# The fluids the surface part measures: two BCCE liquids, water, and a BCCE gas.
SURFACE_FLUIDS = (("water", "minecraft:water"), ("oil", "buildcraftenergy:oil"),
                  ("fuel_light", "buildcraftenergy:fuel_light"),
                  ("fuel_gaseous", "buildcraftenergy:fuel_gaseous"))
# The window the tank's fluid box fills in a shot, and the rows a surface can be in. Inside the
# frame's posts and ceiling ring, so neither is ever counted as fluid.
BOX = (452, 240, 508, 322)


class Game:
    """The task client: started, driven and stopped here."""

    def __init__(self, task, log):
        self.task, self.log = task, log
        self.dir = game_dir(task)
        self.hdb = Hdb(control_socket(task), trace=self.trace)
        self.process = None
        self.worlds = []
        self.output = None

    def trace(self, command, reply):
        self.log.write(f"{time.strftime('%H:%M:%S')} {command}\n    {json.dumps(reply, ensure_ascii=False)[:900]}\n")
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
            stdout=self.output, stderr=subprocess.STDOUT,
            env=dict(os.environ, BC_WIDTH="960", BC_HEIGHT="540"), start_new_session=True)
        (EVIDENCE / "client.pid").write_text(f"{self.process.pid}\n")
        self.hdb.ready(90)
        for key, value in (("tutorialStep", "none"), ("enableVsync", "false"), ("maxFps", "260"), ("lang", "en_us")):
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
            self.raw("quit", timeout=30)
        except SOCKET_ERRORS:
            pass
        self.wait_gone(40)
        self.stop()

    def stop(self):
        if self.running():
            os.kill(self.process.pid, signal.SIGTERM)
            self.wait_gone(15)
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
        self.raw("wait", ticks, timeout=ticks / 20 + 60)

    def new_world(self, tag):
        if self.in_world():
            self.title()
        name = f"Wp05-{tag}-{os.getpid() % 100000}"
        self.raw("open", name, 0, "creative", timeout=120)
        self.hdb.loaded(300)
        self.worlds.append(name)
        self.command("gamerule doMobSpawning false")
        self.command("time set day")
        # A fixed sky: drifting clouds would move the pixels behind the tank's open frame.
        self.command("weather clear")
        self.command("gamerule doWeatherCycle false")
        self.command("gamerule doDaylightCycle false")
        self.raw("fill", -4, TOP - 1, -4, 12, TOP - 1, 12, "minecraft:stone", timeout=60)
        self.raw("fill", -4, TOP, -4, 12, TOP + 10, 12, "minecraft:air", timeout=60)
        self.stand(4, TOP, 4)
        return name

    def open_world(self, name):
        if self.in_world():
            self.title()
        self.raw("open", name, 0, "creative", timeout=120)
        self.hdb.loaded(300)
        self.wait(10)

    def stand(self, x, y, z):
        position = None
        for _ in range(5):
            # The vanilla command teleports in survival too; the control socket's own `tp` refuses
            # a spot behind a block once the player is in survival (measured writing this test).
            self.command(f"tp @s {x + 0.5} {y} {z + 0.5}")
            self.wait(2)
            position = self.status()["player"]["position"]
            if abs(position[0] - x - 0.5) < 0.6 and abs(position[2] - z - 0.5) < 0.6 and abs(position[1] - y) < 1.6:
                return
            self.command(f"tp @s {x + 0.5} {y + 30} {z + 0.5}")
        raise SystemExit(f"could not stand the player at {x} {y} {z} (last position {position})")

    def look(self, yaw, pitch):
        self.raw("look", yaw, pitch, timeout=30)

    def put(self, pos, block):
        self.raw("setblock", *pos, block, timeout=30)
        self.wait(2)

    def block_at(self, pos):
        return self.raw("getblock", *pos, timeout=30)["block"]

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

    def contents(self, pos):
        """What the machine at pos holds: [(fluid, amount, capacity)], and what was told."""
        line = self.command(f"bc fluid contents {pos[0]} {pos[1]} {pos[2]}")[-1]
        told = None
        tanks = []
        for word in line.split():
            if word.startswith("told="):
                told = word[5:]
            elif "tank" in word and "=" in word:
                value = word.split("=", 1)[1]
                head, tail = value.rsplit(":", 1)
                amount, capacity = tail.split("/")
                tanks.append((head, int(amount), int(capacity)))
        return tanks, told

    def amount(self, pos, index=0):
        return self.contents(pos)[0][index][1]

    def title(self):
        if not self.in_world():
            return
        try:
            self.raw("close", timeout=20)
            self.raw("pause", timeout=20)
            try:
                self.raw("click-button", "Save and Quit to Title", timeout=180)
            except SOCKET_ERRORS:
                # A client left in Chinese names the button differently.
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
            if world["folder"] in self.worlds or world["folder"].startswith("Wp05-"):
                try:
                    self.raw("world-delete", world["folder"], "--confirm", timeout=180)
                except SOCKET_ERRORS:
                    pass


class Checks:
    def __init__(self, game):
        self.game, self.results = game, []

    def that(self, name, ok, detail=""):
        self.results.append({"check": name, "ok": bool(ok), "detail": str(detail)[:400]})
        self.game.say(f"{'PASS' if ok else 'FAIL'} {name}" + ("" if ok else f": {str(detail)[:300]}"))

    def failed(self):
        return [result for result in self.results if not result["ok"]]


def picture(path):
    return Image.open(path).convert("RGB")


def hover_window(game, x, y, ticks=40):
    """The real pointer onto the client's window at window pixel (x, y): the control socket's
    pointer does not raise a screen's tooltip, so the window is activated and the pointer moved
    there (the spike's own `hover`)."""
    display = dict(os.environ, DISPLAY=os.environ.get("BC_DISPLAY", ":0"))
    window = subprocess.run(["xdotool", "search", "--pid", str(game.process.pid), "--name", "Horizon"],
                            env=display, capture_output=True, text=True).stdout.split()
    if not window:
        return False
    window = window[-1]
    subprocess.run(["xdotool", "windowactivate", window], env=display, capture_output=True)
    subprocess.run(["xdotool", "windowraise", window], env=display, capture_output=True)
    game.wait(3)
    for point in ((x + 2, y - 3), (x, y)):
        subprocess.run(["xdotool", "mousemove", "--window", window, str(point[0]), str(point[1])],
                       env=display, check=False)
        game.wait(2)
    game.wait(ticks)
    return True


def fluid_rows(shot, empty, box=BOX):
    """The rows of box (x0, y0, x1, y1) in shot that differ from the same rows of the empty tank:
    the fluid own rows. Answers (first, last), or None when nothing was drawn."""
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
    return (rows[0], rows[-1]) if rows else None


def conserve(game, checks):
    """Fluid is never lost or made: a move between two tanks, the three boundary cases, a
    machine own handler, and the face rules."""
    game.new_world("conserve")
    a, b, c, d = (4, TOP, 4), (6, TOP, 4), (8, TOP, 4), (10, TOP, 4)
    game.put(a, TANK)
    game.put(b, TANK)
    game.put(c, PARTIAL)
    game.put(d, TOTAL)

    # A plain move: 8000 mB from one tank into another.
    game.command(f"bc fluid set {a[0]} {a[1]} {a[2]} oil 8000")
    moved = game.command(f"bc fluid move {a[0]} {a[1]} {a[2]} north {b[0]} {b[1]} {b[2]} south 8000")[-1]
    checks.that("a move between two tanks takes all it asked for", "moved=8000" in moved, moved)
    checks.that("the source is empty after the move", game.amount(a) == 0, game.contents(a))
    checks.that("the target holds exactly what moved", game.amount(b) == 8000, game.contents(b))
    checks.that("nothing was made", game.amount(a) + game.amount(b) == 8000, moved)

    # Boundary one: a destination that takes less than it says it will (PARTIAL takes 250 a call).
    game.command(f"bc fluid set {a[0]} {a[1]} {a[2]} oil 16000")
    game.command(f"bc fluid set {c[0]} {c[1]} {c[2]} oil 0")
    partial = game.command(f"bc fluid move {a[0]} {a[1]} {a[2]} north {c[0]} {c[1]} {c[2]} south 4000")[-1]
    took = game.amount(c)
    checks.that("a destination that takes only 250 a call takes exactly that, not the whole ask",
                f"moved={PARTIAL_STEP}" in partial and took == PARTIAL_STEP, (partial, took))
    checks.that("every millibucket is still in one of the two tanks", game.amount(a) + took == 16000, (game.contents(a), game.contents(c)))

    # Boundary two: a source that runs dry mid-move.
    game.command(f"bc fluid set {a[0]} {a[1]} {a[2]} oil 300")
    dry = game.command(f"bc fluid move {a[0]} {a[1]} {a[2]} north {b[0]} {b[1]} {b[2]} south 5000")[-1]
    checks.that("a source with less than asked moves what it has", "moved=300" in dry, dry)
    checks.that("the source is empty after it ran dry", game.amount(a) == 0, game.contents(a))

    # Boundary three: a transaction thrown away leaves nothing changed.
    game.command(f"bc fluid set {a[0]} {a[1]} {a[2]} oil 5000")
    game.command(f"bc fluid set {b[0]} {b[1]} {b[2]} oil 0")
    aborted = game.command(f"bc fluid abort {a[0]} {a[1]} {a[2]} north {b[0]} {b[1]} {b[2]} south 5000")[-1]
    checks.that("an aborted move changes nothing", "kept=true" in aborted, aborted)
    checks.that("the source still holds its fluid after the abort", game.amount(a) == 5000, game.contents(a))
    checks.that("the target is still empty after the abort", game.amount(b) == 0, game.contents(b))

    # Boundary four: a destination that is full takes nothing, and nothing is lost.
    game.put(b, "buildcraftlib:fluid_small")
    game.command(f"bc fluid set {a[0]} {a[1]} {a[2]} oil 6000")
    game.command(f"bc fluid set {b[0]} {b[1]} {b[2]} oil 4000")
    full = game.command(f"bc fluid move {a[0]} {a[1]} {a[2]} north {b[0]} {b[1]} {b[2]} south 2000")[-1]
    checks.that("a full destination moves nothing", "moved=0" in full, full)
    checks.that("a full destination keeps every millibucket where it was",
                game.amount(a) == 6000 and game.amount(b) == 4000, full)

    # Boundary five: two fluids that do not mix; the destination refuses and nothing moves.
    game.command(f"bc fluid set {a[0]} {a[1]} {a[2]} fuel_light 3000")
    game.command(f"bc fluid set {b[0]} {b[1]} {b[2]} oil 1000")
    clash = game.command(f"bc fluid move {a[0]} {a[1]} {a[2]} north {b[0]} {b[1]} {b[2]} south 3000")[-1]
    checks.that("a destination holding another fluid refuses it", "moved=0" in clash, clash)
    checks.that("neither fluid changes when the two do not mix",
                game.amount(a) == 3000 and game.amount(b) == 1000, clash)

    # Boundary six: a handler whose capacity is its total, not its free room (NeoForge's meaning).
    game.command(f"bc fluid set {a[0]} {a[1]} {a[2]} oil 16000")
    game.command(f"bc fluid set {d[0]} {d[1]} {d[2]} oil 0")
    total = game.command(f"bc fluid move {a[0]} {a[1]} {a[2]} north {d[0]} {d[1]} {d[2]} south 4000")[-1]
    checks.that("a total-capacity handler takes what fits and no fluid is lost",
                "moved=4000" in total and game.amount(a) == 12000 and game.amount(d) == 4000, total)
    game.command(f"bc fluid set {d[0]} {d[1]} {d[2]} oil 15000")
    total_partial = game.command(f"bc fluid move {a[0]} {a[1]} {a[2]} north {d[0]} {d[1]} {d[2]} south 4000")[-1]
    checks.that("a nearly full total-capacity handler takes its last room, conserving every drop",
                "moved=1000" in total_partial and game.amount(a) == 11000 and game.amount(d) == 16000,
                total_partial)

    # A machine own handler: put and take go through it, not around it.
    game.command(f"bc fluid set {a[0]} {a[1]} {a[2]} oil 0")
    put = game.command(f"bc fluid put {a[0]} {a[1]} {a[2]} oil 2000")[-1]
    checks.that("the handler takes what it is given", "put=2000" in put, put)
    take = game.command(f"bc fluid take {a[0]} {a[1]} {a[2]} 500")[-1]
    checks.that("the handler gives what it is asked", "took=500" in take, take)
    checks.that("the handler kept the difference", game.amount(a) == 1500, game.contents(a))

    # The face rules: the port tank shuts its four sides and opens up and down.
    game.put(b, PORT)
    game.command(f"bc fluid set {b[0]} {b[1]} {b[2]} oil 3000")
    shut = game.command(f"bc fluid probe {b[0]} {b[1]} {b[2]} north")[-1]
    checks.that("a shut face answers no handler", "handler=none" in shut, shut)
    opened = game.command(f"bc fluid probe {b[0]} {b[1]} {b[2]} up")[-1]
    checks.that("an open face answers a handler", "slots=1" in opened, opened)


def persist(game, checks):
    """What a tank held is still there after the world is saved, left and entered again."""
    name = game.new_world("persist")
    pos = (4, TOP, 4)
    game.put(pos, TANK)
    game.command(f"bc fluid set {pos[0]} {pos[1]} {pos[2]} oil 8000")
    game.wait(10)
    before = game.contents(pos)
    checks.that("the tank holds what was put in it", before[0][0][1] == 8000, before)

    game.title()
    game.open_world(name)
    game.wait(20)
    after = game.contents(pos)
    checks.that("the amount is still there after the world is entered again",
                after[0][0][1] == 8000, after)
    checks.that("the fluid is still there too", after[0][0][0] == "buildcraftenergy:oil", after)
    nbt = game.command(f"data get block {pos[0]} {pos[1]} {pos[2]}")[-1]
    checks.that("the attachment is in the block entity data",
                "horizon:attachments" in nbt and "fluid_tanks" in nbt, nbt)


def block(game, checks):
    """Buckets against tanks and the world: fill and empty, refuse another fluid without
    placing it, and what the hand does in survival and in creative."""
    game.new_world("block")
    # Buckets against a tank: the tank has a collision shape, so `interact` aims at it.
    tank = (8, TOP, 4)
    game.put(tank, TANK)

    def bags():
        inventory = game.raw("inventory", timeout=30)
        return inventory.get("counts", {}), (inventory.get("held") or {}).get("item")

    def hold(item):
        game.command("clear")
        game.raw("give", item, 1, timeout=30)
        game.wait(4)
        game.raw("select", item, timeout=30)
        game.wait(4)

    def click(pos, face="south"):
        step = {"south": [0, 0, 2], "north": [0, 0, -2], "up": [0, 1, 2], "down": [0, -2, 2]}[face]
        game.stand(pos[0] + step[0], pos[1] + step[1], pos[2] + step[2])
        game.raw("interact", *pos, face, timeout=60)
        game.wait(10)

    fill = "buildcraftenergy:oil_bucket"
    empty = "minecraft:bucket"
    mapped = game.command("bc fluid bucket oil")[-1]
    checks.that("the engine maps oil to the bucket item this mod registers",
                "bucket=buildcraftenergy:oil_bucket" in mapped, mapped)

    # Survival: a full bucket pours into the tank and becomes the empty bucket.
    game.command("gamemode survival")
    game.command(f"bc fluid set {tank[0]} {tank[1]} {tank[2]} oil 0")
    hold(fill)
    before, held = bags()
    click(tank)
    after, hand = bags()
    checks.that("in survival a full bucket fills the tank by 1000 mB", game.amount(tank) == 1000, game.contents(tank))
    checks.that("in survival the used bucket becomes the empty one",
                hand == empty and after.get(fill, 0) == before.get(fill, 0) - 1 and after.get(empty, 0) == before.get(empty, 0) + 1,
                (before, after, hand))

    # Survival: an empty bucket takes a bucketful and becomes the full one.
    hold(empty)
    before, _ = bags()
    click(tank)
    after, hand = bags()
    checks.that("in survival an empty bucket drains the tank by 1000 mB", game.amount(tank) == 0, game.contents(tank))
    checks.that("in survival the empty bucket becomes the full one",
                hand == fill and after.get(empty, 0) == before.get(empty, 0) - 1 and after.get(fill, 0) == before.get(fill, 0) + 1,
                (before, after, hand))

    # Creative: the held stack does not change, whatever moves.
    game.command("gamemode creative")
    hold(fill)
    before, _ = bags()
    click(tank)
    after, hand = bags()
    checks.that("in creative a full bucket fills the tank by 1000 mB", game.amount(tank) == 1000, game.contents(tank))
    checks.that("in creative the held full bucket stays, and an empty one joins the inventory",
                hand == fill and after.get(empty, 0) == before.get(empty, 0) + 1, (before, after, hand))
    hold(empty)
    before, _ = bags()
    click(tank)
    after, hand = bags()
    checks.that("in creative an empty bucket drains the tank by 1000 mB", game.amount(tank) == 0, game.contents(tank))
    checks.that("in creative the held empty bucket stays, and a full one joins the inventory",
                hand == empty and after.get(fill, 0) == before.get(fill, 0) + 1, (before, after, hand))

    # Another fluid is refused: the tank keeps oil and the bucket does not pour into the world.
    other = "buildcraftenergy:fuel_light_bucket"
    game.command(f"bc fluid set {tank[0]} {tank[1]} {tank[2]} oil 2000")
    game.command("gamemode survival")
    hold(other)
    before, hand_before = bags()
    click(tank)
    after, hand_after = bags()
    around_air = all("minecraft:air" in game.block_at(pos) for pos in
                     ((tank[0], tank[1] + 1, tank[2]), (tank[0], tank[1], tank[2] + 1), (tank[0], tank[1], tank[2] - 1)))
    checks.that("a bucket of another fluid is refused by the tank", game.amount(tank) == 2000, game.contents(tank))
    checks.that("a refused bucket does not pour its fluid into the world",
                around_air and hand_before == hand_after and before == after, (around_air, before, after))

    # The world: an empty bucket takes a source, aimed at the fluid's own surface.
    source = (12, TOP, 4)
    game.raw("setblock", *source, "buildcraftenergy:oil", timeout=30)
    game.wait(10)
    hold(empty)
    before, _ = bags()
    game.stand(source[0], TOP, source[2] + 2)
    game.look(180, 22.5)
    game.wait(5)
    picked = game.raw("use-item", timeout=60)
    game.wait(10)
    after, hand = bags()
    checks.that("an empty bucket takes a source out of the world",
                "minecraft:air" in game.block_at(source) and hand == fill
                and after.get(empty, 0) == before.get(empty, 0) - 1 and after.get(fill, 0) == before.get(fill, 0) + 1,
                (picked, game.block_at(source), before, after, hand))

    # The world: a full bucket pours its fluid where it is used.
    spot = (10, TOP, 10)
    ground = (spot[0], TOP - 1, spot[2])
    hold(fill)
    game.stand(spot[0], TOP, spot[2] + 2)
    game.raw("interact", *ground, "up", timeout=60)
    game.wait(10)
    after, hand = bags()
    checks.that("a full bucket pours its fluid into the world",
                "buildcraftenergy:oil" in game.block_at(spot) and hand == empty, (game.block_at(spot), hand))

    # A fluid block: placed far from every stand, it flows into its neighbour.
    at = (0, TOP, 10)
    game.raw("setblock", *at, "buildcraftenergy:oil", timeout=30)
    game.wait(80)
    here = game.block_at(at)
    checks.that("a fluid block can be placed", "buildcraftenergy:oil" in here, here)
    neighbours = [game.block_at(pos) for pos in
                  ((at[0] + 1, at[1], at[2]), (at[0] - 1, at[1], at[2]),
                   (at[0], at[1], at[2] + 1), (at[0], at[1], at[2] - 1))]
    checks.that("a placed fluid flows into its neighbour",
                any("buildcraftenergy:oil" in block for block in neighbours), neighbours)


def surface(game, checks):
    """The surface at two heights for four fluids, at full and half alpha."""
    game.new_world("surface")
    pos = (4, TOP, 4)
    game.put(pos, TANK)
    # A stone wall behind the tank. The tank's frame is open, so without it the sky shows
    # through, and the clouds drift between the empty reference and the shot of the fluid: the
    # comparison then reads the clouds as fluid (measured: water's rows were (240, 321) at both
    # heights, the box's whole height). A still wall leaves only the fluid to differ.
    game.raw("fill", pos[0] - 3, TOP, pos[2] - 3, pos[0] + 3, TOP + 8, pos[2] - 2, "minecraft:stone", timeout=60)
    game.wait(4)
    game.stand(4, TOP, 8)
    game.look(180, 12)
    game.wait(20)
    try:
        game.raw("key", "f1", "tap", timeout=20)
    except SOCKET_ERRORS:
        pass
    game.wait(10)

    shots = {}
    for fluid, full in SURFACE_FLUIDS:
        for amount in (LOW, HIGH):
            # An empty reference right before the fluid: the clouds drift between two shots
            # taken even a minute apart, and the tank's open frame shows the sky through it, so
            # an old reference would measure the clouds, not the surface.
            game.command(f"bc fluid set {pos[0]} {pos[1]} {pos[2]} {fluid} 0")
            game.wait(30)
            empty = game.shot(f"surface-empty-{fluid}-{amount}.png")
            game.command(f"bc fluid set {pos[0]} {pos[1]} {pos[2]} {fluid} {amount}")
            game.wait(40)
            tanks, _ = game.contents(pos)
            checks.that(f"{full} at {amount} mB is what the tank says", tanks[0][1] == amount, tanks)
            shots[(fluid, amount, "empty")] = empty
            shots[(fluid, amount, "full")] = game.shot(f"surface-{fluid}-{amount}.png")
            # The same fluid, the same place, drawn from the half-alpha sprite. The switch is the
            # player's own command: the control socket's `command` reaches the mod's client
            # `command` hook in single player, while `chat` only runs `handle_chat_input` and no
            # client hook sees it (measured: `chat /bc fluid alpha half` left alpha full).
            try:
                game.raw("command", "bc fluid alpha half", timeout=30)
                game.wait(25)
                shots[(fluid, amount, "half")] = game.shot(f"surface-{fluid}-{amount}-half.png")
                game.raw("command", "bc fluid alpha full", timeout=30)
                game.wait(25)
            except SOCKET_ERRORS as error:
                checks.that(f"{full} at {amount} draws at half alpha too", False, error)

    # The surface stands at the share of the tank the fluid holds: a liquid grows up from the
    # floor, a gas hangs down from the ceiling.
    for fluid, full in SURFACE_FLUIDS:
        low = fluid_rows(str(shots[(fluid, LOW, "full")]), str(shots[(fluid, LOW, "empty")]))
        high = fluid_rows(str(shots[(fluid, HIGH, "full")]), str(shots[(fluid, HIGH, "empty")]))
        if low is None or high is None:
            checks.that(f"{full} draws a surface at both heights", False, (low, high))
            continue
        if fluid == "fuel_gaseous":
            ok = high[1] > low[1] and abs(high[0] - low[0]) <= 3
            detail = f"gas rows {low} -> {high} (hangs from the ceiling, grows down)"
        else:
            ok = high[0] < low[0] and abs(high[1] - low[1]) <= 3
            detail = f"liquid rows {low} -> {high} (stands on the floor, grows up)"
        checks.that(f"{full} surface rises with the amount it holds", ok, detail)

    # Half alpha really blends: the mean colour over the fluid's own rows is pulled towards what
    # is behind it (the empty tank's stone). An animated sprite changes a few pixels between two
    # screenshots, so the mean over the region is compared, not point by point.
    for fluid, full in SURFACE_FLUIDS:
        plain = picture(shots[(fluid, HIGH, "full")])
        ghost = picture(shots[(fluid, HIGH, "half")])
        empty = picture(shots[(fluid, HIGH, "empty")])
        rows = fluid_rows(str(shots[(fluid, HIGH, "full")]), str(shots[(fluid, HIGH, "empty")]))
        if rows is None:
            continue

        def mean(image):
            pixels = [image.getpixel((x, y)) for y in range(rows[0], rows[1] + 1) for x in range(BOX[0] + 8, BOX[2] - 8)]
            return tuple(sum(pixel[channel] for pixel in pixels) / len(pixels) for channel in range(3))

        solid, blended, behind = mean(plain), mean(ghost), mean(empty)
        distance = lambda a, b: sum(abs(a[channel] - b[channel]) for channel in range(3))
        if full == "minecraft:water":
            # The imported resource already has alpha. Both modes use that same runtime sprite.
            checks.that("vanilla water keeps its own alpha in either mode",
                        distance(solid, blended) < 5.0, (solid, blended))
        else:
            moved = distance(blended, behind) + 5.0 < distance(solid, behind)
            checks.that(f"{full} at half alpha blends with what is behind it", moved,
                        f"full={solid} half={blended} behind={behind}")

    # BCCE own screenshots of its tank, beside ours.
    copied = []
    if BCCE_TANK.exists():
        for source in sorted(BCCE_TANK.glob("*.png")):
            target = EVIDENCE / f"bcce-tank-{source.name}"
            target.write_bytes(source.read_bytes())
            copied.append(target.name)
        checks.that("BCCE tank screenshots are beside ours", bool(copied), copied)


def item(game, checks):
    """A broken tank drops its fluid rather than nothing."""
    game.new_world("item")
    pos = (4, TOP, 4)
    game.put(pos, TANK)
    game.command(f"bc fluid set {pos[0]} {pos[1]} {pos[2]} oil 1600")
    game.wait(10)
    # A player breaking it, not `/setblock`: the side effects (and so the fluid drops) run only
    # when the block is removed with them (`game/blocks/spill.rs`, `side_effects`).
    game.stand(pos[0], TOP, pos[2] + 2)
    game.look(180, 40)
    reply = game.raw("break", *pos, timeout=60)
    game.wait(30)
    # The whole break reply, untruncated, so what it dropped can be read back from the evidence.
    (EVIDENCE / "item-break.json").write_text(json.dumps(reply, indent=2, ensure_ascii=False) + "\n",
                                              encoding="utf-8")
    # The drops, as the break itself reports them: item id to count, before anything picks them up.
    drops = reply.get("drops") or {}
    checks.that("breaking a tank with fluid in it drops its fluid",
                drops.get("buildcraftlib:fluid_canister") == 1
                and drops.get("buildcraftenergy:oil_bucket") == 1, (drops, reply))
    # The fluid itself: the canister holds what the tank held beyond whole buckets. It may still be
    # on the ground or already picked up, so both places are read. The world has its own litter
    # (mushrooms, leaf litter); a selector that matches nothing answers with no line at all.
    ground = game.command("execute as @e[type=minecraft:item] run data get entity @s Item")
    carried = game.command("data get entity @s Inventory")
    (EVIDENCE / "item-drops.txt").write_text(
        "\n".join(ground) + "\n--- carried ---\n" + "\n".join(carried) + "\n", encoding="utf-8")
    found = " ".join(ground + carried)
    canisters = re.findall(r'"buildcraftlib:fluid_canister"[^}]*', found)
    held = [int(amount) for amount in re.findall(r"amount:\s*(\d+),\s*fluid:\s*\"buildcraftenergy:oil\"", found)]
    checks.that("the canister holds what a whole bucket could not carry",
                held == [1600 - BUCKET] and canisters,
                (held, canisters, found[-500:]))
    # Every millibucket of the tank is in a drop: whole buckets carry BUCKET each.
    buckets = drops.get("buildcraftenergy:oil_bucket", 0)
    checks.that("the drops carry the fluid the tank held",
                sum(held) + BUCKET * buckets == 1600, (held, buckets, drops))


def animate(game, checks):
    """The still sprites animate: the engine scrolls the HUD atlas in place, so the pixels of a
    tank's surface (water and oil) and of a world fluid change from tick to tick."""
    game.new_world("animate")
    graphics = game.dir / "horizon-graphics.txt"
    settings = graphics.read_text() if graphics.exists() else ""
    checks.that("animated textures are on in the client's options",
                "animatedTextures:true" in settings, settings[-300:])
    pos = (4, TOP, 4)
    game.put(pos, TANK)
    game.raw("fill", pos[0] - 3, TOP, pos[2] - 3, pos[0] + 3, TOP + 8, pos[2] - 2, "minecraft:stone", timeout=60)
    game.wait(4)
    game.stand(4, TOP, 8)
    game.look(180, 12)
    game.wait(20)
    try:
        game.raw("key", "f1", "tap", timeout=20)
    except SOCKET_ERRORS:
        pass
    game.wait(10)
    points = ((480, 310), (470, 300), (490, 300))
    for fluid in ("water", "oil"):
        game.command(f"bc fluid set {pos[0]} {pos[1]} {pos[2]} {fluid} 12000")
        game.wait(40)
        shots = []
        for index in range(6):
            shots.append(picture(game.shot(f"animate-tank-{fluid}-{index}.png")))
            game.wait(5)
        moving = [len({image.getpixel(point) for image in shots}) > 1 for point in points]
        checks.that(f"the {fluid} surface's pixels change from tick to tick",
                    any(moving), [("point", point, "colours", len({image.getpixel(point) for image in shots}))
                                  for point, moves in zip(points, moving) if moves])

    # A world fluid: the same check on the block's own surface.
    for fluid, name in (("minecraft:water", "water"), ("buildcraftenergy:oil", "oil")):
        spot = (2, TOP, 6) if fluid == "minecraft:water" else (6, TOP, 6)
        game.raw("setblock", *spot, fluid, timeout=30)
        game.wait(20)
        game.stand(spot[0], TOP, spot[2] + 2)
        game.look(180, 45)
        game.wait(15)
        shots = []
        for index in range(5):
            shots.append(picture(game.shot(f"animate-world-{name}-{index}.png")))
            game.wait(6)
        box = (440, 280, 520, 320)
        diffs = []
        for image in shots[1:]:
            delta = 0
            for (x, y) in ((x, y) for x in range(box[0], box[2], 4) for y in range(box[1], box[3], 4)):
                a, b = shots[0].getpixel((x, y)), image.getpixel((x, y))
                delta += max(abs(a[i] - b[i]) for i in range(3))
            diffs.append(delta)
        checks.that(f"a world {name} block's surface changes from tick to tick",
                    max(diffs) > 0, diffs)


def tooltip(game, checks):
    """A fluid container's tooltip names the fluid as the language files do, in English and in
    Chinese: the hotbar slot is hovered in the creative inventory, as in `tip-can.png`."""
    game.new_world("tooltip")
    tank = (4, TOP, 4)
    game.put(tank, TANK)
    game.command(f"bc fluid set {tank[0]} {tank[1]} {tank[2]} oil 6000")
    game.command("gamemode survival")
    game.command("clear")
    game.raw("give", "buildcraftlib:fluid_canister", 1, timeout=30)
    game.wait(4)
    game.raw("select", "buildcraftlib:fluid_canister", timeout=30)
    game.wait(4)
    game.stand(tank[0], TOP, tank[2] + 2)
    game.raw("interact", *tank, "south", timeout=60)
    game.wait(10)
    held = (game.raw("inventory", timeout=30).get("held") or {}).get("item")
    checks.that("the canister takes the tank's fluid", held == "buildcraftlib:fluid_canister", held)
    game.raw("command", "gamemode creative", timeout=30)
    game.wait(4)

    def hover_canister():
        if game.raw("screen", timeout=30).get("screen") != "creative":
            game.raw("key", "e", "tap", timeout=30)
            game.wait(20)
        # The canister is `slot-0` in the creative screen: logical (151,179) 16x16.
        for steps in (1, -1):
            game.raw("scroll-at", 159, 187, steps, timeout=30)
            game.wait(20)
        game.wait(60)

    game.raw("options-set", "lang", "en_us", timeout=30)
    game.wait(40)
    hover_canister()
    english = game.shot("tip-can-en.png")
    game.raw("options-set", "lang", "zh_cn", timeout=30)
    game.wait(40)
    hover_canister()
    chinese = game.shot("tip-can-zh.png")
    left, right = picture(english), picture(chinese)
    tooltip = (300, 330, 620, 410)
    differs = left.crop(tooltip).tobytes() != right.crop(tooltip).tobytes()
    checks.that("the tooltip is drawn in both languages",
                english.exists() and chinese.exists() and differs,
                (english.name, chinese.name, differs))
    game.raw("close", timeout=30)
    game.wait(5)


def gui(game, checks):
    """The GUI's tank control (`gui::frame::Ui::tank`) in a real screen: the debug tank's own
    menu draws what the machine holds, at the right height, with the fluid's sprite tiled and a
    tooltip naming it."""
    game.new_world("gui")
    tank = (4, TOP, 4)
    game.put(tank, TANK)
    game.command(f"bc fluid set {tank[0]} {tank[1]} {tank[2]} oil 8000")
    game.command("clear")
    game.wait(4)
    game.stand(tank[0], TOP, tank[2] + 2)
    game.raw("interact", *tank, "south", timeout=60)
    game.wait(30)
    screen = game.raw("screen", timeout=30)
    checks.that("an empty hand on the debug tank opens its menu",
                screen.get("screen") == "container", screen.get("title"))
    shot = game.shot("gui-tank-oil-8000.png")
    # The panel (268x236) is centred in the 480x270 GUI: the tank is at (20,20) 20x48 inside it.
    for steps in (1, -1):
        game.raw("scroll-at", 136, 60, steps, timeout=30)
        game.wait(20)
    game.wait(40)
    hover = game.shot("gui-tank-oil-8000-hover.png")
    checks.that("the tank control answers with a tooltip",
                picture(shot).crop((200, 40, 600, 140)).tobytes()
                != picture(hover).crop((200, 40, 600, 140)).tobytes(),
                hover.name)
    # The same tank at 25% and 75%: the fluid's top edge moves, its bottom stays on the floor.
    game.command(f"bc fluid set {tank[0]} {tank[1]} {tank[2]} oil 4000")
    game.wait(20)
    quarter = picture(game.shot("gui-tank-oil-4000.png"))
    game.command(f"bc fluid set {tank[0]} {tank[1]} {tank[2]} oil 12000")
    game.wait(20)
    three_quarters = picture(game.shot("gui-tank-oil-12000.png"))
    low, high = quarter.getpixel((270, 160)), three_quarters.getpixel((270, 160))
    top_low, top_high = quarter.getpixel((270, 110)), three_quarters.getpixel((270, 110))
    checks.that("the tank control's fluid stands on its floor at both heights",
                max(abs(low[i] - high[i]) for i in range(3)) <= 3 and low != top_low, (low, high))
    checks.that("the tank control's fluid rises with the amount",
                top_low != top_high, (top_low, top_high))
    # Water, for the sprite's own texture: a blue tiled square, not a flat colour.
    game.command(f"bc fluid set {tank[0]} {tank[1]} {tank[2]} water 8000")
    game.wait(20)
    water = picture(game.shot("gui-tank-water-8000.png"))
    sample = water.getpixel((270, 150))
    checks.that("the tank control draws a vanilla fluid as its colour",
                sample[2] > sample[0] + 20, sample)
    game.command(f"bc fluid set {tank[0]} {tank[1]} {tank[2]} fuel_light 8000")
    game.wait(20)
    fuel = picture(game.shot("gui-tank-fuel-8000.png"))
    sample = fuel.getpixel((270, 150))
    checks.that("the tank control draws the fuel's yellow tint",
                sample[0] > 100 and sample[1] > 100 and sample[2] < 80, sample)
    game.raw("options-set", "lang", "en_us", timeout=30)
    game.wait(40)
    game.raw("close", timeout=30)
    game.wait(5)


PARTS_RUN = {
    "conserve": conserve,
    "persist": persist,
    "block": block,
    "surface": surface,
    "item": item,
    "animate": animate,
    "tooltip": tooltip,
    "gui": gui,
}


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--task", default="wp05")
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
