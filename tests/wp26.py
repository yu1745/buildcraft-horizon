#!/usr/bin/env python3
"""Work package 26 (robots, their renderer and docking stations) in a real client.

  place    a real right click puts a robot item on a pipe station, shift+wrench takes it back as
           the same item, the crosshair is checked on both the refused and accepted clicks, and
           cargo, board, energy and name survive the round trip
  persist  quit and reopen: a moving, a docked and a zero-energy robot come back with their
           cargo, energy, station binding and ids intact, without duplicates
  nbt      a real /data merge of a vanilla key and then of BCCE keys leaves the robot alive and
           folds the merged board, energy, sleep and active flags into the state and view
  dimension  moving and docked robots keep board, energy, cargo, ids and home binding across a
           trip to the Nether and back; a docked robot is not snapped or charged cross-dimension
  chunk    walking far enough to unload the chunks and returning keeps the moving and docked
           robots' inventory, energy and station binding intact
  move     server steps are 0.15 blocks a tick and the client's drawn copy moves smoothly in
           consecutive screenshots
  power    pushing MJ into the station: the source's accepted µMJ equals the station's delta and
           the robot's stored-energy delta, with the 20 MJ/tick request cap
  abilities  the entity's items, fluid, FE and MJ capabilities: four cargo slots at 64 a slot,
           one 4000 mB fluid tank and the BCCE energy conversions
  cleanup  breaking a pipe, removing a station and killing a robot leave no reservations and
           drop exactly the robot, station, pipe and cargo
  damage   no-source, falling-block, enemy and docked hits are refused; player hits drain the
           battery, armor reduces by BCCE's formula, and an empty battery converts to drops
  look     RenderRobot's cube in four directions, 0/50/100% charge, asleep/awake, two boards,
           cargo not drawn, and the station's four states against the BCCE baseline
  perf     200 vanilla mobs with and without robots (entity_tick_pre extra <= 0.3 ms/tick), and
           20 moving robots (server <= 1.5 ms/tick plus the client frame time)

  tests/wp26.py [--task wp26] [--only place,persist,chunk,nbt,dimension,move,power,abilities,cleanup,damage,look,perf]
  BC_CLIENT_CPUS selects the client's cores (tests/wp09.py's convention); the client is started
  and stopped by its own pid, never by name. Evidence goes to evidence/wp26/.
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

from PIL import Image, ImageChops

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
from hdb import ControlError, Hdb, control_socket, game_dir  # noqa: E402

EVIDENCE = ROOT / "evidence" / "wp26"
BASELINE = ROOT.parent / "ui-baseline" / "bcce" / "world"
ROBOT = "buildcraftrobotics:robot"
ROBOT_KIND = "buildcraftrobotics:robot"
STATION = "buildcraftrobotics:robot_station"
STATION_ITEM = "buildcraftrobotics:robot_station"
PIPE = "buildcrafttransport:pipe_holder"
PIPE_ITEM = "buildcrafttransport:wood_item"
WRENCH = "buildcraftcore:wrench"
TOP = 200
UNITS_MJ = 100  # BCCE ENERGY_UNITS_PER_MJ
MICRO_PER_UNIT = 10_000
CAPACITY = 100_000
STEP = 0.15
SOCKET_ERRORS = (ControlError, OSError, ValueError)
PARTS = ("place", "persist", "chunk", "nbt", "dimension", "move", "power", "abilities", "cleanup", "damage", "look", "perf")
WAYS = {"down": (1, -1), "up": (1, 1), "north": (2, -1), "south": (2, 1), "west": (0, -1), "east": (0, 1)}


class Game:
    """The task's client: started, driven and stopped here."""

    def __init__(self, task, log):
        self.task, self.log = task, log
        self.dir = game_dir(task)
        self.hdb = Hdb(control_socket(task), trace=self.trace)
        self.process = None
        self.output = None
        self.worlds = []
        self.counting = False
        self.counted = {}

    def trace(self, command, reply):
        if self.counting:
            kind = re.sub(r"-?\d+", "N", " ".join(command.split()[:6]))
            self.counted[kind] = self.counted.get(kind, 0) + 1
            return
        self.log.write(f"{time.strftime('%H:%M:%S')} {command}\n    {json.dumps(reply, ensure_ascii=False)[:900]}\n")
        self.log.flush()

    def count_only(self, counting=True):
        self.counting = counting
        if not counting and self.counted:
            self.log.write(f"## {sum(self.counted.values())} commands, counted: {self.counted}\n")
            self.counted = {}

    def say(self, text):
        print(text, flush=True)
        self.log.write(f"## {text}\n")
        self.log.flush()

    def raw(self, *words, timeout=90):
        return self.hdb.request(" ".join(str(word) for word in words), timeout)

    def command(self, text):
        lines = self.raw("command", text, timeout=120)["chat"]
        if not lines and text.startswith("bc "):
            raise SystemExit(f"no answer to {text!r}: the mod's group may have been stopped "
                             f"(see {EVIDENCE / 'client.log'})")
        return lines

    def bc(self, *words):
        lines = self.command("bc " + " ".join(str(word) for word in words))
        return lines[0] if lines else ""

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
            [str(ROOT / "scripts" / "run.sh"), self.task], stdout=self.output, stderr=subprocess.STDOUT,
            env=dict(os.environ, BC_WIDTH="1280", BC_HEIGHT="720"), start_new_session=True)
        (EVIDENCE / "client.pid").write_text(f"{self.process.pid}\n")
        self.hdb.ready(90)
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
            self.raw("quit", timeout=30)
        except SOCKET_ERRORS:
            pass
        self.wait_gone(60)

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

    def new_world(self, tag, *, sync_hand=True):
        if self.in_world():
            self.title()
        name = f"Wp26-{tag}-{os.getpid() % 100000}"
        self.raw("open", name, 0, "creative", timeout=60)
        self.hdb.loaded(300)
        self.worlds.append(name)
        if sync_hand:
            self.sync_hand()
        self.command("gamerule minecraft:spawn_mobs false")
        self.raw("fill", -20, TOP - 1, -20, 40, TOP - 1, 40, "minecraft:stone", timeout=90)
        self.raw("fill", -20, TOP, -20, 40, TOP + 20, 40, "minecraft:air", timeout=90)
        self.raw("time", 6000)
        self.wait(20)
        self.stand(0.5, TOP, 8.5)
        return name

    def open_world(self, name):
        if self.in_world():
            self.title()
        self.raw("open", name, 0, "creative", timeout=60)
        try:
            self.hdb.loaded(300)
        except TimeoutError:
            widgets = json.dumps(self.raw("ui", timeout=30))
            raise SystemExit(f"{name} did not open: " + (
                "a Missing mods dialog is up; it was left alone" if "open-without-a-backup" in widgets else widgets[:400]))
        self.wait(20)
        self.sync_hand()

    def sync_hand(self):
        # 登录会重置客户端选中格，服务端可能仍持有上一世界的物品。
        self.select(9)
        self.select(1)

    def wait(self, ticks):
        self.raw("wait", ticks, timeout=ticks / 20 + 60)

    def stand(self, x, y, z):
        position = None
        for _ in range(6):
            self.raw("tp", x, y, z, timeout=30)
            self.wait(3)
            position = self.player()["position"]
            if all(abs(position[axis] - want) < 0.08 for axis, want in enumerate((x, y, z))):
                return position
            self.raw("tp", x, y + 3, z, timeout=30)
            self.wait(3)
        raise SystemExit(f"could not stand the player at {x} {y} {z}: {position}")

    def player(self):
        return self.raw("state", timeout=30)["player"]

    def state(self):
        return self.raw("state", timeout=30)

    def look_at(self, point):
        eye = self.player()["eye"]
        dx, dy, dz = (point[axis] - eye[axis] for axis in range(3))
        yaw = math.degrees(math.atan2(-dx, dz))
        pitch = -math.degrees(math.atan2(dy, math.hypot(dx, dz)))
        self.raw("look", f"{yaw:.4f}", f"{pitch:.4f}", timeout=30)

    def aimed_block(self):
        return (self.state().get("looking_at") or {}).get("block") or {}

    def aimed_entity(self):
        return (self.state().get("looking_at") or {}).get("entity") or {}

    def click(self):
        self.wait(2)
        reply = self.raw("mouse", "right", "click", timeout=30)
        self.wait(2)
        return reply

    def block(self, pos):
        return self.raw("getblock", pos[0], pos[1], pos[2], timeout=30)["block"]

    def set(self, pos, block):
        self.raw("setblock", pos[0], pos[1], pos[2], block, timeout=30)
        self.wait(2)

    def select(self, item):
        self.raw("select", item, timeout=30)
        self.wait(4)

    def give(self, item, count=1, select=False):
        self.raw("give", item, count, timeout=30)
        self.wait(4)
        if select:
            self.select(item)

    def entities(self, radius=64, kind=None):
        words = ["entities", radius] + ([kind] if kind else [])
        return self.raw(*words, timeout=30)["entities"]

    def inventory(self):
        return self.raw("inventory", timeout=30)["counts"]

    def on_ground(self, radius=48):
        found = {}
        for entity in self.entities(radius):
            if entity.get("kind") == "item":
                item = entity["item"]["item"]
                found[item] = found.get(item, 0) + entity["item"]["count"]
        return found

    def holdings(self):
        counts = dict(self.inventory())
        for item, count in self.on_ground().items():
            counts[item] = counts.get(item, 0) + count
        return counts

    def shot(self, name, settle=True):
        path = EVIDENCE / name
        path.unlink(missing_ok=True)
        self.raw("screenshot", path, timeout=60)
        deadline = time.monotonic() + 20
        last_size = -1
        while not path.exists():
            if time.monotonic() > deadline:
                raise SystemExit(f"no screenshot came for {name}")
            time.sleep(0.05)
        while True:
            size = path.stat().st_size
            if size > 0 and size == last_size:
                break
            if time.monotonic() > deadline:
                raise SystemExit(f"screenshot {name} never finished writing")
            last_size = size
            time.sleep(0.01)
        if settle:
            time.sleep(0.25)
        return path

    def bench(self, seconds=5):
        reply = self.raw("bench", seconds, "raw", timeout=seconds + 60)
        return {"frames": reply["frames"], "avg_fps": reply["avg_fps"], "low_1pct_fps": reply["low_1pct_fps"],
                "frame_p50_ms": reply["p50_ms"], "frame_p95_ms": reply["p95_ms"],
                "frame_p99_ms": reply["p99_ms"], "frame_max_ms": reply["max_ms"]}

    def clocks(self, samples=4):
        found = []
        for _ in range(samples):
            self.wait(20)
            fields = re.findall(r"(\w+)=([\d.]+)", self.bc("stats").rsplit("|", 1)[-1])
            found.append({key: float(value) for key, value in fields})
        return found

    def load(self):
        return " ".join(f"{value:.2f}" for value in os.getloadavg())

    def title(self):
        if not self.in_world():
            return
        try:
            self.raw("close", timeout=20)
            self.raw("pause", timeout=20)
            self.raw("click-button", "Save and Quit to Title", timeout=120)
        except SOCKET_ERRORS:
            pass
        for _ in range(90):
            if not self.in_world():
                return
            time.sleep(1)

    def delete_worlds(self):
        self.title()
        for world in self.raw("worlds", timeout=30)["worlds"]:
            if world["folder"] in self.worlds or world["folder"].startswith("Wp26-"):
                self.raw("world-delete", world["folder"], "--confirm", timeout=120)

    def mine(self, gone, rounds=8, ticks=8):
        self.wait(2)
        self.raw("mouse", "left", "down", timeout=30)
        try:
            for _ in range(rounds):
                self.wait(ticks)
                if gone():
                    return True
            return False
        finally:
            self.raw("mouse", "left", "up", timeout=30)
            self.wait(4)


class Checks:
    def __init__(self, game):
        self.game, self.results = game, []

    def that(self, name, ok, detail=""):
        self.results.append({"check": name, "ok": bool(ok), "detail": detail if isinstance(detail, dict) else str(detail)[:600]})
        self.game.say(f"{'PASS' if ok else 'FAIL'} {name}" + ("" if ok else f": {str(detail)[:300]}"))

    def failed(self):
        return [result for result in self.results if not result["ok"]]


def fields(line):
    """`key=value` fields of one of the mod's single-line robot replies."""
    out = {}
    for token in line.split():
        if "=" in token:
            key, value = token.split("=", 1)
            out[key] = value
    return out


def vec(text):
    return [float(part) for part in text.split(",")]


def station_point(pos, side="up"):
    """BCCE `EntityRobot.stationPosition`: the centre of the station's face."""
    axis, sign = WAYS[side]
    point = [pos[index] + 0.5 for index in range(3)]
    point[axis] += sign * 0.5
    return point


def station_click_point(pos, side="up"):
    """The centre of the station plug box (3 texels out from the pipe face)."""
    axis, sign = WAYS[side]
    point = [pos[index] + 0.5 for index in range(3)]
    point[axis] += sign * 0.3125
    return point


def setup_station(game, pos, side="up"):
    game.set(pos, PIPE)
    line = game.bc("plug", pos[0], pos[1], pos[2], side, STATION)
    game.wait(4)
    return line


def robot_list(game):
    line = game.bc("robot", "list")
    robots = []
    for part in line.split(" | ")[1:]:
        item = fields(part)
        if "id" in item and "entity" in item:
            item["pos"] = vec(item["pos"])
            item["target"] = vec(item["target"]) if item.get("target", "none") != "none" else None
            energy, capacity = item["energy"].split("/")
            item["energy"] = int(float(energy))
            item["capacity"] = int(float(capacity))
            robots.append(item)
    return robots


def single_robot(game, checks, label):
    """单机布置失败时留下原始实体、两端物品和选中格，避免空列表掩盖原因。"""
    robots = robot_list(game)
    if len(robots) != 1:
        game.shot(f"{label}-failure.png")
        detail = dict(robots=robots, entities=game.entities(12, ROBOT_KIND),
                      client=game.raw("inventory"), slot=game.command("data get entity @s SelectedItemSlot"),
                      server=game.command("data get entity @s SelectedItem"))
        checks.that(label + " 仅一台机器人", False, detail)
        raise AssertionError(detail)
    return robots[0]


def robot_by_id(game, robot_id):
    for robot in robot_list(game):
        if int(robot["id"]) == int(robot_id):
            return robot
    return None


def world_robot(game, entity_id=None, robot_id=None):
    query = entity_id if entity_id is not None else robot_id
    for entity in game.entities(96, ROBOT_KIND):
        if entity.get("type") != ROBOT_KIND:
            continue
        if entity_id is not None and int(entity["id"]) != int(entity_id):
            continue
        pos = [float(value) for value in entity.get("pos", [0, 0, 0])]
        line = game.bc("robot", "info", query)
        info = fields(line)
        if robot_id is not None and int(info.get("id", -1)) != int(robot_id):
            continue
        info["entity"] = int(entity["id"])
        info["center"] = [pos[0], pos[1] + 0.25, pos[2]]
        if "energy" in info:
            energy, capacity = info["energy"].split("/")
            info["energy"], info["capacity"] = int(energy), int(capacity)
        info["pos"] = info["center"]
        if "target" in info:
            info["target"] = None if info["target"] == "none" else vec(info["target"])
        return info
    return None


def station_info(game, pos, side="up"):
    line = game.bc("robot", "station", pos[0], pos[1], pos[2], side)
    return fields(line)


def held_item(game):
    return fields(game.bc("robot", "held"))


def select_packed_robot(game):
    """Select the hotbar slot holding the dismantled (packed) robot item, if one is there."""
    hotbar = game.raw("inventory", timeout=30).get("hotbar") or []
    for entry in hotbar:
        if entry.get("item") == ROBOT and "bc_packed_robot" in (entry.get("components") or ""):
            game.select(str(entry["slot"] + 1))
            return entry
    return None


def pickup_packed_robot(game, timeout=40):
    """Follow the dropped packed robot item and pick it up.

    `EntityRobot.convertToItems` uses vanilla `spawnAtLocation`, whose ItemEntity has random
    horizontal velocity. A fixed spot beside the station can therefore miss a drop that bounced
    a block away; track the real item entity and stand in its pickup reach instead.
    """
    for _ in range(timeout):
        items = game.entities(32, "minecraft:item") or []
        target = None
        for entry in items:
            stack = entry.get("item") or {}
            if stack.get("item") == ROBOT and "bc_packed_robot" in (stack.get("components") or ""):
                target = entry
                break
        if target is None:
            packed = select_packed_robot(game)
            if packed is not None:
                return packed
            game.wait(1)
            continue
        x, _, z = target["pos"]
        # 判断整个人的碰撞箱。掉落物中心刚好在管道外，玩家仍可能卡在管内。
        # 沿用原有的开放侧拾取，按落点选择最近的一面。
        sx, sz = x, z
        half_width = 0.3
        if 4 - half_width < x < 5 + half_width and 4 - half_width < z < 5 + half_width:
            if abs(x - 4.5) > abs(z - 4.5):
                sx = 5.5 if x >= 4.5 else 3.5
            else:
                sz = 5.5 if z >= 4.5 else 3.5
        game.stand(sx, TOP, sz)
        game.wait(2)
        packed = select_packed_robot(game)
        if packed is not None:
            return packed
    return select_packed_robot(game)


def make_robot_item(game, board, energy, count=1):
    line = game.bc("robot", "item", board, energy)
    if count > 1:
        game.command(f"give @s {ROBOT} {count}")
    game.wait(4)
    return fields(line)


def aim_and_click_station(game, pos, side, checks, name, *, verify_hand=True):
    if verify_hand:
        item = STATION_ITEM if name == "place-station" else ROBOT
        server = game.command("data get entity @s SelectedItem")
        checks.that(f"{name}: 服务端手持 {item}",
                    any(f'id: "{item}"' in line for line in server), server)
    game.stand(pos[0] + 2.5, TOP, pos[2] + 0.5)
    game.look_at(station_click_point(pos, side))
    game.wait(2)
    cross = game.aimed_block()
    checks.that(f"{name}: crosshair is on the station's pipe",
                cross.get("pos") == list(pos), cross)
    game.click()


def spawn(game, pos, board="miner", energy=CAPACITY):
    line = game.bc("robot", "spawn", pos[0], pos[1], pos[2], board, energy)
    info = fields(line)
    if "id" in info:
        return int(info["id"])
    robots = robot_list(game)
    return int(robots[-1]["id"]) if robots else None


def cargo_of(game, id):
    line = game.bc("robot", "cargo", id)
    return fields(line)


def wait_for_robot(game, predicate, timeout=80):
    for _ in range(timeout):
        game.wait(1)
        value = predicate()
        if value:
            return value
    return None


def red_pixels(path):
    image = Image.open(path).convert("RGB")
    count, total = 0, 0
    for red, green, blue in image.getdata():
        if red > 80 and red > green * 2 and red > blue * 2:
            count += 1
            total += red
    return count, total


def differs(a, b, threshold=12, box=None):
    left, right = Image.open(a).convert("RGB"), Image.open(b).convert("RGB")
    if box is not None:
        left, right = left.crop(box), right.crop(box)
    diff = ImageChops.difference(left, right)
    changed = 0
    for pixel in diff.getdata():
        if max(pixel) > threshold:
            changed += 1
    return changed


# ---------------------------------------------------------------------------------------
# Parts
# ---------------------------------------------------------------------------------------

def place(game, checks):
    game.new_world("place")
    game.mode("survival") if hasattr(game, "mode") else game.command("gamemode survival")
    game.wait(4)
    station = (4, TOP, 4)
    # The station itself is placed with the real item on a pipe, not a debug command.
    game.set(station, PIPE)
    game.give(STATION_ITEM, 1, select=True)
    before_station = game.inventory().get(STATION_ITEM, 0)
    aim_and_click_station(game, station, "up", checks, "place-station")
    game.wait(6)
    checks.that("place: a real right click with the station item installed the station on the pipe",
                station_info(game, station).get("state") == "available"
                and game.inventory().get(STATION_ITEM, 0) == before_station - 1,
                (station_info(game, station), before_station, game.inventory()))
    checks.that("place: pipe station is available before any robot",
                station_info(game, station)["state"] == "available", station_info(game, station))
    make_robot_item(game, "miner", 50_000)
    game.select(ROBOT)
    before = game.inventory()
    aim_and_click_station(game, station, "up", checks, "place")
    game.wait(8)
    robots = robot_list(game)
    checks.that("place: a real right click put exactly one robot on the station",
                len(robots) == 1 and station_info(game, station)["state"] == "linked",
                (robots, station_info(game, station)))
    checks.that("place: the survival robot item was consumed once",
                game.inventory().get(ROBOT, 0) == before.get(ROBOT, 0) - 1,
                (before, game.inventory()))
    if not robots:
        return
    robot = robots[0]
    checks.that("place: placed robot keeps board, energy and name",
                robot["board"] == "miner" and robot["energy"] == 50_000
                and robot.get("name", "").split(".")[-1] == "miner", robot)
    game.bc("robot", "give", robot["id"], "minecraft:cobblestone", 7)
    game.wait(4)
    checks.that("place: cargo added before taking the robot back", cargo_of(game, robot["id"]).get("cobblestone") == "7",
                cargo_of(game, robot["id"]))
    # Refused second placement: occupied station, item must stay in hand and no second entity.
    make_robot_item(game, "carrier", 20_000)
    game.select(ROBOT)
    before_refused = game.inventory().get(ROBOT, 0)
    aim_and_click_station(game, station, "up", checks, "place-refused")
    game.wait(8)
    checks.that("place: a second item on an occupied station is refused without consuming it",
                len(robot_list(game)) == 1 and game.inventory().get(ROBOT, 0) == before_refused,
                (robot_list(game), before_refused, game.inventory()))
    # Retrieve with sneak + wrench on the robot entity, then pick the drop up.
    game.give(WRENCH, 1, select=True)
    game.stand(6.5, TOP, 4.5)
    robot = world_robot(game, robot_id=int(robot["id"]))
    game.look_at(robot["center"])
    game.wait(2)
    aimed = game.aimed_entity()
    checks.that("place: the crosshair is on the robot before the wrench click",
                aimed.get("id") == int(robot["entity"]), aimed)
    game.raw("key", "shift", "down", timeout=20)
    game.wait(2)
    # Sneaking lowers the eye by 0.35 blocks: aim again from the crouched eye and check the
    # crosshair is still on the robot before the wrench click.
    game.look_at(robot["center"])
    game.wait(2)
    aimed_sneak = game.aimed_entity()
    checks.that("place: the crosshair is on the robot while sneaking before the wrench click",
                aimed_sneak.get("id") == int(robot["entity"]), aimed_sneak)
    game.raw("mouse", "right", "click", timeout=30)
    game.wait(6)
    game.raw("key", "shift", "up", timeout=20)
    checks.that("place: shift+wrench removed the robot and freed the station",
                world_robot(game, robot_id=int(robot["id"])) is None
                and station_info(game, station)["state"] == "available",
                station_info(game, station))
    packed = pickup_packed_robot(game)
    checks.that("place: the dismantled robot item was picked up",
                packed is not None,
                game.raw("inventory", timeout=30).get("hotbar"))
    held = held_item(game)
    checks.that("place: the recovered robot item has the same board, energy, cargo and name",
                held.get("board") == "miner" and held.get("energy") == "50000"
                and held.get("cargo") == "cobblestone:7" and held.get("packed") == "1"
                and held.get("name", "").split(".")[-1] == "miner", held)
    aim_and_click_station(game, station, "up", checks, "place-again")
    game.wait(8)
    robots = robot_list(game)
    checks.that("place: putting the recovered item back restores the same docked robot",
                len(robots) == 1 and robots[0]["board"] == "miner" and robots[0]["energy"] == 50_000
                and cargo_of(game, robots[0]["id"]).get("cobblestone") == "7"
                and station_info(game, station)["state"] == "linked",
                (robots, station_info(game, station)))


def persist(game, checks):
    game.new_world("persist")
    station = (4, TOP, 4)
    setup_station(game, station, "up")
    # Docked robot via real item placement.
    make_robot_item(game, "miner", 60_000)
    game.command("gamemode survival")
    game.wait(2)
    game.select(ROBOT)
    aim_and_click_station(game, station, "up", checks, "persist-dock")
    game.wait(8)
    docked = single_robot(game, checks, "persist")
    game.bc("robot", "give", docked["id"], "minecraft:cobblestone", 5)
    # Moving robot: slow enough to still be in flight after the restart.
    moving_id = spawn(game, (-10, TOP, 2), "carrier", 40_000)
    game.bc("robot", "give", moving_id, "minecraft:stone", 3)
    game.bc("robot", "move", moving_id, 10.5, TOP + 0.5, 2.5, 0.04)
    # Zero-energy robot.
    zero_id = spawn(game, (0, TOP, 10), "picker", 0)
    game.bc("robot", "give", zero_id, "minecraft:dirt", 1)
    game.bc("robot", "sleep", zero_id, 1)
    game.wait(10)
    before = {int(r["id"]): r for r in robot_list(game)}
    pos_before = world_robot(game, robot_id=moving_id)["center"]
    checks.that("persist: three robots exist before quitting (moving, docked, zero)",
                len(before) == 3 and before.get(int(docked["id"])) and before.get(int(moving_id)) and before.get(int(zero_id)),
                before)
    # Quit and reopen the same world.
    game.raw("quit", timeout=30)
    game.wait_gone(60)
    game.start()
    game.open_world(game.worlds[-1])
    checks.that("persist: the client reopened the world", game.in_world(), game.status())
    after = {int(r["id"]): r for r in robot_list(game)}
    checks.that("persist: the same three robot ids came back, no duplicates",
                set(after) == set(before) and len(after) == 3, (sorted(before), sorted(after)))
    docked_after = after.get(int(docked["id"]), {})
    checks.that("persist: the docked robot kept energy, cargo, board and Linked station",
                docked_after.get("board") == "miner" and docked_after.get("energy") == 60_000
                and cargo_of(game, docked["id"]).get("cobblestone") == "5"
                and station_info(game, station)["state"] == "linked",
                (docked_after, station_info(game, station), cargo_of(game, docked["id"])))
    moving_after = after.get(int(moving_id), {})
    moving_pos = world_robot(game, robot_id=moving_id)["center"] if after.get(int(moving_id)) else None
    checks.that("persist: the moving robot came back in flight with its target and cargo",
                moving_after.get("board") == "carrier" and moving_after.get("energy") == 40_000
                and moving_after.get("asleep") == "0" and moving_after.get("target") not in (None, "none")
                and cargo_of(game, moving_id).get("stone") == "3"
                and moving_pos is not None and moving_pos[0] >= pos_before[0] - 0.05,
                (moving_after, moving_pos, cargo_of(game, moving_id)))
    zero_after = after.get(int(zero_id), {})
    checks.that("persist: the zero-energy robot stayed asleep with energy 0 and its cargo",
                zero_after.get("energy") == 0 and zero_after.get("asleep") == "1"
                and zero_after.get("board") == "picker" and cargo_of(game, zero_id).get("dirt") == "1",
                zero_after)


def nbt(game, checks):
    game.new_world("nbt")
    game.command("gamemode creative")
    game.wait(2)
    game.raw("fill", -8, TOP - 1, -8, 24, TOP - 1, 24, "minecraft:white_concrete", timeout=60)
    game.raw("fill", -8, TOP, -8, 24, TOP + 12, 24, "minecraft:air", timeout=60)
    game.raw("fill", -8, TOP, -8, 24, TOP + 8, -7, "minecraft:black_concrete", timeout=60)
    game.raw("time", 18000)
    game.stand(4.5, TOP, 9.5)
    game.raw("camera", "pose", 4.5, TOP + 0.5, 9.5, 180, 10, timeout=30)
    game.wait(4)
    rid = spawn(game, (4, TOP, 2), "miner", CAPACITY)
    game.bc("robot", "sleep", rid, 1)
    game.bc("robot", "give", rid, "minecraft:cobblestone", 5)
    game.wait(4)
    target = f"@e[type={ROBOT_KIND},limit=1]"
    asleep_shot = game.shot("wp26-nbt-asleep.png")
    asleep_red = red_pixels(asleep_shot)

    # A vanilla key through the real command: the robot and all its BCCE state must survive.
    reply = game.command(f"data merge entity {target} {{NoGravity:1b}}")
    game.wait(45)
    after_vanilla = robot_by_id(game, rid)
    checks.that("nbt: a vanilla /data merge leaves the robot, board, energy and cargo intact",
                after_vanilla is not None and after_vanilla["board"] == "miner"
                and after_vanilla["energy"] == CAPACITY and after_vanilla["asleep"] == "1"
                and cargo_of(game, rid).get("cobblestone") == "5",
                (reply, after_vanilla, cargo_of(game, rid)))

    # BCCE keys through the same command: board, battery and sleepy flag change; cargo and the
    # custom capacity stay, the synced view re-enables the red overlay.
    reply = game.command(
        f'data merge entity {target} '
        '{boardId:"buildcraft:boardRobotCarrier",asleep:0b,battery:{stored:50000},itemActive:1b}')
    game.wait(45)
    merged = robot_by_id(game, rid)
    awake_shot = game.shot("wp26-nbt-merged-awake.png")
    awake_red = red_pixels(awake_shot)
    checks.that("nbt: /data merge of BCCE keys changes board, energy, sleep and active flags, keeps cargo and capacity",
                merged is not None and merged["board"] == "carrier"
                and merged["energy"] == 50_000 and merged["capacity"] == CAPACITY
                and merged["asleep"] == "0" and merged["itemActive"] == "1"
                and cargo_of(game, rid).get("cobblestone") == "5",
                (reply, merged, cargo_of(game, rid)))
    checks.that("nbt: the synced view follows the merged sleep and energy (overlay appears)",
                asleep_red[0] == 0 and awake_red[0] > 0, (asleep_red, awake_red))

    # A partial merge of just the sleep flag keeps the board, energy, cargo and itemActive.
    reply = game.command(f"data merge entity {target} {{asleep:1b}}")
    game.wait(45)
    partial = robot_by_id(game, rid)
    sleep_shot = game.shot("wp26-nbt-partial-sleep.png")
    sleep_red = red_pixels(sleep_shot)
    checks.that("nbt: merging only asleep keeps the rest and hides the overlay",
                partial is not None and partial["asleep"] == "1" and partial["board"] == "carrier"
                and partial["energy"] == 50_000 and partial["itemActive"] == "1"
                and cargo_of(game, rid).get("cobblestone") == "5" and sleep_red[0] == 0,
                (reply, partial, cargo_of(game, rid), sleep_red))
    game.raw("camera", "off", timeout=30)
    game.wait(2)


def dimension(game, checks):
    game.new_world("dimension")
    station = (4, TOP, 4)
    setup_station(game, station, "up")
    docked = spawn(game, (4, TOP, 4), "miner", 70_000)
    game.bc("robot", "dock", docked, station[0], station[1], station[2], "up")
    game.bc("robot", "give", docked, "minecraft:cobblestone", 9)
    moving = spawn(game, (10, TOP, 4), "carrier", 50_000)
    game.bc("robot", "give", moving, "minecraft:stone", 4)
    game.bc("robot", "move", moving, 20.5, TOP + 0.5, 4.5, 0.05)
    game.wait(8)
    checks.that("dimension: overworld has the docked robot linked and the moving robot in flight",
                station_info(game, station).get("state") == "linked"
                and robot_by_id(game, moving).get("target") is not None
                and cargo_of(game, docked).get("cobblestone") == "9"
                and cargo_of(game, moving).get("stone") == "4",
                (station_info(game, station), robot_by_id(game, docked), robot_by_id(game, moving)))
    game.command("execute in minecraft:the_nether run forceload add 0 0")
    game.wait(10)
    game.command("execute in minecraft:the_nether run fill 0 68 0 4 68 4 minecraft:bedrock")
    game.command("execute in minecraft:the_nether run fill 0 69 0 4 75 4 minecraft:air")
    travel_docked = game.bc("robot", "travel", docked, "nether", 0.5, 69, 0.5)
    travel_moving = game.bc("robot", "travel", moving, "nether", 0.5, 69, 0.5)
    game.wait(45)
    nether_docked = robot_by_id(game, docked)
    nether_moving = robot_by_id(game, moving)
    push = game.bc("mj", "push", *station, "up", 1_000_000)
    checks.that("dimension: both robots survive the Nether trip with board, energy, cargo and ids",
                nether_docked is not None and nether_moving is not None
                and nether_docked["board"] == "miner" and nether_docked["energy"] == 70_000
                and nether_moving["board"] == "carrier" and nether_moving["energy"] == 50_000
                and cargo_of(game, docked).get("cobblestone") == "9"
                and cargo_of(game, moving).get("stone") == "4",
                (nether_docked, nether_moving, cargo_of(game, docked), cargo_of(game, moving)))
    checks.that("dimension: a robot in the Nether is not charged from its overworld station",
                fields(push).get("accepted") == "0",
                (push, station_info(game, station), travel_docked, travel_moving))
    checks.that("dimension: the overworld station still records its linked claim while the robot is away",
                station_info(game, station).get("state") == "linked", station_info(game, station))
    # EntityRef lookups and teleports see the host's current level; move the player to the Nether
    # (the real path) so the docked robot's own position can be observed there.
    game.command("execute in minecraft:the_nether run tp @s 2.5 69 2.5")
    game.hdb.loaded(300)
    game.wait(30)
    nether_world = world_robot(game, robot_id=docked)
    nether_pos = nether_world["center"] if nether_world else None
    checks.that("dimension: the docked robot in the Nether is not snapped to its overworld station",
                nether_pos is not None and abs(nether_pos[0] - 0.5) < 0.1
                and abs(nether_pos[1] - 69.25) < 0.1
                and abs(nether_pos[2] - 0.5) < 0.1,
                (nether_pos, nether_world))
    back_docked_cmd = game.bc("robot", "travel", docked, "overworld", 10.5, TOP, 4.5)
    back_moving_cmd = game.bc("robot", "travel", moving, "overworld", 10.5, TOP, 4.5)
    game.command("execute in minecraft:overworld run tp @s 4.5 200 9.5")
    game.hdb.loaded(300)
    game.wait(45)
    back = {int(robot["id"]): robot for robot in robot_list(game)}
    back_docked = back.get(docked)
    back_moving = back.get(moving)
    checks.that("dimension: returning to the overworld restores both robots with no duplicates or lost state",
                len(back) == 2 and back_docked is not None and back_moving is not None
                and back_docked["board"] == "miner" and back_docked["energy"] == 70_000
                and back_moving["board"] == "carrier" and back_moving["energy"] == 50_000
                and cargo_of(game, docked).get("cobblestone") == "9"
                and cargo_of(game, moving).get("stone") == "4",
                (sorted(back), back_docked, back_moving, back_docked_cmd, back_moving_cmd))
    center = (world_robot(game, robot_id=docked) or {}).get("center")
    checks.that("dimension: the returned docked robot snaps back to its main station and stays Linked",
                center is not None and abs(center[0] - 4.5) < 0.1 and abs(center[1] - (TOP + 1.0)) < 0.1
                and abs(center[2] - 4.5) < 0.1
                and station_info(game, station).get("state") == "linked",
                (center, station_info(game, station)))
    game.command("execute in minecraft:the_nether run forceload remove 0 0")


def chunk(game, checks):
    game.new_world("chunk")
    station = (0, TOP, 0)
    setup_station(game, station, "up")
    make_robot_item(game, "miner", 70_000)
    game.command("gamemode survival")
    game.wait(2)
    game.select(ROBOT)
    aim_and_click_station(game, station, "up", checks, "chunk-dock")
    game.wait(8)
    docked = single_robot(game, checks, "chunk")
    game.bc("robot", "give", docked["id"], "minecraft:cobblestone", 9)
    moving_id = spawn(game, (20, TOP, 0), "carrier", 50_000)
    game.bc("robot", "give", moving_id, "minecraft:stone", 4)
    game.bc("robot", "move", moving_id, 40.5, TOP + 0.5, 0.5, 0.05)
    game.wait(12)
    moving_before = world_robot(game, robot_id=moving_id)
    checks.that("chunk: moving robot was alive before walking away",
                moving_before is not None and moving_before["target"] is not None, moving_before)
    moving_id_robot = int(moving_before["id"])
    docked_id = int(docked["id"])
    # Walk far enough that the origin chunks really unload (render distance 4).
    game.raw("tp", 4000.5, TOP, 4000.5, timeout=30)
    game.wait(60)
    checks.that("chunk: the chunk has unloaded (no robots within the old area after leaving)",
                not game.entities(32, ROBOT_KIND),
                game.entities(32, ROBOT_KIND))
    game.raw("tp", 0.5, TOP, 6.5, timeout=30)
    game.hdb.loaded(300)
    game.wait(80)
    robots = {int(r["id"]): r for r in robot_list(game)}
    checks.that("chunk: both robots returned with the same robot ids and no duplicates",
                len(robots) == 2 and docked_id in robots and moving_id_robot in robots,
                sorted(robots))
    d = robots.get(docked_id, {})
    checks.that("chunk: the docked robot kept inventory, energy and Linked station",
                d.get("energy") == 70_000 and d.get("board") == "miner"
                and cargo_of(game, docked_id).get("cobblestone") == "9"
                and station_info(game, station)["state"] == "linked",
                (d, cargo_of(game, docked_id), station_info(game, station)))
    m = robots.get(moving_id_robot, {})
    checks.that("chunk: the moving robot kept inventory, energy, speed and target",
                m.get("energy") == 50_000 and m.get("board") == "carrier"
                and cargo_of(game, moving_id_robot).get("stone") == "4"
                and m.get("target") is not None,
                (m, cargo_of(game, moving_id_robot)))


def move(game, checks):
    game.new_world("move")
    game.raw("fill", -12, TOP - 1, -4, 20, TOP - 1, 8, "minecraft:white_concrete", timeout=60)
    game.raw("fill", -12, TOP, -4, 20, TOP + 8, 8, "minecraft:air", timeout=60)
    game.raw("fill", -12, TOP, -3, 20, TOP + 6, -2, "minecraft:black_concrete", timeout=60)
    game.raw("time", 18000)
    # A level camera looking at the line the robot flies along.
    game.stand(3.5, TOP, 6.5)
    game.raw("look", "180", "10", timeout=30)
    entity_id = spawn(game, (0, TOP, 0), "miner", CAPACITY)
    game.bc("robot", "sleep", entity_id, 0)
    game.wait(4)
    game.bc("robot", "move", entity_id, 12.5, TOP + 0.5, 0.5, STEP)
    samples = []
    for _ in range(12):
        game.wait(1)
        info = fields(game.bc("robot", "info", entity_id))
        if "pos" not in info or "time" not in info:
            break
        samples.append((int(info["time"]), vec(info["pos"])[0]))
    ticks = [tick for tick, _ in samples]
    xs = [x for _, x in samples]
    per_tick = [
        (xs[index + 1] - xs[index]) / (ticks[index + 1] - ticks[index])
        for index in range(len(samples) - 1)
        if ticks[index + 1] > ticks[index]
    ]
    checks.that("move: the server advances 0.15 blocks on each steady tick",
                len(per_tick) >= 5 and all(abs(step - STEP) < 0.002 for step in per_tick),
                {"per_tick": per_tick, "samples": samples})
    # Rapid screenshots while a second robot crosses the view: no jumps between frames.
    game.command(f"kill @e[type={ROBOT_KIND}]")
    game.command("kill @e[type=minecraft:item]")
    game.wait(25)
    background = Image.open(game.shot("wp26-move-bg.png")).convert("RGB")
    entity2 = spawn(game, (-5, TOP, 0), "miner", CAPACITY)
    game.bc("robot", "move", entity2, 12.5, TOP + 0.5, 0.5, STEP)
    game.wait(3)
    frames = []
    for index in range(12):
        frames.append(game.shot(f"wp26-move-{index:02d}.png", settle=False))
        time.sleep(0.04)

    def centroid(path):
        image = Image.open(path).convert("RGB")
        width, height = image.size
        points = []
        for y in range(300, 450):
            for x in range(width):
                a = image.getpixel((x, y))
                b = background.getpixel((x, y))
                if max(abs(a[channel] - b[channel]) for channel in range(3)) > 8:
                    points.append(x)
        return (sum(points) / len(points), len(points)) if points else (None, 0)

    centroids = [centroid(path) for path in frames]
    found = [(x, count) for x, count in centroids if x is not None and count > 20]
    deltas = [abs(found[i + 1][0] - found[i][0]) for i in range(len(found) - 1)]
    checks.that("move: consecutive screenshots show the robot at successive smooth positions",
                len(found) >= 3 and all(delta < 80 for delta in deltas)
                and max(x for x, _ in found) - min(x for x, _ in found) > 30,
                {"centroids": centroids, "deltas": deltas})


def power(game, checks):
    game.new_world("power")
    station = (4, TOP, 4)
    setup_station(game, station, "up")
    make_robot_item(game, "miner", 10_000)
    game.command("gamemode survival")
    game.wait(2)
    game.select(ROBOT)
    aim_and_click_station(game, station, "up", checks, "power")
    game.wait(8)
    robot = single_robot(game, checks, "power")
    rid = int(robot["id"])
    before = int(robot["energy"])
    line1 = game.bc("mj", "push", *station, "up", 25_000_000)
    game.wait(2)
    after1 = robot_by_id(game, rid)
    parsed1 = fields(line1)
    accepted1 = int(parsed1.get("accepted", -1))
    checks.that("power: one push is capped at 20 MJ and the source's accepted µMJ is recorded",
                accepted1 == 20_000_000, line1)
    checks.that("power: the robot's stored energy grew by accepted / 10000 units",
                after1 and after1["energy"] - before == accepted1 // MICRO_PER_UNIT,
                (before, after1, accepted1))
    before2 = after1["energy"] if after1 else 0
    line2 = game.bc("mj", "push", *station, "up", 5_000_000)
    game.wait(2)
    after2 = robot_by_id(game, rid)
    accepted2 = int(fields(line2).get("accepted", -1))
    checks.that("power: the second push's µMJ matches the robot's delta again",
                accepted2 == 5_000_000 and after2 and after2["energy"] - before2 == accepted2 // MICRO_PER_UNIT,
                (line2, before2, after2))
    # BCCE caps a single receive at 20 MJ/tick. Push until full and check each step against that
    # cap: the sum accepted equals the original room and the robot ends full.
    room = CAPACITY - (after2["energy"] if after2 else 0)
    remaining = room * MICRO_PER_UNIT
    total_accepted = 0
    steps = []
    after3 = after2
    for _ in range(60):
        if remaining == 0:
            break
        line = game.bc("mj", "push", *station, "up", 1_000_000_000)
        accepted = int(fields(line).get("accepted", -1))
        expected = min(remaining, 20_000_000)
        steps.append(accepted)
        total_accepted += accepted
        remaining -= accepted
        after3 = robot_by_id(game, rid)
        if accepted != expected:
            break
        if after3 is None or after3["energy"] != CAPACITY - remaining // MICRO_PER_UNIT:
            break
    checks.that("power: filling the robot respects the 20 MJ/tick cap and the total equals its room",
                after3 is not None and after3["energy"] == CAPACITY
                and total_accepted == room * MICRO_PER_UNIT and remaining == 0
                and all(accepted == min(room * MICRO_PER_UNIT - sum(steps[:index]), 20_000_000)
                        for index, accepted in enumerate(steps)),
                {"steps": steps, "room_micro": room * MICRO_PER_UNIT,
                 "total_accepted": total_accepted, "after": after3})


def abilities(game, checks):
    game.new_world("abilities")
    game.command("gamemode survival")
    game.wait(2)
    rid = spawn(game, (4, TOP, 2), "miner", 50_000)
    game.wait(4)

    def cap(*words):
        return fields(game.bc("robot", "cap", *words))

    def energy():
        info = world_robot(game, robot_id=rid)
        return info["energy"] if info else None

    # Four cargo slots, each capped at 64, merging same items before using an empty slot.
    items = cap("items", rid)
    checks.that("abilities: the robot exposes four empty cargo slots",
                items.get("size") == "4"
                and items.get("slots") == "0:empty,1:empty,2:empty,3:empty", items)
    put = cap("items", "put", rid, 0, "minecraft:stone", 64)
    checks.that("abilities: one cargo slot takes exactly 64 of an item", put.get("inserted") == "64", put)
    put = cap("items", "put", rid, 0, "minecraft:stone", 1)
    checks.that("abilities: a full cargo slot refuses a 65th item", put.get("inserted") == "0", put)
    put = cap("items", "putany", rid, "minecraft:stone", 130)
    items = cap("items", rid)
    checks.that("abilities: inserting 130 more fills the remaining three slots (64+64+2)",
                put.get("inserted") == "130"
                and items.get("slots")
                == "0:minecraft:stone:64,1:minecraft:stone:64,2:minecraft:stone:64,3:minecraft:stone:2",
                (put, items))
    put = cap("items", "putany", rid, "minecraft:cobblestone", 1)
    checks.that("abilities: no cargo slot takes another item once all four hold stone",
                put.get("inserted") == "0", put)
    put = cap("items", "put", rid, 3, "minecraft:cobblestone", 1)
    checks.that("abilities: an occupied slot refuses a different item", put.get("inserted") == "0", put)
    take = cap("items", "take", rid, 3, "minecraft:stone", 2)
    put = cap("items", "put", rid, 3, "minecraft:cobblestone", 64)
    checks.that("abilities: an emptied slot takes a different item",
                take.get("extracted") == "2" and put.get("inserted") == "64", (take, put))
    take = cap("items", "take", rid, 2, "minecraft:stone", 10)
    put = cap("items", "put", rid, 2, "minecraft:stone", 10)
    items = cap("items", rid)
    take_missing = cap("items", "take", rid, 0, "minecraft:diamond", 1)
    checks.that("abilities: taking and topping up a slot keeps the 64 limit and rejects a wrong item",
                take.get("extracted") == "10" and put.get("inserted") == "10"
                and take_missing.get("extracted") == "0"
                and items.get("slots")
                == "0:minecraft:stone:64,1:minecraft:stone:64,2:minecraft:stone:64,3:minecraft:cobblestone:64",
                (take, put, take_missing, items))

    # One 4000 mB tank, same fluid only, with fill/merge/drain.
    fluid = cap("fluid", rid)
    checks.that("abilities: the robot exposes one empty fluid tank",
                fluid.get("size") == "1" and fluid.get("amount") == "0" and fluid.get("held") == "empty",
                fluid)
    put = cap("fluid", "put", rid, "water", 3000)
    checks.that("abilities: the fluid tank takes 3000 mB of water", put.get("inserted") == "3000", put)
    put = cap("fluid", "put", rid, "water", 2000)
    checks.that("abilities: the 4000 mB tank takes only the remaining 1000 mB of water",
                put.get("inserted") == "1000", put)
    fluid = cap("fluid", rid)
    checks.that("abilities: the tank shows the full 4000 mB of water",
                fluid.get("amount") == "4000" and fluid.get("held") == "minecraft:water", fluid)
    put = cap("fluid", "put", rid, "lava", 100)
    take = cap("fluid", "take", rid, "lava", 100)
    checks.that("abilities: a full water tank refuses lava and will not drain lava",
                put.get("inserted") == "0" and take.get("extracted") == "0", (put, take))
    take = cap("fluid", "take", rid, "water", 1500)
    fluid = cap("fluid", rid)
    checks.that("abilities: draining 1500 mB leaves 2500 mB of water",
                take.get("extracted") == "1500" and fluid.get("amount") == "2500"
                and fluid.get("held") == "minecraft:water", (take, fluid))
    take = cap("fluid", "take", rid, "water", 99_999)
    fluid = cap("fluid", rid)
    checks.that("abilities: draining the rest empties the tank",
                take.get("extracted") == "2500" and fluid.get("amount") == "0"
                and fluid.get("held") == "empty", (take, fluid))
    put = cap("fluid", "put", rid, "lava", 4000)
    put_other = cap("fluid", "put", rid, "water", 10)
    take = cap("fluid", "take", rid, "lava", 4000)
    checks.that("abilities: an empty tank takes lava, refuses water and drains it again",
                put.get("inserted") == "4000" and put_other.get("inserted") == "0"
                and take.get("extracted") == "4000", (put, put_other, take))

    # FE: 1 MJ = 10 FE, 100 robot units = 1 MJ, capacity 1000 MJ = 10 000 FE.
    game.bc("robot", "battery", rid, 50_000)
    game.wait(2)
    fe = cap("fe", rid)
    checks.that("abilities: 50 000 robot units read as 5 000 of 10 000 FE",
                fe.get("amount") == "5000" and fe.get("capacity") == "10000", fe)
    put = cap("fe", "put", rid, 1000)
    checks.that("abilities: 1 000 FE becomes 10 000 robot units",
                put.get("inserted") == "1000" and energy() == 60_000, (put, energy()))
    put = cap("fe", "put", rid, 5000)
    checks.that("abilities: the FE insert is capped at the remaining 4 000 FE",
                put.get("inserted") == "4000" and energy() == 100_000, (put, energy()))
    put = cap("fe", "put", rid, 1)
    checks.that("abilities: a full robot refuses more FE", put.get("inserted") == "0", put)
    take = cap("fe", "take", rid, 200)
    checks.that("abilities: taking 200 FE removes 2 000 robot units",
                take.get("extracted") == "200" and energy() == 98_000, (take, energy()))
    take = cap("fe", "take", rid, 99_999)
    checks.that("abilities: taking more FE than stored stops at empty",
                take.get("extracted") == "9800" and energy() == 0, (take, energy()))

    # MJ: microMJ in and out, with the 1 unit = 10 000 microMJ granularity and BCCE remainder.
    mj = cap("mj", rid)
    checks.that("abilities: the robot's MJ capability starts at 0 / 1 000 MJ",
                mj.get("amount") == "0" and mj.get("capacity") == "1000000000"
                and mj.get("units") == "0/100000", mj)
    put = cap("mj", "put", rid, 1_234_567)
    mj = cap("mj", rid)
    checks.that("abilities: a fractional microMJ insert keeps BCCE's 123 units and remainder",
                put.get("inserted") == "1234567" and mj.get("units") == "123/100000", (put, mj))
    put = cap("mj", "put", rid, 100_000_000)
    mj = cap("mj", rid)
    checks.that("abilities: the next 100 MJ insert adds exactly 10 000 units",
                put.get("inserted") == "100000000" and mj.get("units") == "10123/100000", (put, mj))
    take = cap("mj", "take", rid, 1_000_000)
    mj = cap("mj", rid)
    checks.that("abilities: extracting 1 MJ removes 100 units",
                take.get("extracted") == "1000000" and mj.get("units") == "10023/100000", (take, mj))
    take = cap("mj", "take", rid, 999_999)
    mj = cap("mj", rid)
    checks.that("abilities: a microMJ extract rounds down to whole robot units",
                take.get("extracted") == "990000" and mj.get("units") == "9924/100000", (take, mj))


def cleanup(game, checks):
    game.new_world("cleanup")
    station = (4, TOP, 4)
    setup_station(game, station, "up")
    # Keep the block under the pipe unbreakable: the pickaxe keeps swinging one tick after the
    # pipe gives way, and a stone floor would drop a stray cobblestone into the count.
    game.set((station[0], TOP - 1, station[2]), "minecraft:bedrock")
    make_robot_item(game, "miner", 30_000)
    game.command("gamemode survival")
    game.wait(2)
    game.select(ROBOT)
    aim_and_click_station(game, station, "up", checks, "cleanup")
    game.wait(8)
    robot = single_robot(game, checks, "cleanup")
    game.bc("robot", "give", robot["id"], "minecraft:cobblestone", 6)
    game.wait(2)
    before_hold = game.holdings()
    # Break the pipe with a real pickaxe: pipe + station + robot + cargo drop.
    game.give("minecraft:diamond_pickaxe", 1, select=True)
    game.stand(6.5, TOP, 4.5)
    game.look_at([station[0] + 0.5, station[1] + 0.5, station[2] + 0.5])
    broke = game.mine(lambda: game.block(station) == "minecraft:air")
    game.wait(20)
    after_hold = game.holdings()
    checks.that("cleanup: breaking the pipe removed the pipe and the robot is still in the world",
                broke and robot_list(game) and station_info(game, station).get("state") in ("none", "", None),
                (broke, game.block(station), robot_list(game)))
    checks.that("cleanup: the pipe and station dropped exactly once",
                after_hold.get(PIPE_ITEM, 0) - before_hold.get(PIPE_ITEM, 0) == 1
                and after_hold.get(STATION_ITEM, 0) - before_hold.get(STATION_ITEM, 0) == 1,
                {"before": before_hold, "after": after_hold})
    registry = game.bc("robot", "registry")
    checks.that("cleanup: no station or resource reservation remains after the pipe broke",
                "stations=0" in registry and "resources=0" in registry, registry)
    robot = single_robot(game, checks, "unbound")
    before = game.holdings()
    game.command(f"kill @e[type={ROBOT_KIND}]")
    game.wait(20)
    after = game.holdings()
    checks.that("cleanup: killing the unbound robot drops one robot item and its six cargo",
                after.get(ROBOT, 0) - before.get(ROBOT, 0) == 1
                and after.get("minecraft:cobblestone", 0) - before.get("minecraft:cobblestone", 0) == 6,
                {"before": before, "after": after})
    # A station removed from a pipe leaves an unbound robot alive.
    setup_station(game, station, "up")
    make_robot_item(game, "miner", 30_000)
    game.select(ROBOT)
    aim_and_click_station(game, station, "up", checks, "cleanup-remove")
    game.wait(8)
    robot = single_robot(game, checks, "cleanup-remove")
    game.bc("plug", station[0], station[1], station[2], "up", "none")
    game.wait(6)
    registry = game.bc("robot", "registry")
    checks.that("cleanup: removing the station clears its binding without deleting the robot",
                robot_by_id(game, int(robot["id"])) is not None
                and station_info(game, station).get("state") in (None, "", "none")
                and "stations=0" in registry and "resources=0" in registry,
                registry)
    # Kill the robot: it drops as its packed item and leaves no registry entry.
    game.bc("robot", "give", robot["id"], "minecraft:dirt", 2)
    game.wait(2)
    before = game.holdings()
    game.command(f"kill @e[type={ROBOT_KIND}]")
    game.wait(20)
    after = game.holdings()
    checks.that("cleanup: killing the robot drops one robot item and its two dirt",
                after.get(ROBOT, 0) - before.get(ROBOT, 0) == 1
                and after.get("minecraft:dirt", 0) - before.get("minecraft:dirt", 0) == 2,
                {"before": before, "after": after})
    registry = game.bc("robot", "registry")
    checks.that("cleanup: killing the robot leaves no loaded id, station claim or resource",
                fields(registry).get("resources") == "0" and fields(registry).get("loaded") == "0", registry)


def damage(game, checks):
    game.new_world("damage")
    game.command("gamemode survival")
    game.wait(2)
    target = f"@e[type={ROBOT_KIND},limit=1]"

    def info(robot_id):
        return world_robot(game, robot_id=robot_id)

    def hit(amount, kind, by=None):
        words = ["damage", target, amount, kind] + (["by", by] if by else [])
        reply = game.command(" ".join(str(word) for word in words))
        if any("Only one entity is allowed" in line or "Unknown or incomplete" in line for line in reply):
            raise SystemExit(f"damage command did not run: {reply}")
        return reply

    def clear():
        game.command(f"kill @e[type={ROBOT_KIND}]")
        game.command("kill @e[type=minecraft:item]")
        game.command("kill @e[type=minecraft:zombie]")
        game.command("kill @e[type=minecraft:falling_block]")
        game.wait(6)

    # 1. Sources BCCE's hurt refuses: no causing entity, an Enemy and a FallingBlock.
    rid = spawn(game, (4, TOP, 2), "miner", 30_000)
    game.wait(4)
    before = info(rid)["energy"]
    hit(1, "minecraft:generic")
    game.wait(4)
    checks.that("damage: a hit with no causing entity is refused without draining the battery",
                info(rid)["energy"] == before and robot_by_id(game, rid) is not None, info(rid))
    game.raw("summon", "minecraft:zombie", 4.5, TOP + 1, 4.5, "{NoAI:1b,Silent:1b,Tags:[\"attacker\"]}", timeout=30)
    game.wait(2)
    hit(1, "minecraft:mob_attack", "@e[tag=attacker,limit=1]")
    game.wait(4)
    checks.that("damage: a hit whose causing entity is an Enemy is refused",
                info(rid)["energy"] == before, info(rid))
    game.command("kill @e[tag=attacker]")
    game.command(
        'summon minecraft:falling_block 4.5 ' + str(TOP + 2) + ' 2.5 '
        '{BlockState:{Name:"minecraft:sand"},NoGravity:1b,Time:1b,Tags:["attacker"]}')
    game.wait(2)
    hit(1, "minecraft:falling_block", "@e[tag=attacker,limit=1]")
    game.wait(4)
    checks.that("damage: a falling-block hit is refused",
                info(rid)["energy"] == before, info(rid))
    game.command("kill @e[tag=attacker]")
    # 2. A player hit drains 26 MJ (2600 internal units) per point of damage, every time.
    hit(1, "minecraft:player_attack", "@p")
    game.wait(4)
    mid = info(rid)
    checks.that("damage: one point of player damage drains 2600 internal units (26 MJ)",
                mid is not None and mid["energy"] == before - 2_600, (before, mid))
    hit(1, "minecraft:player_attack", "@p")
    game.wait(4)
    after = info(rid)
    checks.that("damage: a second hit is not blocked by an invulnerability window and robot health stays 1",
                after is not None and after["energy"] == before - 5_200, after)
    # 3. 2601 units survives with exactly 1 left.
    game.bc("robot", "battery", rid, 2_601)
    game.wait(2)
    hit(1, "minecraft:player_attack", "@p")
    game.wait(4)
    left = info(rid)
    checks.that("damage: stored - cost > 0 keeps the robot alive with the difference",
                left is not None and left["energy"] == 1, left)
    clear()
    # 4. A docked robot refuses every hit.
    station = (4, TOP, 4)
    setup_station(game, station, "up")
    make_robot_item(game, "miner", 30_000)
    game.select(ROBOT)
    aim_and_click_station(game, station, "up", checks, "damage-dock")
    game.wait(8)
    docked = single_robot(game, checks, "damage")
    hit(1, "minecraft:player_attack", "@p")
    game.wait(4)
    checks.that("damage: a docked robot refuses the hit and stays linked",
                robot_by_id(game, int(docked["id"]))["energy"] == 30_000
                and station_info(game, station)["state"] == "linked",
                (robot_by_id(game, int(docked["id"])), station_info(game, station)))
    clear()
    # 5. Wearing a diamond chestplate (defense 8) scales 2600 to 520, applied by a real click.
    rid = spawn(game, (4, TOP, 2), "miner", 30_000)
    game.wait(4)
    game.give("minecraft:diamond_chestplate", 1, select=True)
    game.stand(6.5, TOP, 2.5)
    game.look_at(info(rid)["center"])
    game.wait(2)
    aimed = game.aimed_entity()
    checks.that("damage: the crosshair is on the robot before wearing the chestplate",
                aimed.get("id") == int(info(rid)["entity"]), aimed)
    game.click()
    game.wait(4)
    worn = game.inventory().get("minecraft:diamond_chestplate", 0) == 0
    hit(1, "minecraft:player_attack", "@p")
    game.wait(4)
    armored = info(rid)
    checks.that("damage: a diamond chestplate scales the hit to 520 units and consumes the item",
                worn and armored is not None and armored["energy"] == 30_000 - 520,
                (worn, armored))
    # 6. Exactly enough armor-reduced energy: stored - energy == 0 converts to drops.
    game.bc("robot", "battery", rid, 520)
    game.bc("robot", "give", rid, "minecraft:stone", 3)
    game.wait(4)
    before = game.holdings()
    hit(1, "minecraft:player_attack", "@p")
    game.wait(20)
    after = game.holdings()
    checks.that("damage: an absorbed hit leaving exactly 0 converts the robot to its packed item, cargo and chestplate",
                robot_by_id(game, rid) is None
                and after.get(ROBOT, 0) - before.get(ROBOT, 0) == 1
                and after.get("minecraft:stone", 0) - before.get("minecraft:stone", 0) == 3
                and after.get("minecraft:diamond_chestplate", 0) - before.get("minecraft:diamond_chestplate", 0) == 1,
                {"before": before, "after": after, "robots": robot_list(game)})
    registry = game.bc("robot", "registry")
    checks.that("damage: the converted robot is gone from the registry",
                fields(registry).get("loaded") == "0" and fields(registry).get("resources") == "0", registry)
    # 7. Less than the hit cost (unarmored): also converts to drops, with no leftover claims.
    rid = spawn(game, (4, TOP, 2), "miner", 100)
    game.bc("robot", "give", rid, "minecraft:dirt", 2)
    game.wait(4)
    before = game.holdings()
    hit(1, "minecraft:player_attack", "@p")
    game.wait(20)
    after = game.holdings()
    checks.that("damage: a battery below the hit cost converts to the packed robot and its two dirt",
                robot_by_id(game, rid) is None
                and after.get(ROBOT, 0) - before.get(ROBOT, 0) == 1
                and after.get("minecraft:dirt", 0) - before.get("minecraft:dirt", 0) == 2,
                {"before": before, "after": after})
    clear()


def look(game, checks):
    game.new_world("look")
    game.command("gamemode creative")
    game.wait(2)
    # A dark closed stage: the bots are the only bright things in frame.
    game.raw("fill", -8, TOP - 1, -8, 24, TOP - 1, 24, "minecraft:white_concrete", timeout=60)
    game.raw("fill", -8, TOP, -8, 24, TOP + 12, 24, "minecraft:air", timeout=60)
    game.raw("fill", -8, TOP, -8, 24, TOP + 8, -7, "minecraft:black_concrete", timeout=60)
    game.raw("time", 18000)
    # A level side view: the camera stands at the robot's centre height (the 8x8x8 top
    # face is edge-on and invisible) and pitches down so the HUD crosshair lands below
    # the robot instead of on it.
    game.stand(4.5, TOP, 9.5)
    game.raw("camera", "pose", 4.5, TOP + 0.5, 9.5, 180, 10, timeout=30)
    game.wait(4)
    # Four directions of the same board.
    yaws = {"north": 180.0, "south": 0.0, "east": -90.0, "west": 90.0}
    robot_box = (600, 210, 680, 300)

    def clear_robot():
        # /kill drops the packed robot item, which floats and rotates at the robot's feet.
        # Clear the drops too so the stationary-frame and cargo comparisons see only the robot.
        game.command(f"kill @e[type={ROBOT_KIND}]")
        game.command("kill @e[type=minecraft:item]")
        game.wait(25)

    for name, yaw in yaws.items():
        rid = spawn(game, (4, TOP, 2), "miner", CAPACITY)
        game.bc("robot", "aim", rid, yaw, 0)
        game.wait(4)
        game.shot(f"wp26-look-dir-{name}.png")
        clear_robot()
    direction_pairs = {}
    for i, left in enumerate(yaws):
        for right in list(yaws)[i + 1:]:
            direction_pairs[f"{left}-{right}"] = differs(
                EVIDENCE / f"wp26-look-dir-{left}.png",
                EVIDENCE / f"wp26-look-dir-{right}.png", 8, robot_box)
    checks.that("look: the four rendered directions are distinct",
                all(value > 100 for value in direction_pairs.values()), direction_pairs)
    # Energy 0, 50%, 100% and asleep.
    for name, energy, asleep in (("empty", 0, 0), ("half", 50_000, 0), ("full", 100_000, 0), ("asleep", 100_000, 1)):
        rid = spawn(game, (4, TOP, 2), "miner", energy)
        game.bc("robot", "sleep", rid, asleep)
        game.wait(4)
        game.shot(f"wp26-look-energy-{name}.png")
        clear_robot()
    red_empty = red_pixels(EVIDENCE / "wp26-look-energy-empty.png")
    red_half = red_pixels(EVIDENCE / "wp26-look-energy-half.png")
    red_full = red_pixels(EVIDENCE / "wp26-look-energy-full.png")
    checks.that("look: overlays are absent at 0%, red overlay grows with charge, 50% is between 0 and 100%",
                red_empty[0] == 0 and red_half[0] > 0 and red_full[0] > 0
                and red_half[1] / max(1, red_half[0]) < red_full[1] / max(1, red_full[0]) * 0.75,
                {"empty": red_empty, "half": red_half, "full": red_full})
    red_sleep = red_pixels(EVIDENCE / "wp26-look-energy-asleep.png")
    checks.that("look: a sleeping robot draws no overlays", red_sleep[0] == 0, red_sleep)
    # Two board textures differ.
    for board in ("miner", "carrier"):
        rid = spawn(game, (4, TOP, 2), board, CAPACITY)
        game.bc("robot", "sleep", rid, 0)
        game.wait(4)
        game.shot(f"wp26-look-board-{board}.png")
        clear_robot()
    board_diff = differs(EVIDENCE / "wp26-look-board-miner.png", EVIDENCE / "wp26-look-board-carrier.png",
                         12, robot_box)
    checks.that("look: miner and carrier boards use different entity textures", board_diff > 500,
                {"changed_pixels": board_diff})
    # Cargo and wearables are not drawn (the BCCE RenderRobot draws only body + overlays).
    rid = spawn(game, (4, TOP, 2), "miner", CAPACITY)
    game.bc("robot", "sleep", rid, 0)
    game.wait(4)
    game.shot("wp26-look-cargo-empty.png")
    game.wait(4)
    game.shot("wp26-look-cargo-noop.png")
    noop_diff = differs(EVIDENCE / "wp26-look-cargo-empty.png", EVIDENCE / "wp26-look-cargo-noop.png", 8, robot_box)
    checks.that("look: two frames of the same stationary robot are pixel-identical",
                noop_diff == 0, {"changed_pixels": noop_diff})
    game.bc("robot", "give", rid, "minecraft:stone", 12)
    game.bc("robot", "give", rid, "minecraft:diamond_chestplate", 1)
    game.wait(4)
    game.shot("wp26-look-cargo-full.png")
    cargo_diff = differs(EVIDENCE / "wp26-look-cargo-empty.png", EVIDENCE / "wp26-look-cargo-full.png", 8, robot_box)
    checks.that("look: held cargo and wearables are not drawn by RenderRobot", cargo_diff == 0,
                {"changed_pixels": cargo_diff})
    clear_robot()
    # Station's four states: None (no station), Available, Reserved, Linked.
    station = (4, TOP, 1)
    game.set(station, PIPE)
    game.wait(4)
    game.shot("wp26-look-station-none.png")
    game.bc("plug", station[0], station[1], station[2], "up", STATION)
    game.wait(6)
    game.shot("wp26-look-station-available.png")
    rid = spawn(game, (4, TOP, 4), "miner", CAPACITY)
    game.bc("robot", "reserve", rid, station[0], station[1], station[2], "up")
    game.wait(6)
    game.shot("wp26-look-station-reserved.png")
    game.bc("robot", "dock", rid, station[0], station[1], station[2], "up")
    game.wait(6)
    game.shot("wp26-look-station-linked.png")
    station_shots = ["none", "available", "reserved", "linked"]
    pairs = {}
    for i, left in enumerate(station_shots):
        for right in station_shots[i + 1:]:
            pairs[f"{left}-{right}"] = differs(EVIDENCE / f"wp26-look-station-{left}.png",
                                               EVIDENCE / f"wp26-look-station-{right}.png", 8)
    checks.that("look: the station's four states are visually distinct",
                all(value > 100 for value in pairs.values()), pairs)
    baseline = BASELINE / "connected_pipes.png"
    texture = ROOT / "assets/buildcraftrobotics/textures/station/robot_station.png"
    palette_ok = False
    palette_detail = {"baseline": str(baseline), "texture": str(texture)}
    if baseline.exists() and texture.exists():
        source = Image.open(texture).convert("RGBA")
        colors = [pixel[:3] for pixel in source.getdata() if pixel[3] > 200]
        if colors:
            def near(image_path):
                image = Image.open(image_path).convert("RGB")
                wanted = set(colors[::max(1, len(colors) // 12)])
                return sum(1 for pixel in image.getdata()
                           if any(all(abs(pixel[channel] - want[channel]) <= 24 for channel in range(3))
                                  for want in wanted))
            ours = near(EVIDENCE / "wp26-look-station-available.png")
            base = near(baseline)
            palette_ok = ours > 40 and base > 40
            palette_detail.update({"ours": ours, "baseline_pixels": base})
    checks.that("look: the station pixels use BCCE's robot_station palette, also present in the baseline",
                palette_ok, palette_detail)
    game.raw("camera", "off", timeout=30)
    game.wait(2)


def perf(game, checks):
    game.new_world("perf")
    game.command("gamemode creative")
    game.wait(2)
    # 200 vanilla mobs in a loaded pen around the player.
    for index in range(200):
        x = -10 + (index % 20)
        z = -10 + (index // 20)
        game.raw("summon", "minecraft:pig", x + 0.5, TOP, z + 0.5, "{NoAI:1b,Silent:1b}", timeout=30)
    game.wait(40)
    pigs = [e for e in game.entities(64, "minecraft:pig") if e.get("type") in ("minecraft:pig", "pig")]
    checks.that("perf: 200 vanilla mobs are present", len(pigs) >= 190, len(pigs))

    def profile(ticks=200):
        game.bc("perf", ticks)
        game.wait(ticks + 10)
        line = game.bc("perf")
        report = {}
        for match in re.finditer(r"([\w:]+) calls=(\d+) total_ms=([\d.]+) mean_us=([\d.]+)", line):
            report[match[1]] = {
                "calls": int(match[2]),
                "total_ms": float(match[3]),
                "mean_us": float(match[4]),
                "ms_per_tick": float(match[3]) / ticks,
            }
        return {"ticks": ticks, "line": line, "report": report}

    baseline = profile()
    base_tick = baseline["report"].get("entity_tick_pre", {}).get("ms_per_tick")
    # 20 idle robots: same mobs, plus the mod's filtered entity_tick_pre path.
    for index in range(20):
        spawn(game, (-8 + index % 10, TOP, 2 + index // 10), "miner", CAPACITY)
    game.wait(10)
    with_robots = profile()
    robot_tick = with_robots["report"].get("entity_tick_pre", {}).get("ms_per_tick")
    extra = (robot_tick - base_tick) if base_tick is not None and robot_tick is not None else None
    checks.that("perf: 200 vanilla mobs, entity_tick_pre extra with 20 robots <= 0.3 ms/tick",
                base_tick is not None and robot_tick is not None and extra is not None and extra <= 0.3,
                {"baseline": baseline, "with_robots": with_robots, "extra_ms_per_tick": extra})
    game.command(f"kill @e[type={ROBOT_KIND}]")
    game.wait(10)
    # 20 moving robots in view.
    for index in range(20):
        x = -8 + index % 10
        z = 2 + index // 10
        rid = spawn(game, (x, TOP, z), "miner", CAPACITY)
        game.bc("robot", "move", rid, float(x) + 3.5, TOP + 0.5, float(z) + 0.5, 0.05)
    game.wait(10)
    moving = profile()
    bench = game.bench(5)
    stats = game.clocks(2)
    client_only = {"render_level_stage", "submit_custom_geometry", "client_tick_post", "gui_render_post"}
    # mob_despawn is the 200 vanilla pigs' hook, present identically in the baseline; the moving
    # robot claim is about the server hooks that scale with robots (entity_tick_pre and the
    # mod's per-level/per-block callbacks).
    vanilla_hooks = {"mob_despawn"}
    server_hooks = {
        name: value
        for name, value in moving["report"].items()
        if name not in client_only and name not in vanilla_hooks
    }
    server_total = sum(value["ms_per_tick"] for value in server_hooks.values())
    checks.that("perf: 20 moving robots' server hook total stays within 1.5 ms/tick",
                moving["report"].get("entity_tick_pre", {}).get("ms_per_tick") is not None
                and server_total <= 1.5,
                {"server_hooks_ms_per_tick": server_total, "hooks": server_hooks,
                 "profile": moving, "bench": bench, "clocks": stats, "load": game.load()})
    checks.that("perf: client frame time for 20 moving robots is recorded",
                bench["frames"] > 10 and bench["frame_p50_ms"] > 0,
                {"bench": bench, "load": game.load(), "uptime": os.getloadavg()})


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--task", default="wp26")
    parser.add_argument("--only", default="")
    parser.add_argument("--skip-reenter", action="store_true")
    args = parser.parse_args()
    EVIDENCE.mkdir(parents=True, exist_ok=True)
    wanted = [part for part in args.only.split(",") if part] or list(PARTS)
    for part in wanted:
        if part not in PARTS:
            raise SystemExit(f"unknown part {part!r}; choose from {','.join(PARTS)}")
    log = open(EVIDENCE / "commands.log", "a")
    game = Game(args.task, log)
    checks = Checks(game)
    try:
        game.start()
        for part in wanted:
            if part == "persist" and args.skip_reenter:
                continue
            {"place": place, "persist": persist, "chunk": chunk, "nbt": nbt,
             "dimension": dimension, "move": move, "power": power, "abilities": abilities,
             "cleanup": cleanup, "damage": damage, "look": look, "perf": perf}[part](game, checks)
    finally:
        try:
            game.delete_worlds()
        except SOCKET_ERRORS:
            pass
        game.stop()
        log.close()
    summary = {
        "task": args.task,
        "parts": wanted,
        "checks": checks.results,
        "failed": len(checks.failed()),
        "total": len(checks.results),
    }
    (EVIDENCE / "summary.json").write_text(json.dumps(summary, ensure_ascii=False, indent=2) + "\n")
    print(f"{len(checks.results) - len(checks.failed())}/{len(checks.results)} checks passed", flush=True)
    return 1 if checks.failed() else 0


if __name__ == "__main__":
    raise SystemExit(main())
