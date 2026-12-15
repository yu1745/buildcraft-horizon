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

EVIDENCE = ROOT / "evidence" / "wp17"
BCCE_HEAT = ROOT.parent / "ui-baseline" / "bcce" / "heat_exchange"
DISTILLER = "buildcraftfactory:distiller"
ENGINE = "buildcraftcore:engine"
HEAT = "buildcraftfactory:heat_exchange"
PIPE = "buildcrafttransport:pipe_holder"
TOP = 64
PARTS = ("split", "recipes", "ramp", "refund", "faces", "hand", "drop", "persist",
         "heat_structure", "heat_flows", "heat_balance", "heat_faces",
         "heat_hand", "heat_slots_menu", "heat_rotate", "heat_drop",
         "heat_output", "heat_owner", "heat_persist", "refinery", "refinery_pipe", "perf",
         "gui", "advancement", "world_render", "txn", "stop_dimensions")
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
        self.window = (960, 540)
        self.scale = None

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
        if self.scale is not None:
            options = self.dir / "options.txt"
            lines = options.read_text().splitlines() if options.exists() else []
            lines = [line for line in lines if not line.startswith("guiScale:")] + [f"guiScale:{self.scale}"]
            options.write_text("\n".join(lines) + "\n")
        self.output = open(EVIDENCE / "client.log", "a")
        self.process = subprocess.Popen(
            [str(ROOT / "scripts" / "run.sh"), self.task, "--no-pause"],
            stdout=self.output, stderr=subprocess.STDOUT, start_new_session=True,
            env=dict(os.environ, BC_WIDTH=str(self.window[0]), BC_HEIGHT=str(self.window[1])))
        (EVIDENCE / "client.pid").write_text(f"{self.process.pid}\n")
        self.hdb.ready(120)
        for key, value in (("tutorialStep", "none"), ("chatVisibility", "2"), ("enableVsync", "false"),
                           ("maxFps", "260"), ("inactivityFpsLimit", "minimized"), ("lang", "en_us")):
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

    def state(self):
        return self.raw("state", timeout=30)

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
        self.command("gamerule spawn_mobs false")
        self.command("time set day")
        self.command("weather clear")
        self.command("gamerule advance_weather false")
        self.command("gamerule advance_time false")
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

    def open_world(self, name):
        if self.in_world():
            self.title()
        self.raw("open", name, 0, "creative", timeout=120)
        self.hdb.loaded(300)
        self.wait(10)

    def set(self, pos, block):
        self.raw("setblock", *pos, block, timeout=30)
        self.wait(2)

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
                self.wait(4)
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

    def block(self, pos):
        return self.raw("getblock", *pos, timeout=30)["block"]

    def give(self, item, count=1, select=True):
        self.raw("give", item, count, timeout=30)
        self.wait(4)
        if select:
            self.raw("select", item, timeout=30)
            self.wait(4)

    def look_at(self, point):
        player = self.state()["player"]
        eye = player.get("eye")
        if eye is None:
            eye = [player["position"][0], player["position"][1] + 1.62, player["position"][2]]
        dx, dy, dz = (point[axis] - eye[axis] for axis in range(3))
        yaw = math.degrees(math.atan2(-dx, dz))
        pitch = -math.degrees(math.atan2(dy, math.hypot(dx, dz)))
        self.raw("look", f"{yaw:.4f}", f"{pitch:.4f}", timeout=30)

    def camera(self, at, point):
        dx, dy, dz = (point[axis] - at[axis] for axis in range(3))
        yaw = math.degrees(math.atan2(-dx, dz))
        pitch = -math.degrees(math.atan2(dy, math.hypot(dx, dz)))
        self.raw("camera", "pose", *at, f"{yaw:.4f}", f"{pitch:.4f}", timeout=30)
        self.wait(4)

    def camera_off(self):
        self.raw("camera", "off", timeout=30)
        self.wait(2)

    def aim(self, pos):
        self.look_at([pos[axis] + 0.5 for axis in range(3)])
        self.wait(2)
        return (self.state().get("looking_at") or {}).get("block") or {}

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

    def aimed(self, name, pos):
        cross = self.game.aim(pos)
        self.that(name, cross.get("pos") == list(pos), f"crosshair={cross}")
        return cross.get("pos") == list(pos)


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
    line = game.command(f"bc distiller {pos[0]} {pos[1]} {pos[2]}")[0]
    fields = dict(re.findall(r"(\w+)=([^\s]+)", line))
    return {
        "battery": int(fields["battery"]),
        "distill_power": int(fields["distill_power"]),
        "pending": int(fields["pending"]),
        "recipe": fields["recipe"],
        "has_work": fields.get("has_work") == "1",
        "active": fields.get("active") == "1",
        "average": int(fields.get("average", 0)),
        "time": int(fields.get("time", 0)),
    }


def ramped_power(maximum, stored, capacity=1_024_000_000, fraction=0.5):
    if maximum <= 0:
        return 0
    denominator = max(1, int(capacity * fraction))
    if stored >= denominator or maximum >= max(0, denominator - stored):
        return maximum
    return maximum * (stored + maximum) // denominator


def simulate_distiller(battery, progress, ticks, required=32_000_000):
    pending, input_mb = 0, 8
    for _ in range(ticks):
        refund = min(max(0, 1_024_000_000 - battery), pending)
        battery += refund
        pending -= refund
        if input_mb >= 8:
            paid = min(battery, ramped_power(6_000_000, battery))
            battery -= paid
            progress += paid
            if progress >= required:
                progress -= required
                input_mb -= 8
        else:
            pending += progress
            progress = 0
        refund = min(max(0, 1_024_000_000 - battery), pending)
        battery += refund
        pending -= refund
    return battery, progress, pending


def set_energy(game, pos, micro):
    game.command(f"bc distiller energy {pos[0]} {pos[1]} {pos[2]} {micro}")


def set_tank(game, pos, tank, fluid, amount):
    game.command(f"bc distiller tank {pos[0]} {pos[1]} {pos[2]} {tank} {fluid} {amount}")


def heat_info(game, pos):
    line = game.command(f"bc heat {pos[0]} {pos[1]} {pos[2]}")[0]
    fields = dict(re.findall(r"(\w+)=([^\s]+)", line))

    def tank(value):
        if value == "empty":
            return None
        fluid, amount = value.rsplit(":", 1)
        return fluid, int(amount)

    visible = fields.get("visible", "0/0/0/0").split("/")
    return {
        "section": fields["section"],
        "facing": fields["facing"],
        "part": fields["part"],
        "middle_count": int(fields["middle_count"]),
        "end": fields["end"],
        "has_end": fields["has_end"] == "1",
        "progress": int(fields["progress"]),
        "state": int(fields["state"]),
        "coolant": int(fields["coolant"]),
        "heatant": int(fields["heatant"]),
        "owner": fields["owner"],
        "input": tank(fields["input"]),
        "output": tank(fields["output"]),
        "end_input": tank(fields.get("end_input", "empty")),
        "end_output": tank(fields.get("end_output", "empty")),
        "unloads": int(fields["unloads"]),
        "visible": tuple(int(part) for part in visible),
        "time": int(fields["time"]),
    }


def heat_slots(game, pos):
    line = game.command(f"bc heat slots {pos[0]} {pos[1]} {pos[2]}")[0]
    return {key: int(value) for key, value in re.findall(r"(\w+)=(-?\d+)", line)}


def set_heat_tank(game, pos, which, fluid, amount):
    line = game.bc("heat", "tank", pos[0], pos[1], pos[2], which, fluid, amount)
    match = re.search(r"time=(\d+)", line)
    return int(match.group(1)) if match else None


def set_heat_progress(game, pos, progress, state):
    game.command(f"bc heat progress {pos[0]} {pos[1]} {pos[2]} {progress} {state}")


def chain_positions(start, facing, length):
    step = {
        "north": (-1, 0),
        "east": (0, -1),
        "south": (1, 0),
        "west": (0, 1),
    }[facing]
    return [(start[0] + step[0] * index, start[1], start[2] + step[1] * index) for index in range(length)]


def make_heat_chain(game, start, facing, length):
    positions = chain_positions(start, facing, length)
    for pos in positions:
        game.set(pos, f"{HEAT}[facing={facing}]")
    game.wait(6)
    return positions


def heat_state_string(state):
    return (state["input"][1] if state["input"] else 0,
            state["output"][1] if state["output"] else 0)


def ui_widgets(game):
    return {widget["id"]: widget for widget in game.raw("ui", timeout=30)["widgets"]}


def carried_item(game):
    carried = game.raw("menu", timeout=30).get("carried")
    if not carried:
        return None
    return carried.get("item"), carried.get("count", 0)


def advancement_state(game):
    text = "\n".join(game.command("bc advancement"))
    granted, _, saved = text.partition(" saved=")
    return granted, json.loads(saved) if saved.strip() else {}


def advancement(game, checks):
    """The two refinery advancements: the inventory trigger fires, and what MODERN cannot award."""
    game.new_world("advancement")
    game.command("clear @s")
    game.wait(5)
    before, _ = advancement_state(game)
    checks.that("advancement: neither refinery advancement is granted on a fresh player",
                "heating_and_distilling" not in before
                and "refine_and_redefine" not in before, before)

    game.give(DISTILLER)
    game.wait(5)
    one, saved = advancement_state(game)
    checks.that("advancement: a distiller alone does not award heating_and_distilling",
                "buildcraftfactory:heating_and_distilling" not in saved, saved)

    game.give(HEAT)
    game.wait(5)
    both, saved = advancement_state(game)
    heating = saved.get("buildcraftfactory:heating_and_distilling")
    checks.that("advancement: holding the distiller and heat exchanger awards heating_and_distilling",
                heating is not None and heating.get("done") is True
                and "has_refinery_setup" in heating.get("criteria", {})
                and "buildcraftfactory:heating_and_distilling/has_refinery_setup" in both,
                {"granted": both, "entry": heating})

    products = ["oil", "oil_residue", "oil_heavy", "oil_dense", "oil_distilled",
                "fuel_dense", "fuel_mixed_heavy", "fuel_light", "fuel_mixed_light",
                "fuel_gaseous"]
    game.command("clear @s")
    game.wait(5)
    game.give("buildcraftenergy:oil_bucket", select=False)
    game.wait(10)
    one_bucket, saved = advancement_state(game)
    refine = saved.get("buildcraftenergy:refine_and_redefine")
    one_criteria = (refine or {}).get("criteria", {})
    checks.that("advancement: one bucket grants its own criterion but not refine_and_redefine",
                "oil_cool_bucket" in one_criteria and "classic_oil_seen" in one_criteria
                and "has_all_oil_products" not in one_criteria
                and refine is not None and refine.get("done") is False,
                {"criteria": sorted(one_criteria), "done": refine.get("done") if refine else None})
    for product in products[1:-1]:
        game.give(f"buildcraftenergy:{product}_bucket", select=False)
    game.wait(5)
    _, saved = advancement_state(game)
    partial = saved["buildcraftenergy:refine_and_redefine"]
    checks.that("advancement: nine buckets still lack gaseous fuel and do not finish the advancement",
                partial["done"] is False
                and all(f"{product}_cool_bucket" in partial["criteria"] for product in products[:-1])
                and "fuel_gaseous_cool_bucket" not in partial["criteria"]
                and "has_all_oil_products" not in partial["criteria"], partial)
    game.give(f"buildcraftenergy:{products[-1]}_bucket", select=False)
    game.wait(10)
    after, saved = advancement_state(game)
    refine = saved.get("buildcraftenergy:refine_and_redefine")
    criteria = (refine or {}).get("criteria", {})
    wanted = ["has_all_oil_products", "classic_oil_seen"] + [
        f"{product}_cool_bucket" for product in products
    ]
    checks.that("advancement: holding every oil and fuel bucket grants the inventory_changed criteria",
                refine is not None and all(name in criteria for name in wanted),
                {"criteria": sorted(criteria), "missing": [name for name in wanted if name not in criteria]})
    checks.that("advancement: all ten buckets complete refine_and_redefine; code_trigger stays impossible",
                refine is not None and refine.get("done") is True
                and "code_trigger" not in criteria,
                {"done": refine.get("done") if refine else None, "criteria": sorted(criteria)})
    return game.worlds[-1]


def crop_match(first, second, box, tolerance=24):
    a = picture(first).crop(box)
    b = picture(second).crop(box)
    total = a.width * a.height
    same = 0
    for pa, pb in zip(a.getdata(), b.getdata()):
        if max(abs(pa[i] - pb[i]) for i in range(3)) <= tolerance:
            same += 1
    return same / total, total


def pure_red_mask(image, box=(500, 240, 780, 500)):
    """Pixels of BCCE's distiller texture (127,0,0 shaded), excluding the tinted capture frame."""
    crop = image.crop(box)
    mask = Image.new("L", crop.size)
    for y in range(crop.height):
        for x in range(crop.width):
            r, g, b = crop.getpixel((x, y))
            if r > 40 and g < 8 and b < 8:
                mask.putpixel((x, y), 255)
    return mask


def inner_pattern(mask, margin=0.2, size=96):
    bbox = mask.getbbox()
    if bbox is None:
        return None, None
    cropped = mask.crop(bbox)
    width, height = cropped.size
    dx, dy = int(width * margin), int(height * margin)
    inner = cropped.crop((dx, dy, width - dx, height - dy)).resize((size, size), Image.NEAREST)
    return inner, bbox


def mask_iou(first, second):
    inter = sum(1 for a, b in zip(first.getdata(), second.getdata()) if a and b)
    union = sum(1 for a, b in zip(first.getdata(), second.getdata()) if a or b)
    return inter / union if union else 0.0


def wait_heat_state(game, pos, state, limit=200):
    for _ in range(limit):
        info = heat_info(game, pos)
        if info["state"] == state:
            return info
        game.wait(2)
    return heat_info(game, pos)


def world_render(game, checks):
    """Distiller and heat exchanger in the world, against BCCE's world baseline and textures."""
    game.title()
    game.stop()
    game.window = (1280, 720)
    game.scale = 2
    game.start()
    game.new_world("render")
    game.command("clear @s")
    game.raw("command", "gamemode creative", timeout=30)
    try:
        game.raw("options-set", "fov", 70, timeout=20)
        game.raw("key", "f1", "tap", timeout=20)
    except SOCKET_ERRORS:
        pass
    game.raw("fill", -40, TOP - 1, -40, 40, TOP - 1, 40, "minecraft:stone", timeout=60)
    game.raw("fill", -40, TOP, -40, 40, TOP + 14, 40, "minecraft:air", timeout=60)
    game.wait(10)

    # --- Distiller: the baseline pose (0,64,0) from (0.5,64,4.5), yaw 180, pitch 15.6 ---
    distiller = (0, TOP, 0)
    game.set(distiller, f"{DISTILLER}[facing=north]")
    clear_distiller(game, distiller)
    set_energy(game, distiller, 0)
    game.stand(0, TOP, 4)
    game.look_at([0.5, TOP + 0.5, 0.5])
    game.wait(10)
    baseline = game.shot("distiller-baseline.png")
    # BCCE's world capture loop shot each block before its update arrived, so the image named
    # distiller.png holds the pump and the distiller is in laser.png. The distiller texture
    # (127,0,0) is the only pure-red content, while the capture's targeting frame is tinted
    # (g,b about 24), so the pure-red mask isolates the block itself.
    world_dir = ROOT.parent / "ui-baseline" / "bcce" / "world"
    labeled_distiller = picture(world_dir / "distiller.png")
    actual_distiller = picture(world_dir / "laser.png")
    labeled_mask = pure_red_mask(labeled_distiller)
    actual_mask = pure_red_mask(actual_distiller)
    labeled_red = sum(1 for value in labeled_mask.getdata() if value)
    actual_red = sum(1 for value in actual_mask.getdata() if value)
    checks.that("render: BCCE's world baseline images lag one block; laser.png is the distiller",
                labeled_red == 0 and actual_red > 4000,
                {"distiller_png_pure_red": labeled_red, "laser_png_pure_red": actual_red})
    ours_mask = pure_red_mask(picture(baseline))
    ours_red = sum(1 for value in ours_mask.getdata() if value)
    ours_inner, ours_box = inner_pattern(ours_mask)
    base_inner, base_box = inner_pattern(actual_mask)
    inner_iou = mask_iou(ours_inner, base_inner) if ours_inner and base_inner else 0.0
    if ours_inner and base_inner:
        compare = Image.new("L", (192, 96))
        compare.paste(ours_inner, (0, 0))
        compare.paste(base_inner, (96, 0))
        compare.resize((576, 288), Image.NEAREST).save(EVIDENCE / "distiller-baseline-mask-compare.png")
    checks.that(f"render: the empty distiller's inner shell matches BCCE's distiller (IoU {inner_iou:.3f})",
                ours_red > 4000 and inner_iou >= 0.55,
                {"ours_red": ours_red, "ours_box": ours_box, "baseline_box": base_box,
                 "inner_iou": inner_iou, "baseline_file": "ui-baseline/bcce/world/laser.png"})

    # Four facings from one fixed camera, and the three tank levels.
    game.camera((3.5, TOP + 2.0, 5.5), (0.5, TOP + 0.7, 0.5))
    facing_shots = {}
    for facing in ("north", "east", "south", "west"):
        game.set(distiller, f"{DISTILLER}[facing={facing}]")
        game.wait(6)
        facing_shots[facing] = game.shot(f"distiller-facing-{facing}.png")
    pairs = {}
    names = list(facing_shots)
    for i, left in enumerate(names):
        for right in names[i + 1:]:
            pairs[f"{left}-{right}"] = changed_pixels(facing_shots[left], facing_shots[right])[0]
    checks.that("render: the distiller's four facings draw differently",
                all(count > 2000 for count in pairs.values()), pairs)

    # Idle empty reference at facing north.
    game.set(distiller, f"{DISTILLER}[facing=north]")
    clear_distiller(game, distiller)
    set_energy(game, distiller, 0)
    game.wait(20)
    empty = game.shot("distiller-idle-empty.png")

    # One tank at a time: input, gas output, liquid output.
    tank_shots = {}
    for name, fluid, amount in (
        ("in", "oil", 3000),
        ("gasOut", "fuel_gaseous", 3000),
        ("liquidOut", "oil_heavy", 3000),
    ):
        clear_distiller(game, distiller)
        set_energy(game, distiller, 0)
        set_tank(game, distiller, name, fluid, amount)
        game.wait(30)
        tank_shots[name] = game.shot(f"distiller-tank-{name}.png")
    tank_diffs = {
        name: changed_pixels(empty, shot, (520, 240, 760, 480))[0]
        for name, shot in tank_shots.items()
    }
    checks.that("render: filling each of the distiller's three tanks draws fluid in its own box",
                all(count > 150 for count in tank_diffs.values()), tank_diffs)
    checks.that("render: the gas output hangs from the top, unlike the liquid output",
                changed_pixels(tank_shots["gasOut"], tank_shots["liquidOut"])[0] > 150,
                changed_pixels(tank_shots["gasOut"], tank_shots["liquidOut"]))

    # Working: powered with oil, the power bars move between frames and active is reported.
    clear_distiller(game, distiller)
    set_energy(game, distiller, 1_024_000_000)
    set_tank(game, distiller, "in", "oil", 2000)
    game.wait(45)
    state = machine_state(game, distiller)
    active_a = game.shot("distiller-active-a.png")
    game.wait(5)
    active_b = game.shot("distiller-active-b.png")
    active_diff = changed_pixels(active_a, active_b, (520, 240, 760, 480))[0]
    checks.that("render: a powered distiller is active and its power bars move between frames",
                state["active"] and state["average"] >= 1_000_000
                and state["battery"] < 1_024_000_000 and active_diff > 20,
                {"state": state, "changed": active_diff})

    # --- Heat exchanger: one north/south and one east/west chain, from a fixed camera ---
    game.set(distiller, "minecraft:air")
    north = make_heat_chain(game, (4, TOP, 0), "north", 3)
    east = make_heat_chain(game, (8, TOP, 4), "east", 3)
    north_start, north_end = north[0], north[-1]
    east_start, east_end = east[0], east[-1]
    north_cam = ((4.5, TOP + 3.2, 6.5), (3.5, TOP + 0.5, 0.5))
    east_cam = ((11.5, TOP + 3.2, 3.0), (8.5, TOP + 0.5, 3.5))

    game.camera(*north_cam)
    north_idle = game.shot("heat-idle-north.png")
    game.camera(*east_cam)
    east_idle = game.shot("heat-idle-east.png")
    checks.that("render: the two heat exchanger axes draw differently",
                changed_pixels(north_idle, east_idle)[0] > 2000,
                changed_pixels(north_idle, east_idle))

    # Preparing (state 1): oil heating + oil_heat_2 cooling.
    for start, end in ((north_start, north_end), (east_start, east_end)):
        set_heat_tank(game, start, "input", "oil", 1800)
        set_heat_tank(game, start, "output", "empty", 0)
        set_heat_tank(game, end, "input", "oil_heat_2", 1800)
        set_heat_tank(game, end, "output", "empty", 0)
    game.wait(10)
    north_prep_state = heat_info(game, north_start)
    east_prep_state = heat_info(game, east_start)
    game.camera(*north_cam)
    north_prep = game.shot("heat-preparing-north.png")
    game.camera(*east_cam)
    east_prep = game.shot("heat-preparing-east.png")
    checks.that("render: both heat exchanger chains reach PREPARING with fluid in both inputs",
                north_prep_state["state"] == 1 and north_prep_state["progress"] < 120
                and east_prep_state["state"] == 1,
                {"north": north_prep_state, "east": east_prep_state})
    checks.that("render: PREPARING draws the flow strips between Start and End",
                changed_pixels(north_idle, north_prep, (300, 250, 980, 500))[0] > 150
                and changed_pixels(east_idle, east_prep, (300, 250, 980, 500))[0] > 150,
                {"north": changed_pixels(north_idle, north_prep, (300, 250, 980, 500)),
                 "east": changed_pixels(east_idle, east_prep, (300, 250, 980, 500))})

    # Running (state 2): wait through the 120-tick warm-up, check flow and animation.
    north_running = wait_heat_state(game, north_start, 2, limit=90)
    east_running = heat_info(game, east_start)
    game.camera(*north_cam)
    north_run_a = game.shot("heat-running-north-a.png")
    game.wait(5)
    north_run_b = game.shot("heat-running-north-b.png")
    game.camera(*east_cam)
    east_run = game.shot("heat-running-east.png")
    checks.that("render: both chains reach RUNNING and consume both inputs",
                north_running["state"] == 2 and east_running["state"] in (1, 2)
                and (north_running["input"][1] if north_running["input"] else 0) < 1800
                and (north_running["end_input"][1] if north_running["end_input"] else 0) < 1800,
                {"north": north_running, "east": east_running})
    checks.that("render: the RUNNING flow strips move between frames",
                changed_pixels(north_run_a, north_run_b, (300, 250, 980, 500))[0] > 20,
                changed_pixels(north_run_a, north_run_b, (300, 250, 980, 500)))
    checks.that("render: RUNNING differs from PREPARING on both axes",
                changed_pixels(north_prep, north_run_a, (300, 250, 980, 500))[0] > 50
                and changed_pixels(east_prep, east_run, (300, 250, 980, 500))[0] > 50,
                {"north": changed_pixels(north_prep, north_run_a, (300, 250, 980, 500)),
                 "east": changed_pixels(east_prep, east_run, (300, 250, 980, 500))})

    # Steam/smoke: a chain with water heating and lava cooling, viewed from the Start's
    # clockwise side and above the End. Particles are client-side and move between frames.
    steam = make_heat_chain(game, (-6, TOP, 0), "north", 3)
    steam_start, steam_end = steam[0], steam[-1]
    set_heat_tank(game, steam_start, "input", "empty", 0)
    set_heat_tank(game, steam_end, "input", "empty", 0)
    set_heat_tank(game, steam_start, "output", "empty", 0)
    set_heat_tank(game, steam_end, "output", "empty", 0)
    smoke_cam = (
        (steam_start[0] + 2.4, TOP + 1.6, steam_start[2] + 2.2),
        (steam_start[0] + 0.6, TOP + 0.7, steam_start[2] + 0.5),
    )
    cloud_cam = (
        (steam_end[0] + 0.5, TOP + 3.2, steam_end[2] + 3.2),
        (steam_end[0] + 0.5, TOP + 1.4, steam_end[2] + 0.5),
    )
    game.camera(*smoke_cam)
    smoke_idle_a = game.shot("heat-smoke-idle-a.png")
    game.wait(4)
    smoke_idle_b = game.shot("heat-smoke-idle-b.png")
    smoke_idle_move = changed_pixels(smoke_idle_a, smoke_idle_b, (260, 120, 1020, 600))[0]
    game.camera(*cloud_cam)
    cloud_idle_a = game.shot("heat-cloud-idle-a.png")
    game.wait(4)
    cloud_idle_b = game.shot("heat-cloud-idle-b.png")
    cloud_idle_move = changed_pixels(cloud_idle_a, cloud_idle_b, (260, 100, 1020, 600))[0]

    set_heat_tank(game, steam_start, "input", "water", 1000)
    set_heat_tank(game, steam_start, "output", "empty", 0)
    set_heat_tank(game, steam_end, "input", "lava", 1000)
    set_heat_tank(game, steam_end, "output", "empty", 0)
    wait_heat_state(game, steam_start, 2, limit=90)
    game.wait(10)

    game.camera(*smoke_cam)
    smoke_a = game.shot("heat-smoke-a.png")
    game.wait(4)
    smoke_b = game.shot("heat-smoke-b.png")
    smoke_move = changed_pixels(smoke_a, smoke_b, (260, 120, 1020, 600))[0]

    game.camera(*cloud_cam)
    cloud_a = game.shot("heat-cloud-a.png")
    game.wait(4)
    cloud_b = game.shot("heat-cloud-b.png")
    cloud_move = changed_pixels(cloud_a, cloud_b, (260, 100, 1020, 600))[0]
    checks.that("render: lava cooling emits moving smoke at Start's clockwise side",
                smoke_move > max(20, smoke_idle_move + 10),
                {"changed": smoke_move, "idle": smoke_idle_move})
    checks.that("render: water heating emits a moving cloud above End",
                cloud_move > max(20, cloud_idle_move + 10),
                {"changed": cloud_move, "idle": cloud_idle_move})
    game.camera_off()

    # The distiller baseline's red frame came from the two tank sprites; the glass and flow
    # colours are the ones the textures carry.
    def red_pixels(image):
        return sum(1 for r, g, b in image.getdata() if r > 40 and g < 8 and b < 8)
    checks.that("render: the distiller draws BCCE's red shell palette in the block box",
                red_pixels(picture(baseline)) > 4000 and red_pixels(actual_distiller) > 4000,
                {"ours": red_pixels(picture(baseline)), "baseline_laser": red_pixels(actual_distiller),
                 "baseline_distiller_png": red_pixels(labeled_distiller)})
    return game.worlds[-1]


def median(values):
    ordered = sorted(values)
    middle = len(ordered) // 2
    return ordered[middle] if len(ordered) % 2 else (ordered[middle - 1] + ordered[middle]) / 2


def profile(game, ticks):
    game.bc("perf", ticks)
    game.wait(ticks + 10)
    return profile_report(game, ticks)


def profile_report(game, ticks):
    line = game.bc("perf")
    hooks = {}
    for name, calls, total, mean in re.findall(
        r"([\w:]+) calls=(\d+) total_ms=([\d.]+) mean_us=([\d.]+)", line
    ):
        hooks[name] = {"calls": int(calls), "total_ms": float(total), "mean_us": float(mean)}
    match = re.search(r"ticks=(\d+)", line)
    if not match or int(match.group(1)) != ticks or "running=false" not in line:
        raise RuntimeError(f"性能窗口未完成或长度不符：{line}")
    return {"ticks": ticks, "line": line, "hooks": hooks}


def bench(game, seconds=3):
    reply = game.raw("bench", seconds, "raw", timeout=seconds + 60)
    return {
        "frames": reply["frames"],
        "avg_fps": reply["avg_fps"],
        "low_1pct_fps": reply["low_1pct_fps"],
        "frame_p50_ms": reply["p50_ms"],
        "frame_p95_ms": reply["p95_ms"],
        "frame_p99_ms": reply["p99_ms"],
        "frame_max_ms": reply["max_ms"],
    }


def tick_ms(profile_window):
    hook = profile_window["hooks"].get("level_tick_post")
    if hook is None:
        return math.inf, None
    return hook["total_ms"] / max(profile_window["ticks"], 1), hook


def perf(game, checks):
    """32 distillers, 16 five-section heat exchangers, idle and on-screen frame time."""
    game.new_world("perf")
    game.raw("command", "gamemode creative", timeout=30)
    game.raw("fill", -40, TOP - 1, -40, 40, TOP - 1, 40, "minecraft:stone", timeout=60)
    game.raw("fill", -40, TOP, -40, 40, TOP + 14, 40, "minecraft:air", timeout=60)
    game.wait(10)
    game.raw("camera", "pose", 0, TOP + 55, 0, 0, 89, timeout=30)
    game.wait(10)
    empty_frames = [bench(game, 3) for _ in range(3)]
    game.raw("camera", "off", timeout=30)

    distillers = [
        (-21 + column * 6, TOP, 12 + row * 5)
        for row in range(4)
        for column in range(8)
    ]
    for pos in distillers:
        game.set(pos, f"{DISTILLER}[facing=north]")
    chains = []
    for row in range(4):
        for column in range(4):
            start = (24 - column * 10, TOP, -28 + row * 10)
            chains.append(make_heat_chain(game, start, "north", 5))
    game.wait(10)
    checks.that("perf: 32 distillers and 16 five-section chains are placed",
                len(distillers) == 32 and len(chains) == 16
                and all(game.block(pos).split("[")[0] == DISTILLER for pos in distillers)
                and all(len(chain) == 5 and all(game.block(pos).split("[")[0] == HEAT
                                                for pos in chain) for chain in chains),
                {"distillers": len(distillers), "chains": len(chains)})

    stills = (*distillers[0], 8, 4, 6, 5)
    starts = (*chains[0][0], 4, 4, -10, 10)
    ends = (*chains[0][-1], 4, 4, -10, 10)

    def grid(layout, tank, fluid, amount=0):
        reply = game.bc("refinery", *layout, tank, fluid, amount)
        match = re.search(r"count=(\d+) minimum=(\d+)", reply)
        if not match or int(match[1]) != layout[3] * layout[4]:
            raise RuntimeError(reply)
        return int(match[2])

    def load_distillers():
        grid(stills, "in", "oil_distilled", 4000)
        grid(stills, "gasOut", "empty")
        grid(stills, "liquidOut", "empty")
        grid(stills, "battery", "mj", 1_024_000_000)

    def load_heat():
        grid(starts, "input", "oil", 2000)
        grid(ends, "input", "oil_heat_2", 2000)
        grid(starts, "output", "empty")
        grid(ends, "output", "empty")

    # Server windows: distillers alone, then chains alone, then everything idle.
    distiller_windows = []
    for _ in range(3):
        load_distillers()
        game.wait(2)
        # 80 ticks x 6 MJ/t leaves 53% of the 1024 MJ battery, so every tick runs at full power.
        distiller_windows.append(profile(game, 80))
        produced = grid(stills, "liquidOut", "read")
        checks.that("perf: every distiller completed at least 80 batches", produced >= 80, produced)
    distiller_ms = [tick_ms(window)[0] for window in distiller_windows]
    checks.that("perf: 32 full-load distillers stay under 1 ms/tick (median of 3 windows)",
                median(distiller_ms) <= 1.0,
                {"ms_per_tick": distiller_ms, "median": median(distiller_ms),
                 "windows": [window["line"] for window in distiller_windows]})

    grid(stills, "battery", "mj", 0)
    for tank in ("in", "gasOut", "liquidOut"):
        grid(stills, tank, "empty")
    load_heat()
    game.wait(128)
    warm = [heat_info(game, chain[0]) for chain in chains]
    checks.that("perf: all 16 five-section chains are RUNNING",
                all(info["state"] == 2 for info in warm), [info["state"] for info in warm])
    heat_windows = []
    for _ in range(3):
        load_heat()
        game.wait(2)
        heat_windows.append(profile(game, 80))
        products = [grid(layout, "output", "read") for layout in (starts, ends)]
        checks.that("perf: every chain transferred at least 1600 mB on both sides",
                    min(products) >= 1600, products)
    heat_ms = [tick_ms(window)[0] for window in heat_windows]
    checks.that("perf: 16 full-load five-section heat exchangers stay under 1 ms/tick (median of 3)",
                median(heat_ms) <= 1.0,
                {"ms_per_tick": heat_ms, "median": median(heat_ms),
                 "windows": [window["line"] for window in heat_windows]})

    for layout in (starts, ends):
        for tank in ("input", "output"):
            grid(layout, tank, "empty")
    game.wait(140)
    idle_windows, empty_windows = [], []
    positions = distillers + [pos for chain in chains for pos in chain]
    for pair in range(3):
        checks.that(f"perf: idle pair {pair + 1} has all machines and complete chains",
                    all(game.block(pos).split("[")[0] == DISTILLER for pos in distillers)
                    and all(heat_info(game, chain[0])["middle_count"] == 3 for chain in chains))
        idle_windows.append(profile(game, 200))
        for pos in positions:
            game.set(pos, "minecraft:air")
        checks.that(f"perf: baseline pair {pair + 1} has all machine positions empty",
                    all(game.block(pos).split("[")[0] == "minecraft:air" for pos in positions))
        empty_windows.append(profile(game, 200))
        for pos in distillers:
            game.set(pos, f"{DISTILLER}[facing=north]")
        for chain in chains:
            make_heat_chain(game, chain[0], "north", 5)
    idle_ms = [tick_ms(window)[0] for window in idle_windows]
    empty_ms = [tick_ms(window)[0] for window in empty_windows]
    delta_ms = [idle - empty for idle, empty in zip(idle_ms, empty_ms)]
    checks.that("perf: idle minus paired empty baseline stays under 0.1 ms/tick (median of 3)",
                all(math.isfinite(value) for value in delta_ms) and median(delta_ms) <= 0.1,
                {"ms_per_tick": idle_ms, "baseline": empty_ms, "delta": delta_ms, "median": median(delta_ms),
                 "windows": [window["line"] for window in idle_windows]})

    # Client frame time with all 32 distillers and 16 chains working in one view.
    load_heat()
    game.wait(128)
    game.wait(10)
    game.raw("camera", "pose", 0, TOP + 55, 0, 0, 89, timeout=30)
    game.wait(10)
    frames = []
    for _ in range(3):
        load_heat()
        load_distillers()
        game.wait(4)
        frames.append(bench(game, 3))
    p95 = [frame["frame_p95_ms"] for frame in frames]
    checks.that("perf: distillers and heat exchangers on screen together keep frame p95 <= 5 ms",
                median(p95) <= 5.0,
                {"p95_ms": p95, "median": median(p95), "windows": frames})
    game.shot("perf-working.png")
    combined_windows = []
    for _ in range(3):
        load_heat()
        load_distillers()
        game.wait(4)
        combined_windows.append(profile(game, 40))
    game.raw("camera", "off", timeout=30)
    game.wait(2)
    (EVIDENCE / "perf.json").write_text(json.dumps({
        "empty": {"windows": empty_windows, "ms_per_tick": [tick_ms(window)[0] for window in empty_windows],
                  "frames": empty_frames, "p95_ms": [frame["frame_p95_ms"] for frame in empty_frames]},
        "combined": {"windows": combined_windows},
        "distillers": {"windows": distiller_windows, "ms_per_tick": distiller_ms,
                       "median": median(distiller_ms), "threshold": 1.0},
        "heat_exchangers": {"windows": heat_windows, "ms_per_tick": heat_ms,
                            "median": median(heat_ms), "threshold": 1.0},
        "idle": {"windows": idle_windows, "ms_per_tick": idle_ms,
                 "baseline": empty_ms, "delta": delta_ms, "median": median(delta_ms), "threshold": 0.1},
        "frames": {"windows": frames, "p95_ms": p95, "median": median(p95), "threshold": 5.0},
        "load": os.getloadavg(),
    }, ensure_ascii=False, indent=2) + "\n")
    return game.worlds[-1]


def slot_of(game, item):
    inventory = game.raw("inventory", timeout=30)
    for entry in inventory["hotbar"] + inventory["main"]:
        if entry.get("item") == item:
            return entry["slot"]
    raise SystemExit(f"{item} is not in the inventory: {inventory.get('counts')}")


def empty_slot_of(game):
    inventory = game.raw("inventory", timeout=30)
    for entry in inventory["hotbar"] + inventory["main"]:
        if not entry.get("item"):
            return entry["slot"]
    raise SystemExit(f"no empty inventory slot: {inventory.get('counts')}")


def clear_distiller(game, pos):
    for tank in ("in", "gasOut", "liquidOut"):
        set_tank(game, pos, tank, "empty", 0)


def move_fluid(game, source, source_side, target, target_side, amount=1000):
    line = game.bc("fluid", "move", *source, source_side, *target, target_side, amount)
    match = re.search(r"moved=(\d+)", line)
    return int(match[1]) if match else None


def destination_tank(game, pos):
    game.set(pos, "buildcraftfactory:tank")
    return pos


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


def recipes(game, checks):
    wanted = [
        recipe("distiller.json", "buildcraftenergy:oil"),
        recipe("distiller.json", "buildcraftenergy:fuel_mixed_light"),
        recipe("distiller.json", "buildcraftenergy:oil_dense_heat_2"),
    ]
    game.new_world("recipes")
    pos = (4, TOP, 4)
    engine_pos = (4, TOP, 5)
    power = (4, TOP - 1, 5)
    game.set(pos, f"{DISTILLER}[facing=west]")
    game.set(engine_pos, f"{ENGINE}[type=creative,facing=north]")
    game.command(f"data merge block {engine_pos[0]} {engine_pos[1]} {engine_pos[2]} {{CurrentOutputIndex:1}}")
    game.set(power, "minecraft:stone")
    for entry in wanted:
        clear_distiller(game, pos)
        set_energy(game, pos, 0)
        game.wait(2)
        fluid = entry["input"]["fluid"].removeprefix("buildcraftenergy:")
        game.bc("fluid", "set", *pos, fluid, entry["input"]["amount_mb"])
        before_engine = engine(game, engine_pos)
        game.set(power, "minecraft:redstone_block")
        done = False
        for _ in range(100):
            game.wait(2)
            tanks, _ = contents(game, pos)
            if (tanks.get("gasOut", (None, 0, 0))[0:2] == (entry["gas"]["fluid"], entry["gas"]["amount_mb"])
                    and tanks.get("liquidOut", (None, 0, 0))[0:2]
                    == (entry["liquid"]["fluid"], entry["liquid"]["amount_mb"])):
                done = True
                break
        game.set(power, "minecraft:stone")
        game.wait(4)
        tanks, _ = contents(game, pos)
        state = machine_state(game, pos)
        after_engine = engine(game, engine_pos)
        pushed = after_engine["pushed"] - before_engine["pushed"]
        generated = after_engine["gen"] - before_engine["gen"]
        spent = pushed - state["battery"] - state["distill_power"] - state["pending"]
        checks.that(f"recipes: {entry['id']} produces both outputs",
                    done and tanks.get("in", (None, 0, 0))[1] == 0
                    and tanks.get("gasOut", (None, 0, 0))[0:2]
                    == (entry["gas"]["fluid"], entry["gas"]["amount_mb"])
                    and tanks.get("liquidOut", (None, 0, 0))[0:2]
                    == (entry["liquid"]["fluid"], entry["liquid"]["amount_mb"]),
                    (entry["id"], tanks))
        checks.that(f"recipes: {entry['id']} spends exactly {entry['power_uj']} uMJ",
                    generated == pushed and spent == entry["power_uj"],
                    {"generated": generated, "pushed": pushed, "state": state, "spent": spent})


def ramp(game, checks):
    game.new_world("ramp")
    observed = {}
    for index, stored in enumerate((100_000_000, 300_000_000, 600_000_000)):
        pos = (2 + index * 3, TOP, 2)
        game.set(pos, f"{DISTILLER}[facing=west]")
        clear_distiller(game, pos)
        set_energy(game, pos, 0)
        game.bc("fluid", "set", *pos, "oil", 8)
        game.wait(2)
        set_energy(game, pos, stored)
        first = machine_state(game, pos)
        game.wait(2)
        second = machine_state(game, pos)
        ticks = second["time"] - first["time"]
        expected_battery, expected_progress, expected_pending = simulate_distiller(
            first["battery"], first["distill_power"], ticks)
        rate = ramped_power(6_000_000, first["battery"])
        observed[stored] = rate
        checks.that(f"ramp: battery {stored} follows the BCCE ramp over {ticks} ticks",
                    ticks > 0 and second["battery"] == expected_battery
                    and second["distill_power"] == expected_progress
                    and second["pending"] == expected_pending,
                    {"first": first, "second": second, "ticks": ticks,
                     "expected": [expected_battery, expected_progress, expected_pending],
                     "rate": rate})
        if stored == 600_000_000:
            held_pos = pos
    checks.that("ramp: the requested power rises with the battery",
                0 < observed[100_000_000] < observed[300_000_000] < observed[600_000_000] == 6_000_000
                and observed[100_000_000] < 2_000_000,
                observed)

    set_energy(game, held_pos, 0)
    held = machine_state(game, held_pos)
    game.wait(5)
    dormant = machine_state(game, held_pos)
    tanks, _ = contents(game, held_pos)
    checks.that("ramp: with no power the paid progress and input stay untouched",
                dormant["distill_power"] == held["distill_power"] and dormant["battery"] == 0
                and tanks.get("in", (None, 0, 0))[1] == 8,
                {"held": held, "state": dormant, "tanks": tanks})


def refund(game, checks):
    game.new_world("refund")
    change = (2, TOP, 2)
    game.set(change, f"{DISTILLER}[facing=west]")
    clear_distiller(game, change)
    set_energy(game, change, 100_000_000)
    game.bc("fluid", "set", *change, "oil", 8)
    game.wait(1)
    paid = machine_state(game, change)
    set_tank(game, change, "in", "oil_distilled", 1)
    game.wait(1)
    changed = machine_state(game, change)
    checks.that("refund: changing the input fluid refunds the in-flight power",
                paid["distill_power"] > 0 and changed["distill_power"] == 0
                and "oil_distilled|" in changed["recipe"] and not changed["has_work"]
                and changed["pending"] == 0 and changed["battery"] == 100_000_000,
                {"paid": paid, "changed": changed})
    set_tank(game, change, "in", "oil_distilled", 2)
    for _ in range(30):
        game.wait(2)
        tanks, _ = contents(game, change)
        if tanks.get("gasOut", (None, 0, 0))[0:2] == ("buildcraftenergy:fuel_gaseous", 4):
            break
    game.wait(4)
    state = machine_state(game, change)
    tanks, _ = contents(game, change)
    checks.that("refund: after the refund the new recipe completes on its own power",
                tanks.get("gasOut", (None, 0, 0))[0:2] == ("buildcraftenergy:fuel_gaseous", 4)
                and tanks.get("liquidOut", (None, 0, 0))[0:2] == ("buildcraftenergy:fuel_light", 1)
                and state["battery"] == 94_000_000 and state["distill_power"] == 0
                and state["pending"] == 0,
                {"state": state, "tanks": tanks})

    blocked = (6, TOP, 2)
    sink = destination_tank(game, (10, TOP, 2))
    game.set(blocked, f"{DISTILLER}[facing=west]")
    clear_distiller(game, blocked)
    set_tank(game, blocked, "gasOut", "fuel_gaseous", 3990)
    set_energy(game, blocked, 600_000_000)
    game.bc("fluid", "set", *blocked, "oil", 8)
    game.wait(5)
    state = machine_state(game, blocked)
    tanks, _ = contents(game, blocked)
    checks.that("refund: a nearly full gas tank blocks the recipe without spending power",
                not state["has_work"] and state["distill_power"] == 0 and state["pending"] == 0
                and state["battery"] == 600_000_000
                and tanks.get("in", (None, 0, 0))[1] == 8,
                {"state": state, "tanks": tanks})
    moved = move_fluid(game, blocked, "up", sink, "down", 1000)
    for _ in range(40):
        game.wait(2)
        tanks, _ = contents(game, blocked)
        if tanks.get("gasOut", (None, 0, 0))[0:2] == ("buildcraftenergy:fuel_gaseous", 3006):
            break
    game.wait(4)
    state = machine_state(game, blocked)
    tanks, _ = contents(game, blocked)
    checks.that("refund: freeing output room lets the recipe finish and conserves its 32 MJ",
                moved == 1000
                and tanks.get("gasOut", (None, 0, 0))[0:2] == ("buildcraftenergy:fuel_gaseous", 3006)
                and tanks.get("liquidOut", (None, 0, 0))[0:2] == ("buildcraftenergy:oil_heavy", 3)
                and tanks.get("in", (None, 0, 0))[1] == 0
                and state["battery"] == 568_000_000 and state["distill_power"] == 0
                and state["pending"] == 0,
                {"moved": moved, "state": state, "tanks": tanks})

    escrow = (10, TOP, 6)
    game.set(escrow, f"{DISTILLER}[facing=west]")
    clear_distiller(game, escrow)
    set_energy(game, escrow, 100_000_000)
    game.bc("fluid", "set", *escrow, "oil", 8)
    game.wait(1)
    first = machine_state(game, escrow)
    set_energy(game, escrow, 1_024_000_000)
    set_tank(game, escrow, "in", "oil_distilled", 1)
    game.wait(1)
    held = machine_state(game, escrow)
    total = held["battery"] + held["pending"] + held["distill_power"]
    checks.that("refund: a full battery leaves cancelled progress in the escrow",
                first["distill_power"] > 0 and held["pending"] > 0
                and held["distill_power"] == 0 and held["battery"] == 1_024_000_000
                and held["battery"] + held["pending"] + held["distill_power"] == total,
                {"first": first, "held": held, "total": total})
    set_tank(game, escrow, "in", "oil", 8)
    for _ in range(8):
        game.wait(1)
        state = machine_state(game, escrow)
        if state["pending"] == 0:
            break
    checks.that("refund: new work frees the escrow back into the battery",
                state["pending"] == 0 and state["battery"] < 1_024_000_000
                and state["battery"] + state["pending"] + state["distill_power"] == total,
                {"state": state, "total": total})


def faces(game, checks):
    game.new_world("faces")
    pos = (4, TOP, 4)
    source = destination_tank(game, (9, TOP, 9))
    sink = destination_tank(game, (9, TOP, 10))
    game.set(pos, f"{DISTILLER}[facing=west]")
    clear_distiller(game, pos)
    set_energy(game, pos, 0)
    game.wait(2)
    for name in ("north", "south", "west", "east"):
        clear_distiller(game, pos)
        game.bc("fluid", "set", *source, "oil", 1000)
        allowed = move_fluid(game, source, "down", pos, name, 1000)
        tanks, _ = contents(game, pos)
        checks.that(f"faces: {name} accepts the valid input oil",
                    allowed == 1000 and tanks["in"][0:2] == ("buildcraftenergy:oil", 1000),
                    {"moved": allowed, "tanks": tanks})
        clear_distiller(game, pos)
        game.bc("fluid", "set", *source, "water", 1000)
        refused = move_fluid(game, source, "down", pos, name, 1000)
        tanks, _ = contents(game, pos)
        checks.that(f"faces: {name} refuses a non-recipe input",
                    refused == 0 and tanks["in"][1] == 0, {"moved": refused, "tanks": tanks})
        clear_distiller(game, pos)
        set_tank(game, pos, "gasOut", "fuel_gaseous", 1000)
        game.bc("fluid", "set", *source, "fuel_gaseous", 1000)
        filled = move_fluid(game, source, "down", pos, name, 1000)
        tanks, _ = contents(game, pos)
        checks.that(f"faces: {name} never routes input into the gas output",
                    filled == 0 and tanks["gasOut"][1] == 1000,
                    {"moved": filled, "tanks": tanks})
        game.bc("fluid", "set", *sink, "oil", 0)
        drained = move_fluid(game, pos, name, sink, "down", 1000)
        checks.that(f"faces: {name} cannot drain the gas tank",
                    drained == 0 and contents(game, pos)[0]["gasOut"][1] == 1000, drained)

    clear_distiller(game, pos)
    game.bc("fluid", "set", *source, "oil", 1000)
    checks.that("faces: up refuses input oil", move_fluid(game, source, "down", pos, "up", 1000) == 0)
    checks.that("faces: down refuses input oil", move_fluid(game, source, "down", pos, "down", 1000) == 0)

    game.bc("fluid", "set", *sink, "oil", 0)
    set_tank(game, pos, "gasOut", "fuel_gaseous", 1000)
    moved = move_fluid(game, pos, "up", sink, "down", 1000)
    checks.that("faces: up drains the gas tank", moved == 1000 and contents(game, pos)[0]["gasOut"][1] == 0, moved)
    game.bc("fluid", "set", *sink, "oil", 0)
    set_tank(game, pos, "liquidOut", "oil_heavy", 1000)
    checks.that("faces: up refuses the liquid tank",
                move_fluid(game, pos, "up", sink, "down", 1000) == 0
                and contents(game, pos)[0]["liquidOut"][1] == 1000)
    game.bc("fluid", "set", *sink, "oil", 0)
    moved = move_fluid(game, pos, "down", sink, "down", 1000)
    checks.that("faces: down drains the liquid tank",
                moved == 1000 and contents(game, pos)[0]["liquidOut"][1] == 0, moved)

    game.bc("fluid", "set", *sink, "oil", 0)
    set_tank(game, pos, "gasOut", "fuel_gaseous", 1000)
    checks.that("faces: down refuses to drain the gas tank",
                move_fluid(game, pos, "down", sink, "down", 1000) == 0
                and contents(game, pos)[0]["gasOut"][1] == 1000)


def held_item(game):
    return (game.raw("inventory", timeout=30).get("held") or {}).get("item")


def screen(game):
    return game.raw("screen", timeout=30).get("screen")


def hand(game, checks):
    game.new_world("hand")
    pos = (4, TOP, 4)
    game.set(pos, f"{DISTILLER}[facing=west]")
    clear_distiller(game, pos)
    set_energy(game, pos, 0)
    game.command("gamemode survival")
    game.stand(pos[0], TOP, pos[2] + 2)

    game.command("clear")
    game.give("buildcraftenergy:oil_bucket", 1)
    checks.aimed("hand: the crosshair is on the distiller with an oil bucket", pos)
    game.raw("interact", *pos, "south", timeout=60)
    game.wait(6)
    tanks, _ = contents(game, pos)
    checks.that("hand: a full bucket fills the input tank and becomes empty",
                tanks["in"][0:2] == ("buildcraftenergy:oil", 1000)
                and held_item(game) == "minecraft:bucket" and screen(game) in (None, "none", "playing"),
                {"tanks": tanks, "held": held_item(game), "screen": screen(game)})

    set_tank(game, pos, "gasOut", "fuel_gaseous", 1000)
    game.command("clear")
    game.give("minecraft:bucket", 1)
    checks.aimed("hand: the crosshair is on the distiller with an empty bucket", pos)
    game.raw("interact", *pos, "south", timeout=60)
    game.wait(6)
    tanks, _ = contents(game, pos)
    checks.that("hand: an empty bucket drains the gas output first",
                tanks["gasOut"][1] == 0 and tanks["in"][1] == 1000
                and held_item(game) == "buildcraftenergy:fuel_gaseous_bucket",
                {"tanks": tanks, "held": held_item(game)})

    set_tank(game, pos, "liquidOut", "oil_heavy", 1000)
    game.command("clear")
    game.give("minecraft:bucket", 1)
    game.raw("interact", *pos, "south", timeout=60)
    game.wait(6)
    tanks, _ = contents(game, pos)
    checks.that("hand: an empty bucket then drains the liquid output",
                tanks["liquidOut"][1] == 0
                and held_item(game) == "buildcraftenergy:oil_heavy_bucket",
                {"tanks": tanks, "held": held_item(game)})

    clear_distiller(game, pos)
    game.command("clear")
    game.give("buildcraftenergy:fuel_light_bucket", 1)
    before = held_item(game)
    checks.aimed("hand: the crosshair is on the distiller with a refused bucket", pos)
    game.raw("interact", *pos, "south", timeout=60)
    game.wait(6)
    tanks, _ = contents(game, pos)
    around = [game.block((pos[0], pos[1] + 1, pos[2])), game.block((pos[0], pos[1], pos[2] + 1)),
              game.block((pos[0], pos[1], pos[2] - 1))]
    checks.that("hand: a refused bucket does not pour into the world or the distiller",
                tanks["in"][1] == 0 and held_item(game) == before
                and all("air" in block for block in around),
                {"tanks": tanks, "held": held_item(game), "around": around})

    game.command("clear")
    game.command("gamemode creative")
    game.set((pos[0], pos[1], pos[2] + 1), "minecraft:air")
    game.give("minecraft:stick", 1)
    checks.aimed("hand: the crosshair is on the distiller with an ordinary item", pos)
    game.raw("interact", *pos, "south", timeout=60)
    game.wait(6)
    checks.that("hand: the distiller has no menu", screen(game) not in ("container",),
                screen(game))

    clear_distiller(game, pos)
    game.command("clear")
    game.give("buildcraftenergy:oil_bucket", 1)
    game.set((pos[0], pos[1], pos[2] + 1), "minecraft:air")
    game.raw("key", "shift", "down", timeout=20)
    game.wait(5)
    game.raw("interact", *pos, "south", timeout=60)
    game.wait(2)
    game.raw("key", "shift", "up", timeout=20)
    game.wait(6)
    tanks, _ = contents(game, pos)
    spilled = game.block((pos[0], pos[1], pos[2] + 1))
    click = game.bc("distiller", "click")
    checks.that("hand: sneaking with a bucket passes the distiller and pours into the world",
                tanks["in"][1] == 0 and "oil" in spilled,
                {"tanks": tanks, "spilled": spilled, "held": held_item(game), "click": click})


def shard_drops(game):
    lines = game.command("execute as @e[type=minecraft:item] run data get entity @s Item")
    found = []
    for line in lines:
        if "buildcraftcore:fragile_fluid_shard" not in line:
            continue
        custom = re.search(r"fluid:\s*\{([^}]*)\}", line)
        if not custom:
            continue
        fluid = re.search(r'id:\s*"([^"]+)"', custom.group(1))
        amount = re.search(r"amount:\s*(\d+)", custom.group(1))
        if fluid and amount:
            found.append((fluid.group(1), int(amount.group(1))))
    return found


def item_drops(game):
    lines = game.command("execute as @e[type=minecraft:item] run data get entity @s Item")
    found = []
    for line in lines:
        item = re.search(r'id:\s*"([^"]+)"', line)
        if not item:
            continue
        count = re.search(r"\bcount:\s*(\d+)", line)
        found.append((item.group(1), int(count.group(1)) if count else 1))
    return found


def player_name(game):
    line = game.command("list")[-1]
    return line.rsplit(":", 1)[-1].strip()


def tank_level(game, pos):
    line = game.bc("tank", "info", *pos)
    match = re.search(r"local=(.+?):(\d+)/(\d+)(?:\s|$)", line)
    if not match:
        raise SystemExit(f"no tank answer for {pos}: {line}")
    fluid = None if match.group(1) == "empty" else match.group(1)
    return fluid, int(match.group(2)), int(match.group(3))


def put_tank(game, pos, fluid, amount):
    line = game.bc("fluid", "put", *pos, fluid, amount)
    match = re.search(r"put=(\d+)", line)
    return int(match.group(1)) if match else None


def pipe_probe(game, pos):
    line = game.bc("fpipe", *pos)
    fields = dict(re.findall(r"(\w+)=(\S+)", line))
    return {
        "line": line,
        "total": int(fields.get("total", 0)),
        "fluid": fields.get("fluid", "-"),
    }


def heat_snapshot(game, positions):
    return [
        {
            "info": heat_info(game, pos),
            "block": game.block(pos),
        }
        for pos in positions
    ]


def picture(path):
    return Image.open(path).convert("RGB")


def changed_pixels(first, second, region=None):
    a, b = picture(first), picture(second)
    if region is None:
        region = (0, 0, a.width, a.height)
    diff = ImageChops.difference(a.crop(region), b.crop(region))
    red, green, blue = diff.split()
    mask = ImageChops.lighter(ImageChops.lighter(red, green), blue).point(
        lambda value: 255 if value > 24 else 0)
    count = sum(1 for value in mask.getdata() if value)
    return count, mask.getbbox()


def ui_compare(tag, baseline, horizon):
    metrics = EVIDENCE / f"{tag}.json"
    command = [
        sys.executable, str(ROOT / "tools" / "ui-compare"),
        str(baseline), str(horizon), str(EVIDENCE / f"{tag}-compare.png"),
        "--baseline-screen", str(BCCE_HEAT),
        "--current-body", "232", "94", "176", "171",
        "--extents", "24", "5", "24", "0",
        "--metrics", str(metrics),
    ]
    subprocess.run(command, check=True, stdout=subprocess.DEVNULL)
    return json.loads(metrics.read_text())["rects"][0]


def drop(game, checks):
    game.new_world("drop")
    pos = (4, TOP, 4)
    game.set(pos, f"{DISTILLER}[facing=west]")
    set_energy(game, pos, 0)
    set_tank(game, pos, "in", "oil", 3400)
    set_tank(game, pos, "gasOut", "fuel_gaseous", 1000)
    set_tank(game, pos, "liquidOut", "oil_heavy", 600)
    game.wait(2)
    game.command("kill @e[type=minecraft:item]")
    game.stand(pos[0], TOP, pos[2] + 3)
    checks.aimed("drop: the crosshair is on the distiller about to be broken", pos)
    reply = game.raw("break", *pos, timeout=60)
    game.wait(8)
    shards = shard_drops(game)
    by_fluid = {}
    for fluid, amount in shards:
        by_fluid.setdefault(fluid, []).append(amount)
    expected = {
        "buildcraftenergy:oil": [400, 500, 500, 500, 500, 500, 500],
        "buildcraftenergy:fuel_gaseous": [500, 500],
        "buildcraftenergy:oil_heavy": [100, 500],
    }
    checks.that("drop: every tank's fluid falls out as 500 mB shards and the remainder",
                {fluid: sorted(amounts) for fluid, amounts in by_fluid.items()}
                == {fluid: sorted(amounts) for fluid, amounts in expected.items()},
                {"shards": shards, "reply": reply})


def settle_distiller(game, pos, battery, input_fluid, input_amount, gas=None, liquid=None):
    clear_distiller(game, pos)
    set_energy(game, pos, 0)
    if input_amount:
        game.bc("fluid", "set", *pos, input_fluid, input_amount)
    if gas:
        set_tank(game, pos, "gasOut", gas[0], gas[1])
    if liquid:
        set_tank(game, pos, "liquidOut", liquid[0], liquid[1])
    set_energy(game, pos, battery)
    game.wait(2)
    return machine_state(game, pos), contents(game, pos)[0]


def txn(game, checks):
    game.new_world("txn")
    start = make_heat_chain(game, (8, TOP, 3), "north", 3)[0]
    still = (3, TOP, 8)
    game.set(still, f"{DISTILLER}[facing=west]")
    set_heat_tank(game, start, "output", "oil", 739)
    set_energy(game, still, 123_456_789)
    before = machine_state(game, still)
    result = game.bc("mj", "txn", *still, "east", 234567)
    checks.that("txn: the aborted energy offer was accepted but not retained",
                "accepted=234567 before=123456789 after=123456789" in result
                and machine_state(game, still)["battery"] == before["battery"] == 123_456_789, result)
    set_energy(game, still, 0)
    reply = game.bc("fluid", "abort", *start, "east", *still, "west", 321)
    checks.that("txn: aborted transfer restores the hot tables on both machines",
                "aborted=true kept=true" in reply
                and heat_info(game, start)["output"] == ("buildcraftenergy:oil", 739)
                and contents(game, still)[0]["in"][1] == 0, reply)
    moved = move_fluid(game, start, "east", still, "west", 321)
    game.wait(21)
    source = heat_info(game, start)["output"]
    target = contents(game, still)[0]["in"]
    checks.that("txn: the identical committed transfer survives the next save period",
                moved == 321 and source == ("buildcraftenergy:oil", 418)
                and target == ("buildcraftenergy:oil", 321, 4000), (moved, source, target))


def stop_dimensions(game, checks):
    """同坐标、不同投料，在一次写回间隔内完成真实生产并正常停服。"""
    world = game.new_world("stop-dimensions")
    xyz = "5 64 7"
    doses = {"minecraft:overworld": (700_000_000, 67, 123),
             "minecraft:the_nether": (900_000_000, 89, 456)}

    def run(dim, command):
        return game.command(f"execute in {dim} run {command}")[-1]

    def view(dim):
        line = run(dim, f"bc distiller {xyz}")
        if "dimension=" not in line:
            raise RuntimeError(f"{dim} 蒸馏器不可读，{line}")
        fields = dict(re.findall(r"(\w+)=([^\s]+)", line))
        return {key: int(value) if value.isdecimal() else value for key, value in fields.items()}

    for dim, (battery, _, _) in doses.items():
        run(dim, "forceload add 0 0 15 15")
        game.wait(10)
        run(dim, f"setblock {xyz} {DISTILLER}[facing=west]")
        run(dim, f"bc distiller energy {xyz} {battery}")
    game.wait(22)
    # 只在布置阶段对齐 20 刻周期，开始投料后不再重试。
    start = view("minecraft:overworld")["time"]
    game.wait(20 - start % 20)
    for dim, (_, amount, _) in doses.items():
        run(dim, f"bc distiller tank {xyz} in oil {amount}")
    game.wait(6)
    for dim, (_, _, remainder) in doses.items():
        run(dim, f"bc distiller energy {xyz} {remainder}")
    game.wait(1)
    before = {dim: view(dim) for dim in doses}
    game.title()
    game.stop()
    for dim, (battery, amount, remainder) in doses.items():
        row = before[dim]
        batches, extra = divmod(amount - row["input"], 8)
        checks.that(f"停服前 {dim} 在两次写回间完成配方且三项变更仍未存盘",
                    row["dimension"] == dim and batches >= 1 and extra == 0
                    and row["gas"] == batches * 16 and row["liquid"] == batches * 3
                    and row["battery"] == 0 and row["saved_battery"] == battery
                    and row["saved_input"] == amount and row["saved_power"] == 0
                    and 0 < row["distill_power"] < 32_000_000
                    and (row["distill_power"] + batches * 32_000_000 - remainder) % 6_000_000 == 0, row)
    game.start()
    game.open_world(world)
    # 新进程中重新申请下界区块，不能假设打开主世界也会加载下界。
    run("minecraft:the_nether", "forceload add 0 0 15 15")
    game.wait(10)
    marker = run("minecraft:the_nether", f"data get block {xyz} BcFactoryStop")
    checks.that("下界已消费停服快照并清除有效标记", marker.endswith(" 0b"), marker)
    keys = ("dimension", "input", "gas", "liquid", "battery", "distill_power", "recipe", "pending")
    for dim in doses:
        after = view(dim)
        checks.that(f"新进程 {dim} 同位置罐量、电量、进度及配方与停服前一致",
                    all(after[key] == before[dim][key] for key in keys)
                    and after["saved_input"] == after["input"]
                    and after["saved_power"] == after["distill_power"]
                    and after["saved_battery"] == after["battery"],
                    {"before": before[dim], "after": after})


def persist(game, checks):
    world = game.new_world("persist")
    progress = (2, TOP, 2)
    escrow = (8, TOP, 8)
    stored = (11, TOP, 10)
    game.set(progress, f"{DISTILLER}[facing=west]")
    clear_distiller(game, progress)
    set_energy(game, progress, 100_000_000)
    game.bc("fluid", "set", *progress, "oil", 8)
    game.wait(2)
    set_energy(game, progress, 0)
    set_tank(game, progress, "gasOut", "fuel_gaseous", 123)
    set_tank(game, progress, "liquidOut", "oil_heavy", 45)
    game.wait(2)

    game.set(escrow, f"{DISTILLER}[facing=west]")
    clear_distiller(game, escrow)
    set_energy(game, escrow, 100_000_000)
    game.bc("fluid", "set", *escrow, "oil", 8)
    game.wait(2)
    set_energy(game, escrow, 1_024_000_000)
    set_tank(game, escrow, "in", "oil_distilled", 1)
    game.wait(2)

    game.set(stored, f"{DISTILLER}[facing=west]")
    settle_distiller(game, stored, 123_456_789, "", 0,
                     ("fuel_gaseous", 500), ("oil_heavy", 600))

    positions = (progress, escrow, stored)

    def persisted_view():
        view = []
        for pos in positions:
            state = machine_state(game, pos)
            view.append((
                {
                    "battery": state["battery"],
                    "distill_power": state["distill_power"],
                    "pending": state["pending"],
                    "recipe": state["recipe"],
                },
                contents(game, pos)[0],
            ))
        return view

    before = persisted_view()
    checks.that("persist: the fixture really has progress, escrow and stored battery",
                before[0][0]["distill_power"] > 0 and before[1][0]["pending"] > 0
                and before[1][0]["battery"] == 1_024_000_000
                and before[2][0]["battery"] == 123_456_789,
                before)

    game.title()
    game.stop()
    game.start()
    game.open_world(world)
    game.wait(10)
    after = persisted_view()
    checks.that("persist: tanks, battery, progress and escrow survive a new process",
                after == before, {"before": before, "after": after})

    game.command("tp @s 20000 100 20000")
    game.wait(120)
    unloads = {}
    for pos in positions:
        line = game.command(f"bc distiller unloads {pos[0]} {pos[1]} {pos[2]}")[0]
        unloads[str(pos)] = int(line.rsplit("=", 1)[1])
    checks.that("persist: leaving the area really unloads the distillers' chunk",
                all(count > 0 for count in unloads.values()), unloads)
    game.stand(0, TOP, 0)
    game.wait(20)
    reloaded = persisted_view()
    checks.that("persist: unloading and reloading the chunk preserves the exact state",
                reloaded == before, {"before": before, "reloaded": reloaded})


def heat_amounts(info):
    return {
        "start_input": info["input"][1] if info["input"] else 0,
        "start_output": info["output"][1] if info["output"] else 0,
        "end_input": info["end_input"][1] if info["end_input"] else 0,
        "end_output": info["end_output"][1] if info["end_output"] else 0,
    }


def heat_structure(game, checks):
    game.new_world("heatstruct")

    # A valid 3-segment chain facing north: start on the east (clockwise) side.
    chain = make_heat_chain(game, (10, TOP, 2), "north", 3)
    states = [heat_info(game, pos) for pos in chain]
    checks.that("heat structure: a 3-block north chain assigns start, middle and end",
                [state["section"] for state in states] == ["start", "none", "end"]
                and [state["part"] for state in states] == ["start", "middle", "end"]
                and [state["facing"] for state in states] == ["north"] * 3
                and states[0]["middle_count"] == 1 and states[0]["has_end"]
                and states[0]["end"] == f"{chain[2][0]},{chain[2][1]},{chain[2][2]}"
                and states[2]["section"] == "end",
                states)
    blocks = [game.block(pos) for pos in chain]
    checks.that("heat structure: block states carry start/end and matching connection flags",
                "part=start" in blocks[0] and "connected_left=false" in blocks[0]
                and "connected_right=true" in blocks[0]
                and "part=middle" in blocks[1] and "connected_left=true" in blocks[1]
                and "connected_right=true" in blocks[1]
                and "part=end" in blocks[2] and "connected_left=true" in blocks[2]
                and "connected_right=false" in blocks[2]
                and all("connected_y=false" in state for state in blocks),
                blocks)
    checks.that("heat structure: visible state is synced to the start and end sections",
                states[0]["visible"] == (1, 1, 3, 0) and states[2]["visible"] == (2, 0, 0, 0)
                and states[1]["visible"] == (0, 0, 0, 0),
                [state["visible"] for state in states])

    # Mismatched facing breaks the chain into single blocks: nothing works and no tank answers.
    mismatch = [(10, TOP, 5), (9, TOP, 5), (8, TOP, 5)]
    game.set(mismatch[0], f"{HEAT}[facing=north]")
    game.set(mismatch[1], f"{HEAT}[facing=east]")
    game.set(mismatch[2], f"{HEAT}[facing=north]")
    game.wait(6)
    broken = [heat_info(game, pos) for pos in mismatch]
    blocks = [game.block(pos) for pos in mismatch]
    source = destination_tank(game, (12, TOP, 5))
    game.bc("fluid", "set", *source, "oil", 1000)
    refused = move_fluid(game, source, "down", mismatch[1], "down", 1000)
    checks.that("heat structure: a facing mismatch leaves every section dissolved",
                all(state["section"] == "none" and state["part"] == "middle"
                    and not state["has_end"] for state in broken)
                and all("part=middle" in block for block in blocks)
                and refused in (0, None),
                {"states": broken, "blocks": blocks, "moved": refused})

    # A 2-block chain is too short; adding the end block forms a 3-block chain.
    short = chain_positions((2, TOP, 4), "east", 3)
    game.set(short[0], f"{HEAT}[facing=east]")
    game.set(short[1], f"{HEAT}[facing=east]")
    game.wait(6)
    before = [heat_info(game, pos) for pos in short[:2]]
    checks.that("heat structure: a 2-block chain is dissolved",
                all(state["section"] == "none" for state in before), before)
    game.set(short[2], f"{HEAT}[facing=east]")
    game.wait(6)
    grown = [heat_info(game, pos) for pos in short]
    checks.that("heat structure: adding the end block forms a 3-block east chain",
                [state["section"] for state in grown] == ["start", "none", "end"]
                and [state["part"] for state in grown] == ["start", "middle", "end"]
                and grown[0]["middle_count"] == 1
                and grown[0]["end"] == f"{short[2][0]},{short[2][1]},{short[2][2]}",
                grown)

    # A gap in the middle breaks the line; filling the gap joins the four blocks.
    gap = [(11, TOP, 8), (10, TOP, 8), (9, TOP, 8), (8, TOP, 8)]
    for index in (0, 1, 3):
        game.set(gap[index], f"{HEAT}[facing=north]")
    game.wait(6)
    severed = [heat_info(game, pos) for pos in (gap[0], gap[1], gap[3])]
    checks.that("heat structure: a missing middle keeps the two sides dissolved",
                all(state["section"] == "none" for state in severed)
                and "air" in game.block(gap[2]),
                severed)
    game.set(gap[2], f"{HEAT}[facing=north]")
    game.wait(6)
    joined = [heat_info(game, pos) for pos in gap]
    checks.that("heat structure: filling the gap forms the 4-block chain",
                [state["section"] for state in joined] == ["start", "none", "none", "end"]
                and [state["part"] for state in joined] == ["start", "middle", "middle", "end"]
                and joined[0]["middle_count"] == 2
                and joined[0]["end"] == f"{gap[3][0]},{gap[3][1]},{gap[3][2]}",
                joined)

    # More than five connected blocks is invalid; removing one end leaves a valid 5-block chain.
    long_chain = chain_positions((11, TOP, 11), "north", 6)
    for pos in long_chain:
        game.set(pos, f"{HEAT}[facing=north]")
    game.wait(8)
    too_long = [heat_info(game, pos) for pos in long_chain]
    checks.that("heat structure: a 6-block chain is dissolved entirely",
                all(state["section"] == "none" and state["part"] == "middle" for state in too_long),
                [state["section"] for state in too_long])
    game.set(long_chain[0], "minecraft:air")
    game.wait(8)
    five = [heat_info(game, pos) for pos in long_chain[1:]]
    checks.that("heat structure: cutting the 6-block chain to 5 gives a valid 5-block chain",
                [state["section"] for state in five] == ["start", "none", "none", "none", "end"]
                and [state["part"] for state in five] == ["start", "middle", "middle", "middle", "end"]
                and five[0]["middle_count"] == 3
                and five[0]["end"] == f"{long_chain[5][0]},{long_chain[5][1]},{long_chain[5][2]}",
                five)


def heat_flows(game, checks):
    game.new_world("heatflow")
    chains = [
        ("3-segment", make_heat_chain(game, (10, TOP, 2), "north", 3), 5),
        ("4-segment", make_heat_chain(game, (2, TOP, 8), "east", 4), 10),
        ("5-segment", make_heat_chain(game, (4, TOP, 11), "south", 5), 20),
    ]
    for name, chain, rate in chains:
        start, end = chain[0], chain[-1]
        info = heat_info(game, start)
        checks.that(f"heat flows: {name} chain has {len(chain) - 2} middle sections",
                    info["section"] == "start" and info["has_end"]
                    and info["middle_count"] == len(chain) - 2
                    and info["end"] == f"{end[0]},{end[1]},{end[2]}",
                    info)
        set_heat_tank(game, start, "input", "oil", 1800)
        set_heat_tank(game, end, "input", "oil_heat_1", 1800)
        set_heat_tank(game, start, "output", "empty", 0)
        set_heat_tank(game, end, "output", "empty", 0)
        game.wait(1)
        preparing = heat_info(game, start)
        checks.that(f"heat flows: {name} starts preparing without moving fluid",
                    preparing["state"] == 1
                    and all(value == (1800 if key.endswith("input") else 0)
                            for key, value in heat_amounts(preparing).items()),
                    {"info": preparing, "amounts": heat_amounts(preparing)})
        set_heat_progress(game, start, 120, 2)
        game.wait(1)
        before = heat_info(game, start)
        game.wait(3)
        after = heat_info(game, start)
        ticks = after["time"] - before["time"]
        a, b = heat_amounts(before), heat_amounts(after)
        moved = rate * ticks
        checks.that(f"heat flows: {name} moves exactly {rate} mB/t on both sides over {ticks} ticks",
                    ticks > 0 and after["state"] == 2
                    and b["start_input"] == a["start_input"] - moved
                    and b["end_input"] == a["end_input"] - moved
                    and b["start_output"] == a["start_output"] + moved
                    and b["end_output"] == a["end_output"] + moved,
                    {"ticks": ticks, "rate": rate, "before": before, "after": after})
        checks.that(f"heat flows: {name} conserves total fluid and puts oil/heat_1 in the right outputs",
                    sum(a.values()) == sum(b.values())
                    and after["output"] and after["output"][0] == "buildcraftenergy:oil"
                    and after["end_output"] and after["end_output"][0] == "buildcraftenergy:oil_heat_1"
                    and after["input"] and after["input"][0] == "buildcraftenergy:oil"
                    and after["end_input"] and after["end_input"][0] == "buildcraftenergy:oil_heat_1",
                    {"before": a, "after": b, "after_info": after})


def heat_rate(game, start, end, input_start, input_end, rate_start, rate_end, ticks=3):
    """Run a chain for `ticks` and return (dt, before, after)."""
    set_heat_tank(game, start, "input", input_start, 1000)
    set_heat_tank(game, end, "input", input_end, 1000)
    set_heat_tank(game, start, "output", "empty", 0)
    set_heat_tank(game, end, "output", "empty", 0)
    set_heat_progress(game, start, 120, 2)
    game.wait(1)
    before = heat_info(game, start)
    game.wait(ticks)
    after = heat_info(game, start)
    return after["time"] - before["time"], before, after


def heat_balance(game, checks):
    game.new_world("heatbalance")
    chain = make_heat_chain(game, (10, TOP, 2), "north", 3)
    start, end = chain[0], chain[-1]

    # Natural 120-tick warm-up: the progress tracks game time tick for tick and nothing moves
    # before the state turns RUNNING.
    set_heat_tank(game, start, "input", "oil", 1800)
    set_heat_tank(game, end, "input", "oil_heat_1", 1800)
    set_heat_tank(game, start, "output", "empty", 0)
    set_heat_tank(game, end, "output", "empty", 0)
    set_heat_progress(game, start, 0, 0)
    game.wait(1)
    first = heat_info(game, start)
    checks.that("heat balance: a fed chain enters PREPARING with clean tanks",
                first["state"] == 1 and first["progress"] <= 2
                and heat_amounts(first) == {
                    "start_input": 1800, "start_output": 0, "end_input": 1800, "end_output": 0,
                },
                first)
    p0, t0 = first["progress"], first["time"]
    saw_preparing = saw_running = False
    running_moved = None
    for _ in range(20):
        sample = heat_info(game, start)
        d = sample["time"] - t0
        amounts = heat_amounts(sample)
        if sample["state"] == 1:
            saw_preparing = True
            if sample["progress"] != min(120, p0 + d):
                break
            if amounts != heat_amounts(first):
                break
        elif sample["state"] == 2:
            saw_running = True
            ticks_transferred = max(0, d + p0 - 119)
            running_moved = 5 * ticks_transferred
            break
        if d > 200:
            break
        game.wait(10)
    checks.that("heat balance: warm-up advances one tick per tick to 120 with no transfer while PREPARING",
                saw_preparing and saw_running and running_moved is not None
                and sample["state"] == 2 and sample["progress"] == 120
                and heat_amounts(sample) == {
                    "start_input": 1800 - running_moved,
                    "start_output": running_moved,
                    "end_input": 1800 - running_moved,
                    "end_output": running_moved,
                },
                {"first": first, "sample": sample, "expected_moved": running_moved})
    game.wait(3)
    second = heat_info(game, start)
    dt = second["time"] - sample["time"]
    second_amounts = heat_amounts(second)
    checks.that("heat balance: after warm-up both sides move 5 mB/t in step",
                running_moved is not None and dt > 0 and second["state"] == 2
                and second_amounts["start_input"] == 1800 - running_moved - 5 * dt
                and second_amounts["end_input"] == 1800 - running_moved - 5 * dt
                and second_amounts["start_output"] == running_moved + 5 * dt
                and second_amounts["end_output"] == running_moved + 5 * dt,
                {"dt": dt, "sample": sample, "second": second})

    # A full output tank stops the exchange in STOPPING, then clearing it lets it prepare again.
    set_heat_tank(game, start, "output", "oil", 2000)
    game.wait(3)
    blocked = heat_info(game, start)
    game.wait(8)
    still_blocked = heat_info(game, start)
    checks.that("heat balance: a full cooled-output tank stops the exchange without moving fluid",
                blocked["state"] == 3 and still_blocked["state"] == 3
                and still_blocked["progress"] < blocked["progress"] <= 120
                and heat_amounts(still_blocked) == heat_amounts(blocked)
                and still_blocked["input"][0] == "buildcraftenergy:oil",
                {"blocked": blocked, "later": still_blocked})
    set_heat_tank(game, start, "output", "empty", 0)
    resumed = heat_info(game, start)
    for _ in range(20):
        if resumed["state"] == 1 and resumed["progress"] <= 10:
            break
        game.wait(10)
        resumed = heat_info(game, start)
    checks.that("heat balance: freeing the output restarts the warm-up from PREPARING",
                resumed["state"] == 1 and resumed["progress"] <= 10
                and resumed["input"] == still_blocked["input"]
                and resumed["end_input"] == still_blocked["end_input"]
                and resumed["output"] is None
                and resumed["end_output"] == still_blocked["end_output"],
                {"resumed": resumed, "blocked": still_blocked})

    # Removing an input winds the progress down to zero and stops every transfer.
    set_heat_progress(game, start, 120, 2)
    set_heat_tank(game, start, "output", "empty", 0)
    game.wait(1)
    flowing = heat_info(game, start)
    set_heat_tank(game, end, "input", "empty", 0)
    game.wait(3)
    stopping = heat_info(game, start)
    before_stopping = heat_amounts(stopping)
    game.wait(10)
    later = heat_info(game, start)
    checks.that("heat balance: losing one input enters STOPPING, decrements progress and stops flow",
                stopping["state"] == 3 and 0 < stopping["progress"] < 120
                and later["progress"] == max(0, stopping["progress"] - (later["time"] - stopping["time"]))
                and heat_amounts(later) == before_stopping,
                {"flowing": flowing, "stopping": stopping, "later": later})
    reached_zero = False
    for _ in range(20):
        if later["progress"] == 0:
            reached_zero = True
            break
        game.wait(15)
        later = heat_info(game, start)
    checks.that("heat balance: STOPPING winds all the way down to zero",
                reached_zero and later["progress"] == 0 and later["state"] in (0, 3),
                later)

    # Lava/water are consumed; the exact BCCE solutions scale with the section count.
    for label, start_pos, facing, length, lava_rate, water_rate in [
        ("3-segment", (10, TOP, 2), "north", 3, 2, 4),
        ("4-segment", (2, TOP, 8), "east", 4, 5, 10),
        ("5-segment", (4, TOP, 11), "south", 5, 10, 20),
    ]:
        positions = chain if label == "3-segment" else make_heat_chain(game, start_pos, facing, length)
        s, e = positions[0], positions[-1]
        set_heat_tank(game, s, "input", "empty", 0)
        set_heat_tank(game, e, "input", "empty", 0)
        set_heat_tank(game, e, "input", "lava", 1000)
        set_heat_tank(game, s, "input", "water", 1000)
        set_heat_tank(game, s, "output", "empty", 0)
        set_heat_tank(game, e, "output", "empty", 0)
        set_heat_progress(game, s, 120, 2)
        game.wait(1)
        a = heat_info(game, s)
        game.wait(3)
        b = heat_info(game, s)
        dt = b["time"] - a["time"]
        aa, bb = heat_amounts(a), heat_amounts(b)
        checks.that(
            f"heat balance: {label} consumes {water_rate} water and {lava_rate} lava per tick (heat {water_rate} = {lava_rate * 2})",
            dt > 0 and b["state"] == 2
            and aa["start_input"] - bb["start_input"] == water_rate * dt
            and aa["end_input"] - bb["end_input"] == lava_rate * dt
            and bb["start_output"] == 0 and bb["end_output"] == 0
            and water_rate * 1 == lava_rate * 2,
            {"dt": dt, "before": a, "after": b, "rates": (water_rate, lava_rate)},
        )

    # Both recipes match oil_heat_1, but cooling heat_from == heating heat_from: no exchange.
    set_heat_tank(game, start, "input", "empty", 0)
    set_heat_tank(game, end, "input", "empty", 0)
    set_heat_tank(game, end, "input", "oil_heat_1", 1000)
    set_heat_tank(game, start, "input", "oil_heat_1", 1000)
    set_heat_tank(game, start, "output", "empty", 0)
    set_heat_tank(game, end, "output", "empty", 0)
    set_heat_progress(game, start, 120, 2)
    game.wait(3)
    equal = heat_info(game, start)
    game.wait(3)
    equal_later = heat_info(game, start)
    checks.that("heat balance: matching recipes with equal heat_from never exchange",
                equal["state"] == 3 and equal_later["state"] == 3
                and heat_amounts(equal_later) == heat_amounts(equal)
                and heat_amounts(equal) == {
                    "start_input": 1000, "start_output": 0, "end_input": 1000, "end_output": 0,
                },
                {"equal": equal, "later": equal_later})

    # oil_heat_2 cooling (2 -> 1) with oil_heat_1 heating (1 -> 2) is a valid pair.
    set_heat_tank(game, start, "input", "empty", 0)
    set_heat_tank(game, end, "input", "empty", 0)
    set_heat_tank(game, end, "input", "oil_heat_2", 1000)
    set_heat_tank(game, start, "input", "oil_heat_1", 1000)
    set_heat_tank(game, start, "output", "empty", 0)
    set_heat_tank(game, end, "output", "empty", 0)
    set_heat_progress(game, start, 120, 2)
    game.wait(1)
    a = heat_info(game, start)
    game.wait(3)
    b = heat_info(game, start)
    dt = b["time"] - a["time"]
    aa, bb = heat_amounts(a), heat_amounts(b)
    checks.that("heat balance: oil_heat_2 cooling oil_heat_1 heating transfers 5 mB/t each way",
                dt > 0 and b["state"] == 2
                and aa["start_input"] - bb["start_input"] == 5 * dt
                and aa["end_input"] - bb["end_input"] == 5 * dt
                and bb["start_output"] - aa["start_output"] == 5 * dt
                and bb["end_output"] - aa["end_output"] == 5 * dt
                and b["output"][0] == "buildcraftenergy:oil_heat_1"
                and b["end_output"][0] == "buildcraftenergy:oil_heat_2",
                {"dt": dt, "before": a, "after": b})


def heat_faces(game, checks):
    game.new_world("heatfaces")
    chain = make_heat_chain(game, (10, TOP, 2), "north", 3)
    start, middle, end = chain
    source = destination_tank(game, (12, TOP, 4))
    sink = destination_tank(game, (12, TOP, 6))
    faces = ("down", "up", "north", "south", "west", "east")

    def reset():
        for pos in (start, end):
            set_heat_tank(game, pos, "input", "empty", 0)
            set_heat_tank(game, pos, "output", "empty", 0)
        game.bc("fluid", "set", *source, "oil", 0)
        game.bc("fluid", "set", *sink, "oil", 0)

    def fluid_id(name):
        return f"minecraft:{name}" if name in ("water", "lava") else f"buildcraftenergy:{name}"

    # Every face of the start input (DOWN), start output (east), end input (west) and end output
    # (up): both filling and draining are asserted, allowed and refused.
    for face in faces:
        reset()
        game.bc("fluid", "set", *source, "oil", 1000)
        moved = move_fluid(game, source, "down", start, face, 1000)
        info = heat_info(game, start)
        checks.that(f"heat faces: Start input accepts oil through {face} only when DOWN",
                    (moved == 1000 and info["input"] == ("buildcraftenergy:oil", 1000)) if face == "down"
                    else moved in (0, None) and info["input"] is None,
                    {"face": face, "moved": moved, "info": info})

        reset()
        set_heat_tank(game, start, "input", "oil", 500)
        moved = move_fluid(game, start, face, sink, "down", 500)
        info = heat_info(game, start)
        checks.that(f"heat faces: Start input drains oil through {face} only when DOWN",
                    (moved == 500 and info["input"] is None) if face == "down"
                    else moved in (0, None) and info["input"] == ("buildcraftenergy:oil", 500),
                    {"face": face, "moved": moved, "info": info})

        reset()
        game.bc("fluid", "set", *source, "oil", 1000)
        moved = move_fluid(game, source, "down", start, face, 1000)
        info = heat_info(game, start)
        checks.that(f"heat faces: Start output never takes oil through {face}",
                    ((moved == 1000 and info["input"] == ("buildcraftenergy:oil", 1000))
                     if face == "down" else moved in (0, None))
                    and info["output"] is None,
                    {"face": face, "moved": moved, "info": info})

        reset()
        set_heat_tank(game, start, "output", "oil", 500)
        moved = move_fluid(game, start, face, sink, "down", 500)
        info = heat_info(game, start)
        checks.that(f"heat faces: Start output drains oil through {face} only when EAST",
                    (moved == 500 and info["output"] is None) if face == "east"
                    else moved in (0, None) and info["output"] == ("buildcraftenergy:oil", 500),
                    {"face": face, "moved": moved, "info": info})

        reset()
        game.bc("fluid", "set", *source, "oil_heat_1", 1000)
        moved = move_fluid(game, source, "down", end, face, 1000)
        info = heat_info(game, start)
        checks.that(f"heat faces: End input accepts oil_heat_1 through {face} only when WEST",
                    (moved == 1000 and info["end_input"] == ("buildcraftenergy:oil_heat_1", 1000))
                    if face == "west"
                    else moved in (0, None) and info["end_input"] is None,
                    {"face": face, "moved": moved, "info": info})

        reset()
        set_heat_tank(game, end, "input", "oil_heat_1", 500)
        moved = move_fluid(game, end, face, sink, "down", 500)
        info = heat_info(game, start)
        checks.that(f"heat faces: End input drains oil_heat_1 through {face} only when WEST",
                    (moved == 500 and info["end_input"] is None) if face == "west"
                    else moved in (0, None)
                    and info["end_input"] == ("buildcraftenergy:oil_heat_1", 500),
                    {"face": face, "moved": moved, "info": info})

        reset()
        game.bc("fluid", "set", *source, "oil_heat_1", 1000)
        moved = move_fluid(game, source, "down", end, face, 1000)
        info = heat_info(game, start)
        checks.that(f"heat faces: End output never takes oil_heat_1 through {face}",
                    ((moved == 1000 and info["end_input"] == ("buildcraftenergy:oil_heat_1", 1000))
                     if face == "west" else moved in (0, None))
                    and info["end_output"] is None,
                    {"face": face, "moved": moved, "info": info})

        reset()
        set_heat_tank(game, end, "output", "oil_heat_1", 500)
        moved = move_fluid(game, end, face, sink, "down", 500)
        info = heat_info(game, start)
        checks.that(f"heat faces: End output drains oil_heat_1 through {face} only when UP",
                    (moved == 500 and info["end_output"] is None) if face == "up"
                    else moved in (0, None)
                    and info["end_output"] == ("buildcraftenergy:oil_heat_1", 500),
                    {"face": face, "moved": moved, "info": info})

        reset()
        game.bc("fluid", "set", *source, "oil", 1000)
        inserted = move_fluid(game, source, "down", middle, face, 1000)
        checks.that(f"heat faces: middle refuses fluid through {face}",
                    inserted in (0, None)
                    and heat_info(game, start)["input"] is None
                    and heat_info(game, start)["end_input"] is None,
                    {"face": face, "moved": inserted})

    # The input tanks keep BCCE's recipe filters.
    for fluid, allowed in (("oil", True), ("water", True), ("oil_heat_1", True),
                           ("oil_heat_2", False), ("lava", False)):
        reset()
        game.bc("fluid", "set", *source, fluid, 1000)
        moved = move_fluid(game, source, "down", start, "down", 1000)
        got = heat_info(game, start)["input"]
        checks.that(f"heat faces: Start input filter {'accepts' if allowed else 'refuses'} {fluid}",
                    (moved == 1000 and got is not None and got[0] == fluid_id(fluid)) if allowed
                    else moved in (0, None) and got is None,
                    {"fluid": fluid, "moved": moved, "tank": got})
    for fluid, allowed in (("oil_heat_1", True), ("oil_heat_2", True), ("lava", True),
                           ("oil", False), ("water", False)):
        reset()
        game.bc("fluid", "set", *source, fluid, 1000)
        moved = move_fluid(game, source, "down", end, "west", 1000)
        got = heat_info(game, start)["end_input"]
        checks.that(f"heat faces: End input filter {'accepts' if allowed else 'refuses'} {fluid}",
                    (moved == 1000 and got is not None and got[0] == fluid_id(fluid)) if allowed
                    else moved in (0, None) and got is None,
                    {"fluid": fluid, "moved": moved, "tank": got})


def heat_hand(game, checks):
    game.new_world("heathand")
    chain = make_heat_chain(game, (10, TOP, 2), "north", 3)
    start, middle, end = chain
    game.raw("command", "gamemode survival", timeout=30)
    game.command("clear")
    game.wait(4)

    def clear_tanks():
        for pos in (start, end):
            set_heat_tank(game, pos, "input", "empty", 0)
            set_heat_tank(game, pos, "output", "empty", 0)

    def held():
        return (game.raw("inventory", timeout=30).get("held") or {}).get("item")

    def give(item):
        game.command("clear")
        game.wait(2)
        game.give(item, 1)
        game.wait(3)

    def close_menu():
        if screen(game) == "container":
            game.raw("close", timeout=20)
            game.wait(3)

    def south(pos):
        game.stand(pos[0], TOP, pos[2] + 2)

    # A full bucket fills the start input on a real right click and leaves an empty bucket.
    clear_tanks()
    give("buildcraftenergy:oil_bucket")
    south(start)
    checks.aimed("heat hand: crosshair on the start section with an oil bucket", start)
    game.raw("interact", *start, "south", timeout=60)
    game.wait(6)
    info = heat_info(game, start)
    checks.that("heat hand: an oil bucket fills the start input and becomes empty",
                info["input"] == ("buildcraftenergy:oil", 1000) and info["output"] is None
                and held() == "minecraft:bucket" and screen(game) not in ("container",),
                {"info": info, "held": held(), "screen": screen(game)})

    # An empty bucket takes the start input back out (TankManager includes the input tank).
    give("minecraft:bucket")
    checks.aimed("heat hand: crosshair on the start section with an empty bucket", start)
    game.raw("interact", *start, "south", timeout=60)
    game.wait(6)
    info = heat_info(game, start)
    checks.that("heat hand: an empty bucket drains the start input",
                info["input"] is None and held() == "buildcraftenergy:oil_bucket",
                {"info": info, "held": held()})

    # With both tanks non-empty, an empty bucket takes the output tank first (TankManager order).
    clear_tanks()
    set_heat_tank(game, start, "input", "oil", 1000)
    set_heat_tank(game, start, "output", "oil_heat_1", 1000)
    give("minecraft:bucket")
    checks.aimed("heat hand: crosshair on a start section with both tanks filled", start)
    game.raw("interact", *start, "south", timeout=60)
    game.wait(6)
    info = heat_info(game, start)
    checks.that("heat hand: an empty bucket drains the cooled output before the input",
                info["output"] is None and info["input"] == ("buildcraftenergy:oil", 1000)
                and held() == "buildcraftenergy:oil_heat_1_bucket",
                {"info": info, "held": held()})

    # A fluid the input filter refuses neither fills the tank nor pours into the world.
    clear_tanks()
    game.set((start[0], TOP, start[2] + 1), "minecraft:air")
    give("buildcraftenergy:oil_heat_2_bucket")
    checks.aimed("heat hand: crosshair on the start section with a refused bucket", start)
    game.raw("interact", *start, "south", timeout=60)
    game.wait(6)
    info = heat_info(game, start)
    spilled = game.block((start[0], TOP, start[2] + 1))
    checks.that("heat hand: a refused bucket is claimed, changes nothing and does not pour",
                info["input"] is None and info["end_input"] is None
                and held() == "buildcraftenergy:oil_heat_2_bucket"
                and "air" in spilled,
                {"info": info, "held": held(), "spilled": spilled, "click": game.bc("heat", "click")})

    # The end section accepts a cooling fluid on its counter-clockwise face.
    clear_tanks()
    give("buildcraftenergy:oil_heat_2_bucket")
    south(end)
    checks.aimed("heat hand: crosshair on the end section with an oil_heat_2 bucket", end)
    game.raw("interact", *end, "south", timeout=60)
    game.wait(6)
    info = heat_info(game, start)
    checks.that("heat hand: an oil_heat_2 bucket fills the end input",
                info["end_input"] == ("buildcraftenergy:oil_heat_2", 1000)
                and held() == "minecraft:bucket",
                {"info": info, "held": held()})

    # Sneaking with a bucket lets the click through; nothing goes into the exchanger.
    clear_tanks()
    game.set((start[0], TOP, start[2] + 1), "minecraft:air")
    game.wait(2)
    give("buildcraftenergy:oil_bucket")
    south(start)
    game.raw("key", "shift", "down", timeout=20)
    game.wait(5)
    checks.aimed("heat hand: crosshair on the start section while sneaking with a bucket", start)
    game.raw("interact", *start, "south", timeout=60)
    game.wait(2)
    game.raw("key", "shift", "up", timeout=20)
    game.wait(6)
    info = heat_info(game, start)
    spilled = game.block((start[0], TOP, start[2] + 1))
    checks.that("heat hand: sneaking with a bucket passes the exchanger and pours into the world",
                info["input"] is None and "oil" in spilled,
                {"info": info, "spilled": spilled, "held": held(), "click": game.bc("heat", "click")})
    game.set((start[0], TOP, start[2] + 1), "minecraft:air")
    game.wait(2)

    # Clicking the middle with a bucket opens the start menu instead of moving fluid.
    clear_tanks()
    give("buildcraftenergy:oil_bucket")
    south(middle)
    checks.aimed("heat hand: crosshair on the middle section with a bucket", middle)
    game.raw("interact", *middle, "south", timeout=60)
    game.wait(10)
    info = heat_info(game, start)
    menu = screen(game)
    checks.that("heat hand: clicking the middle with a bucket opens the start menu and moves no fluid",
                menu == "container" and info["input"] is None and info["end_input"] is None
                and held() == "buildcraftenergy:oil_bucket",
                {"screen": menu, "info": info, "held": held()})
    close_menu()

    # An empty hand on the start opens the menu with BCCE's four one-item slots.
    give("minecraft:stick")
    game.command("clear")
    game.wait(2)
    south(start)
    checks.aimed("heat hand: crosshair on the start section with an empty hand", start)
    game.raw("interact", *start, "south", timeout=60)
    game.wait(10)
    widgets = ui_widgets(game)
    slot_bounds = [widgets.get(f"slot-{300 + index}", {}).get("bounds") for index in range(4)]
    expected = [(8, 23), (8, 64), (152, 12), (152, 54)]
    layout_ok = all(bounds is not None and len(bounds) >= 4 for bounds in slot_bounds)
    if layout_ok:
        origin = [slot_bounds[0][0] - 8, slot_bounds[0][1] - 23]
        layout_ok = all(
            round(bounds[0] - origin[0]) == ex and round(bounds[1] - origin[1]) == ey
            and round(bounds[2]) == 16 and round(bounds[3]) == 16
            for bounds, (ex, ey) in zip(slot_bounds, expected)
        )
    checks.that("heat hand: the menu has the four one-item slots at BCCE's positions",
                screen(game) == "container" and layout_ok,
                {"screen": screen(game), "slots": slot_bounds})

    # Open from the middle, then change a tank: the server keeps pushing the menu's 57 data slots.
    close_menu()
    clear_tanks()
    set_heat_tank(game, start, "input", "oil", 1234)
    game.command("clear")
    game.wait(2)
    south(middle)
    checks.aimed("heat hand: crosshair on the middle section with an empty hand", middle)
    game.raw("interact", *middle, "south", timeout=60)
    game.wait(10)
    opened = heat_slots(game, start)
    set_heat_tank(game, start, "input", "oil", 1777)
    game.wait(16)
    updated = heat_slots(game, start)
    checks.that("heat hand: a menu opened on the middle receives 57 slots of synced tank data",
                screen(game) == "container" and opened["slots"] == 57
                and opened["input_amount"] == 1234 and opened["input_code"] != 0
                and updated["slots"] == 57 and updated["input_amount"] == 1777,
                {"opened": opened, "updated": updated})
    close_menu()


def heat_slots_menu(game, checks):
    game.new_world("heatslots")
    chain = make_heat_chain(game, (10, TOP, 2), "north", 3)
    start, middle, end = chain
    game.raw("command", "gamemode survival", timeout=30)
    game.command("clear")
    game.wait(4)
    game.stand(start[0], TOP, start[2] + 2)

    def clear_tanks():
        for pos in (start, end):
            set_heat_tank(game, pos, "input", "empty", 0)
            set_heat_tank(game, pos, "output", "empty", 0)

    def close_menu():
        if screen(game) == "container":
            game.raw("close", timeout=20)
            game.wait(3)

    def open_menu():
        close_menu()
        game.command("clear")
        game.wait(2)
        game.stand(start[0], TOP, start[2] + 2)
        checks.aimed("heat slots: crosshair on the start section to open its menu", start)
        game.raw("interact", *start, "south", timeout=60)
        game.wait(10)
        widgets = ui_widgets(game)
        bounds = widgets["slot-300"]["bounds"]
        return [bounds[0] - 8.0, bounds[1] - 23.0], widgets

    origin, widgets = open_menu()
    # Ghost tank gauges: cursor clicks transfer against the one tank the widget stands for.
    def tank_center(x, y, w, h):
        return round(origin[0] + x + w / 2), round(origin[1] + y + h / 2)

    cold_in = tank_center(44, 64, 34, 17)
    cooled_out = tank_center(116, 43, 16, 38)
    hot_in = tank_center(44, 12, 16, 38)
    heated_out = tank_center(98, 12, 34, 17)

    def pick(item):
        game.command("clear")
        game.wait(2)
        game.give(item, 1, select=False)
        game.wait(4)
        slot = slot_of(game, item)
        game.raw("click-slot", slot, timeout=30)
        game.wait(2)
        return slot

    def click_at(point):
        game.raw("click-at", point[0], point[1], timeout=30)
        game.wait(3)

    def return_cursor(slot):
        game.raw("click-slot", slot, timeout=30)
        game.wait(2)

    clear_tanks()
    slot = pick("buildcraftenergy:oil_bucket")
    click_at(cold_in)
    info = heat_info(game, start)
    carried = carried_item(game)
    checks.that("heat slots: clicking the cold input gauge empties an oil bucket into the start input",
                info["input"] == ("buildcraftenergy:oil", 1000) and info["end_input"] is None
                and carried == ("minecraft:bucket", 1),
                {"info": info, "carried": carried})
    click_at(cold_in)
    info = heat_info(game, start)
    carried = carried_item(game)
    checks.that("heat slots: clicking the cold input gauge again fills the empty bucket",
                info["input"] is None and carried == ("buildcraftenergy:oil_bucket", 1),
                {"info": info, "carried": carried})
    return_cursor(slot)

    clear_tanks()
    slot = pick("buildcraftenergy:oil_heat_1_bucket")
    click_at(hot_in)
    info = heat_info(game, start)
    checks.that("heat slots: a cooling bucket fills the end input through the hot gauge",
                info["end_input"] == ("buildcraftenergy:oil_heat_1", 1000)
                and carried_item(game) == ("minecraft:bucket", 1),
                {"info": info, "carried": carried_item(game)})
    click_at(hot_in)
    info = heat_info(game, start)
    checks.that("heat slots: clicking the hot gauge again drains the end input into the bucket",
                info["end_input"] is None
                and carried_item(game) == ("buildcraftenergy:oil_heat_1_bucket", 1),
                {"info": info, "carried": carried_item(game)})
    return_cursor(slot)

    clear_tanks()
    set_heat_tank(game, start, "output", "oil", 1000)
    slot = pick("minecraft:bucket")
    click_at(cooled_out)
    info = heat_info(game, start)
    checks.that("heat slots: an empty bucket fills from the cooled output gauge",
                info["output"] is None
                and carried_item(game) == ("buildcraftenergy:oil_bucket", 1),
                {"info": info, "carried": carried_item(game)})
    return_cursor(slot)

    clear_tanks()
    set_heat_tank(game, end, "output", "oil_heat_1", 1000)
    slot = pick("minecraft:bucket")
    click_at(heated_out)
    info = heat_info(game, start)
    checks.that("heat slots: an empty bucket fills from the heated output gauge",
                info["end_output"] is None
                and carried_item(game) == ("buildcraftenergy:oil_heat_1_bucket", 1),
                {"info": info, "carried": carried_item(game)})
    return_cursor(slot)

    # A heating-only bucket on the hot gauge is refused; the cursor keeps it.
    clear_tanks()
    slot = pick("buildcraftenergy:oil_bucket")
    click_at(hot_in)
    checks.that("heat slots: the hot gauge refuses an oil bucket (not a cooling fluid)",
                heat_info(game, start)["end_input"] is None
                and carried_item(game) == ("buildcraftenergy:oil_bucket", 1),
                {"info": heat_info(game, start), "carried": carried_item(game)})
    return_cursor(slot)
    close_menu()

    # The four container slots: real cursor clicks place one bucket each; automation (every fifth
    # tick) moves it against slot 0 end input, slot 1 start input, slot 2 end output, slot 3 start
    # output.
    origin, widgets = open_menu()
    centers = []
    for index in range(4):
        bounds = widgets[f"slot-{300 + index}"]["bounds"]
        centers.append((round(bounds[0] + 8), round(bounds[1] + 8)))

    def click_machine_slot(index):
        game.raw("click-at", centers[index][0], centers[index][1], timeout=30)
        game.wait(1)

    def container_slots():
        return game.raw("container", *start, timeout=30)["slots"]

    cases = [
        ("slot 0 (end input)", 0, "buildcraftenergy:oil_heat_1_bucket",
         lambda: (heat_info(game, start)["end_input"] == ("buildcraftenergy:oil_heat_1", 1000),
                  heat_info(game, start)), None),
        ("slot 1 (start input)", 1, "buildcraftenergy:oil_bucket",
         lambda: (heat_info(game, start)["input"] == ("buildcraftenergy:oil", 1000),
                  heat_info(game, start)), None),
        ("slot 2 (end output)", 2, "minecraft:bucket",
         lambda: (heat_info(game, start)["end_output"] is None, heat_info(game, start)),
         ("end", "output", "oil_heat_1", 1000)),
        ("slot 3 (start output)", 3, "minecraft:bucket",
         lambda: (heat_info(game, start)["output"] is None, heat_info(game, start)),
         ("start", "output", "oil", 1000)),
    ]
    for label, index, item, verify, prefill in cases:
        clear_tanks()
        if prefill:
            where, tank, fluid, amount = prefill
            set_heat_tank(game, start if where == "start" else end, tank, fluid, amount)
        slot = pick(item)
        click_machine_slot(index)
        placed = container_slots()
        for _ in range(6):
            if len(placed) >= 4 and placed[index] is not None:
                break
            game.wait(1)
            placed = container_slots()
        expected_item = {
            0: "minecraft:bucket",
            1: "minecraft:bucket",
            2: "buildcraftenergy:oil_heat_1_bucket",
            3: "buildcraftenergy:oil_bucket",
        }[index]
        ok_before = len(placed) >= 4 and placed[index] is not None and placed[index].get("item") in (item, expected_item)
        after = placed
        for _ in range(12):
            after = container_slots()
            if (len(after) >= 4 and after[index] is not None
                    and after[index].get("item") == expected_item):
                break
            game.wait(1)
        ok_after, info = verify()
        checks.that(f"heat slots: container {label} processes {item} into {expected_item}",
                    ok_before and ok_after and len(after) >= 4
                    and after[index] is not None and after[index].get("item") == expected_item,
                    {"before": placed, "after": after, "info": info})
        # Take the resulting container out of the machine slot and put it in the player slot.
        click_machine_slot(index)
        return_cursor(slot)
        game.command("clear")
        game.wait(2)

    # Shift-click from the player's inventory moves one item into the first empty machine slot
    # (BCCE's generic BCMenuUtil.quickMoveStack); automation ignores ordinary items.
    clear_tanks()
    game.command("clear")
    game.wait(2)
    game.give("buildcraftenergy:oil_bucket", 1, select=False)
    game.wait(4)
    bucket_slot = slot_of(game, "buildcraftenergy:oil_bucket")
    game.raw("click-slot", bucket_slot, "shift", timeout=30)
    game.wait(4)
    slots = container_slots()
    checks.that("heat slots: shift-clicking a bucket moves it into the first empty machine slot",
                slots[0] is not None and slots[0].get("item") == "buildcraftenergy:oil_bucket"
                and slots[0].get("count") == 1 and carried_item(game) is None,
                {"slots": slots, "carried": carried_item(game)})
    game.command("clear")
    game.wait(2)
    game.give("minecraft:stone", 1, select=False)
    game.wait(4)
    stone_slot = slot_of(game, "minecraft:stone")
    game.raw("click-slot", stone_slot, "shift", timeout=30)
    game.wait(4)
    slots = container_slots()
    game.wait(10)
    later = container_slots()
    checks.that("heat slots: shift-clicking a single stone puts it in a slot and automation leaves it",
                slots[1] is not None and slots[1].get("item") == "minecraft:stone"
                and later[1] is not None and later[1].get("item") == "minecraft:stone"
                and later[0] is not None and later[0].get("item") == "buildcraftenergy:oil_bucket",
                {"slots": slots, "later": later})
    close_menu()
    game.command("clear")
    game.wait(2)

    # Hoppers have no item capability on the heat exchanger (BCCE registers none).
    side = make_heat_chain(game, (3, TOP, 10), "north", 3)
    side_start = side[0]
    above = (side_start[0], TOP + 1, side_start[2])
    below = (side_start[0], TOP - 1, side_start[2])
    game.set(above, "minecraft:hopper[facing=down]")
    game.set(below, "minecraft:hopper[facing=down]")
    game.command(f"item replace block {above[0]} {above[1]} {above[2]} container.0 with minecraft:stone")
    game.wait(25)
    exchanger_slots = game.raw("container", *side_start, timeout=30)["slots"]
    hopper_slots = game.raw("container", *above, timeout=30)["slots"]
    checks.that("heat slots: a hopper above cannot insert its stone into the exchanger",
                len(exchanger_slots) == 4
                and all(slot is None or slot.get("item") != "minecraft:stone" for slot in exchanger_slots)
                and any(slot and slot.get("item") == "minecraft:stone" for slot in hopper_slots),
                {"exchanger": exchanger_slots, "hopper": hopper_slots})
    game.raw("container", *side_start, "buildcraftenergy:oil_bucket", 1, timeout=30)
    game.wait(25)
    exchanger_slots = game.raw("container", *side_start, timeout=30)["slots"]
    hopper_slots = game.raw("container", *below, timeout=30)["slots"]
    checks.that("heat slots: a hopper below cannot pull the exchanger's bucket out",
                all(slot is None or slot.get("item") != "buildcraftenergy:oil_bucket" for slot in hopper_slots)
                and any(slot and slot.get("item") == "buildcraftenergy:oil_bucket" for slot in exchanger_slots),
                {"exchanger": exchanger_slots, "hopper": hopper_slots})


def heat_rotate(game, checks):
    game.new_world("heatrotate")
    game.command("clear")
    game.give("buildcraftcore:wrench", 1)
    game.wait(4)

    def close_menu():
        if screen(game) == "container":
            game.raw("close", timeout=20)
            game.wait(3)

    def wrench_click(pos, label):
        game.stand(pos[0], TOP, pos[2] + 2)
        game.raw("key", "shift", "down", timeout=20)
        game.wait(5)
        checks.aimed(label, pos)
        game.raw("mouse", "right", "click", timeout=30)
        game.wait(5)
        game.raw("key", "shift", "up", timeout=20)
        game.wait(4)

    # One block: a plain click is absorbed by onActivated (there is no controller to open a menu
    # for), while sneaking lets the wrench turn it along ROTATE_HORIZONTAL.
    single = (4, TOP, 6)
    game.set(single, f"{HEAT}[facing=north]")
    game.wait(4)
    game.stand(single[0], TOP, single[2] + 2)
    checks.aimed("heat rotate: crosshair on the single exchanger before a plain wrench click", single)
    game.raw("mouse", "right", "click", timeout=30)
    game.wait(8)
    plain = screen(game)
    plain_block = game.block(single)
    checks.that("heat rotate: a plain wrench click on a single section neither turns it nor opens a menu",
                plain not in ("container",) and "facing=north" in plain_block
                and "part=middle" in plain_block,
                {"screen": plain, "block": plain_block})
    close_menu()

    order = []
    for expected in ("east", "south", "west", "north"):
        wrench_click(single, f"heat rotate: crosshair on the single exchanger before turning to {expected}")
        order.append((game.block(single), heat_info(game, single)["part"]))
    checks.that("heat rotate: four wrench clicks turn a single block north, east, south, west and back",
                all(f"facing={expected}" in block and part == "middle"
                    for (block, part), expected in zip(order, ("east", "south", "west", "north"))),
                order)

    # A 4-block chain: every facing becomes the opposite, Start and End swap ends, their tanks
    # and the Start's progress follow the section object.
    chain = make_heat_chain(game, (10, TOP, 2), "north", 4)
    start, end = chain[0], chain[-1]
    set_heat_tank(game, start, "input", "oil", 1234)
    set_heat_tank(game, start, "output", "oil", 456)
    set_heat_tank(game, end, "input", "oil_heat_1", 789)
    set_heat_tank(game, end, "output", "oil_heat_1", 321)
    set_heat_progress(game, start, 0, 1)
    game.wait(2)
    before = heat_info(game, start)
    # Opening the menu records the player as the controller's owner; it follows the Start section.
    game.command("clear")
    game.wait(2)
    game.stand(start[0], TOP, start[2] + 2)
    checks.aimed("heat rotate: crosshair on the 4-block chain's start before opening its menu", start)
    game.raw("interact", *start, "south", timeout=60)
    game.wait(8)
    close_menu()
    before = heat_info(game, start)
    owner = before["owner"]
    checks.that("heat rotate: opening the menu records a named owner on the start section",
                before["section"] == "start" and owner not in ("", "-")
                and before["state"] == 1 and 0 < before["progress"] < 120,
                before)
    game.give("buildcraftcore:wrench", 1)
    game.wait(4)

    wrench_click(chain[1], "heat rotate: crosshair on the middle of the 4-block chain")
    game.wait(4)
    blocks = [game.block(pos) for pos in chain]
    infos = [heat_info(game, pos) for pos in chain]
    new_start, new_end = chain[-1], chain[0]
    checks.that("heat rotate: a chain rotation turns every segment to the opposite facing",
                all("facing=south" in block for block in blocks), blocks)
    checks.that("heat rotate: the old end becomes the start with the old start's tanks and progress",
                infos[-1]["section"] == "start" and infos[-1]["part"] == "start"
                and infos[-1]["middle_count"] == 2 and infos[-1]["has_end"]
                and infos[-1]["end"] == f"{new_end[0]},{new_end[1]},{new_end[2]}"
                and infos[-1]["state"] == 1 and infos[-1]["progress"] >= before["progress"]
                and infos[-1]["input"] == ("buildcraftenergy:oil", 1234)
                and infos[-1]["output"] == ("buildcraftenergy:oil", 456)
                and infos[-1]["end_input"] == ("buildcraftenergy:oil_heat_1", 789)
                and infos[-1]["end_output"] == ("buildcraftenergy:oil_heat_1", 321),
                {"new_start": infos[-1], "before": before})
    checks.that("heat rotate: the old start becomes the end with the old end's tanks",
                infos[0]["section"] == "end" and infos[0]["part"] == "end"
                and infos[0]["state"] == 0 and infos[0]["progress"] == 0
                and infos[0]["input"] == ("buildcraftenergy:oil_heat_1", 789)
                and infos[0]["output"] == ("buildcraftenergy:oil_heat_1", 321),
                infos[0])
    checks.that("heat rotate: the chain's middle sections stay unassigned",
                all(info["section"] == "none" and info["part"] == "middle"
                    for info in infos[1:-1]),
                [info["section"] for info in infos[1:-1]])
    checks.that("heat rotate: the rotated start keeps the controller owner",
                infos[-1]["owner"] == owner,
                {"owner": owner, "after": infos[-1]["owner"]})
    checks.that("heat rotate: block states swap start and end and keep the inward connections",
                "part=start" in blocks[3] and "connected_left=false" in blocks[3]
                and "connected_right=true" in blocks[3]
                and "part=end" in blocks[0] and "connected_left=true" in blocks[0]
                and "connected_right=false" in blocks[0]
                and all("part=middle" in block for block in blocks[1:3]),
                blocks)
    total_before = sum(heat_amounts(before).values())
    checks.that("heat rotate: rotating the whole chain conserves every millibucket",
                sum(heat_amounts(infos[-1]).values()) == total_before
                and infos[0]["input"] == ("buildcraftenergy:oil_heat_1", 789)
                and infos[0]["output"] == ("buildcraftenergy:oil_heat_1", 321),
                (total_before, heat_amounts(infos[0]), heat_amounts(infos[-1])))

    # A second rotation returns the chain to north and swaps the sections back with their contents.
    wrench_click(chain[1], "heat rotate: crosshair on the rotated middle for a second turn")
    game.wait(4)
    blocks = [game.block(pos) for pos in chain]
    back = [heat_info(game, pos) for pos in chain]
    checks.that("heat rotate: a second rotation restores north and moves the sections back",
                all("facing=north" in block for block in blocks)
                and back[0]["section"] == "start" and back[0]["part"] == "start"
                and back[0]["input"] == ("buildcraftenergy:oil", 1234)
                and back[0]["output"] == ("buildcraftenergy:oil", 456)
                and back[0]["end_input"] == ("buildcraftenergy:oil_heat_1", 789)
                and back[0]["end_output"] == ("buildcraftenergy:oil_heat_1", 321)
                and back[0]["owner"] == owner
                and back[-1]["section"] == "end" and back[-1]["part"] == "end"
                and back[-1]["input"] == ("buildcraftenergy:oil_heat_1", 789)
                and back[-1]["output"] == ("buildcraftenergy:oil_heat_1", 321),
                {"start": back[0], "end": back[-1]})

    # A 2-block chain is not a valid structure but BCCE still rotates both blocks to the opposite
    # facing (findAdjacentExchangers returns both).
    pair = [(3, TOP, 8), (3, TOP, 7)]
    for pos in pair:
        game.set(pos, f"{HEAT}[facing=east]")
    game.wait(6)
    wrench_click(pair[0], "heat rotate: crosshair on a 2-block dissolved pair")
    game.wait(4)
    pair_blocks = [game.block(pos) for pos in pair]
    checks.that("heat rotate: a 2-block dissolved pair turns both blocks to the opposite facing",
                all("facing=west" in block and "part=middle" in block for block in pair_blocks),
                pair_blocks)


def heat_drop(game, checks):
    game.new_world("heatdrop")

    def expected_shards(fluids):
        wanted = {}
        for fluid, amount in fluids.items():
            parts = []
            while amount > 500:
                parts.append(500)
                amount -= 500
            if amount:
                parts.append(amount)
            wanted[fluid] = sorted(parts)
        return wanted

    def check_shards(label, fluids):
        shards = shard_drops(game)
        by_fluid = {}
        for fluid, amount in shards:
            by_fluid.setdefault(fluid, []).append(amount)
        got = {fluid: sorted(amounts) for fluid, amounts in by_fluid.items()}
        want = expected_shards(fluids)
        checks.that(label, got == want,
                    {"want": want, "got": got, "shards": shards})

    # Break the Start of a 3-chain: its own tanks and container slot drop, and dissolving the
    # remaining 2 blocks drops the End's tanks exactly once. heat_slots_menu leaves a stone in the
    # same start's slot and setblock onto an identical state keeps the block entity, so clear first.
    for pos in chain_positions((10, TOP, 2), "north", 3):
        game.set(pos, "minecraft:air")
    game.wait(4)
    chain = make_heat_chain(game, (10, TOP, 2), "north", 3)
    start, middle, end = chain
    set_heat_tank(game, start, "input", "oil", 1700)
    set_heat_tank(game, start, "output", "oil_heat_1", 600)
    set_heat_tank(game, end, "input", "lava", 900)
    set_heat_tank(game, end, "output", "oil_heat_2", 150)
    game.raw("container", *start, "minecraft:stone", 1, timeout=30)
    game.wait(3)
    slots = game.raw("container", *start, timeout=30)["slots"]
    checks.that("heat drop: the start's container slot holds the stone fixture",
                any(slot and slot.get("item") == "minecraft:stone" for slot in slots), slots)
    game.command("kill @e[type=minecraft:item]")
    game.stand(start[0], TOP, start[2] + 3)
    checks.aimed("heat drop: crosshair on the start section about to be broken", start)
    reply = game.raw("break", *start, timeout=60)
    game.wait(10)
    shards = shard_drops(game)
    by_fluid = {}
    for fluid, amount in shards:
        by_fluid.setdefault(fluid, []).append(amount)
    want = expected_shards({
        "buildcraftenergy:oil": 1700,
        "buildcraftenergy:oil_heat_1": 600,
        "minecraft:lava": 900,
        "buildcraftenergy:oil_heat_2": 150,
    })
    got = {fluid: sorted(amounts) for fluid, amounts in by_fluid.items()}
    dropped_items = item_drops(game)
    checks.that("heat drop: breaking the start drops both sections' four tanks as 500 mB shards",
                got == want, {"want": want, "got": got, "reply": reply})
    checks.that("heat drop: the start's container-slot item drops with the block",
                any(item == "minecraft:stone" and count == 1 for item, count in dropped_items),
                dropped_items)
    checks.that("heat drop: the remaining 2 blocks dissolve after the start is removed",
                "air" in game.block(start)
                and heat_info(game, middle)["section"] == "none"
                and heat_info(game, end)["section"] == "none",
                {"start": game.block(start), "middle": heat_info(game, middle),
                 "end": heat_info(game, end)})

    # Break a middle of a 4-chain: the hole splits both sides and every remaining section drops
    # its tanks once.
    chain4 = make_heat_chain(game, (2, TOP, 8), "east", 4)
    s4, m4, e4 = chain4[0], chain4[1], chain4[-1]
    set_heat_tank(game, s4, "input", "oil", 1234)
    set_heat_tank(game, s4, "output", "oil_heat_1", 567)
    set_heat_tank(game, e4, "input", "lava", 890)
    set_heat_tank(game, e4, "output", "oil_heat_2", 234)
    game.command("kill @e[type=minecraft:item]")
    game.stand(m4[0] + 3, TOP, m4[2])
    checks.aimed("heat drop: crosshair on the middle section of a 4-block chain", m4)
    reply = game.raw("break", *m4, timeout=60)
    game.wait(10)
    shards = shard_drops(game)
    by_fluid = {}
    for fluid, amount in shards:
        by_fluid.setdefault(fluid, []).append(amount)
    want = expected_shards({
        "buildcraftenergy:oil": 1234,
        "buildcraftenergy:oil_heat_1": 567,
        "minecraft:lava": 890,
        "buildcraftenergy:oil_heat_2": 234,
    })
    got = {fluid: sorted(amounts) for fluid, amounts in by_fluid.items()}
    checks.that("heat drop: breaking a middle drops both ends' tanks once without duplication",
                got == want and "air" in game.block(m4)
                and all(heat_info(game, pos)["section"] == "none" for pos in (s4, chain4[2], e4)),
                {"want": want, "got": got, "reply": reply})

    # Break the End of a 3-chain: the End drops its tanks at once and the dissolving Start drops
    # its own.
    chain3 = make_heat_chain(game, (10, TOP, 9), "north", 3)
    s3, e3 = chain3[0], chain3[-1]
    set_heat_tank(game, s3, "input", "oil", 700)
    set_heat_tank(game, s3, "output", "oil_heat_1", 800)
    set_heat_tank(game, e3, "input", "lava", 600)
    set_heat_tank(game, e3, "output", "oil_heat_2", 950)
    game.command("kill @e[type=minecraft:item]")
    game.stand(e3[0], TOP, e3[2] + 3)
    checks.aimed("heat drop: crosshair on the end section about to be broken", e3)
    reply = game.raw("break", *e3, timeout=60)
    game.wait(10)
    shards = shard_drops(game)
    by_fluid = {}
    for fluid, amount in shards:
        by_fluid.setdefault(fluid, []).append(amount)
    want = expected_shards({
        "buildcraftenergy:oil": 700,
        "buildcraftenergy:oil_heat_1": 800,
        "minecraft:lava": 600,
        "buildcraftenergy:oil_heat_2": 950,
    })
    got = {fluid: sorted(amounts) for fluid, amounts in by_fluid.items()}
    checks.that("heat drop: breaking the end drops all four tanks once",
                got == want and "air" in game.block(e3)
                and all(heat_info(game, pos)["section"] == "none" for pos in chain3[:2]),
                {"want": want, "got": got, "reply": reply})

    # Growing a valid 5-chain to 6 blocks dissolves it and drops its tanks; cutting it back to 5
    # makes a clean chain with no duplicated drops.
    long5 = make_heat_chain(game, (2, TOP, 8), "east", 5)
    sixth = chain_positions((2, TOP, 8), "east", 6)[5]
    ls, le = long5[0], long5[-1]
    set_heat_tank(game, ls, "input", "oil", 1200)
    set_heat_tank(game, ls, "output", "oil_heat_1", 500)
    set_heat_tank(game, le, "input", "lava", 700)
    set_heat_tank(game, le, "output", "oil_heat_2", 400)
    game.command("kill @e[type=minecraft:item]")
    game.set(sixth, f"{HEAT}[facing=east]")
    game.wait(10)
    shards = shard_drops(game)
    by_fluid = {}
    for fluid, amount in shards:
        by_fluid.setdefault(fluid, []).append(amount)
    want = expected_shards({
        "buildcraftenergy:oil": 1200,
        "buildcraftenergy:oil_heat_1": 500,
        "minecraft:lava": 700,
        "buildcraftenergy:oil_heat_2": 400,
    })
    got = {fluid: sorted(amounts) for fluid, amounts in by_fluid.items()}
    checks.that("heat drop: a 6-block chain dissolves and drops its tanks",
                got == want
                and all(heat_info(game, pos)["section"] == "none" for pos in long5),
                {"want": want, "got": got})
    game.set(sixth, "minecraft:air")
    game.wait(10)
    five = [heat_info(game, pos) for pos in long5]
    shards_after = shard_drops(game)
    checks.that("heat drop: cutting the 6-chain to 5 forms a fresh empty chain without extra drops",
                five[0]["section"] == "start" and five[0]["middle_count"] == 3
                and five[-1]["section"] == "end"
                and all(amount == 0 for amount in heat_amounts(five[0]).values())
                and all(amount == 0 for amount in heat_amounts(five[-1]).values())
                and len(shards_after) == len(shards),
                {"start": five[0], "end": five[-1],
                 "shards_before": len(shards), "shards_after": len(shards_after)})


def heat_output(game, checks):
    game.new_world("heatout")
    chain = make_heat_chain(game, (10, TOP, 2), "north", 3)
    start, middle, end = chain
    # Correct targets: the Start's clockwise (east) neighbour, and the End's block above.
    start_target = (start[0] + 1, TOP, start[2])
    end_target = (end[0], TOP + 1, end[2])
    # Decoys on faces BCCE never uses.
    decoys = [
        (start[0], TOP + 1, start[2]),
        (start[0], TOP, start[2] + 2),
        (end[0] - 1, TOP, end[2]),
        (end[0], TOP, end[2] + 2),
    ]
    for pos in decoys:
        game.set(pos, "buildcraftfactory:tank")
    game.wait(12)
    set_heat_tank(game, start, "output", "oil", 1200)
    set_heat_tank(game, end, "output", "oil_heat_1", 1300)
    game.wait(10)
    decoy_levels = [tank_level(game, pos) for pos in decoys]
    info = heat_info(game, start)
    checks.that("heat output: wrong-side tanks receive nothing from the outputs",
                all(level[1] == 0 for level in decoy_levels)
                and info["output"] == ("buildcraftenergy:oil", 1200)
                and info["end_output"] == ("buildcraftenergy:oil_heat_1", 1300),
                {"decoys": decoy_levels,
                 "output": info["output"], "end_output": info["end_output"]})

    # Start output: at most 1 000 mB per tick into the clockwise neighbour's facing side.
    game.set(start_target, "buildcraftfactory:tank")
    game.wait(10)
    checks.that("heat output: the start drains its output into its clockwise neighbour",
                tank_level(game, start_target)[0:2] == ("buildcraftenergy:oil", 1200)
                and heat_info(game, start)["output"] is None,
                {"target": tank_level(game, start_target),
                 "info": heat_info(game, start)})
    def out_amount(info, key):
        value = info[key]
        return value[1] if value else 0

    start_baseline = tank_level(game, start_target)[1]
    start_trials = 0
    start_best = None
    while start_trials < 6:
        start_trials += 1
        t_start = set_heat_tank(game, start, "output", "oil", 2000)
        samples = []
        for _ in range(10):
            info = heat_info(game, start)
            amount = out_amount(info, "output")
            samples.append((info["time"], amount))
            if amount == 0:
                break
        if any(0 < amount < 2000 for _, amount in samples):
            start_best = (t_start, samples)
            break
        for _ in range(10):
            if out_amount(heat_info(game, start), "output") == 0:
                break
            game.wait(1)
    checks.that("heat output: the start pushes at most 1000 mB/t into its clockwise neighbour",
                start_best is not None and start_best[0] is not None
                and start_best[1][-1][1] == 0
                and all(dt > 0 and 0 <= delta <= 1000 * dt
                        for dt, delta in zip(
                            [b[0] - a[0] for a, b in zip(start_best[1], start_best[1][1:])],
                            [a[1] - b[1] for a, b in zip(start_best[1], start_best[1][1:])]))
                and sum(a[1] - b[1] for a, b in zip(start_best[1], start_best[1][1:]))
                + (2000 - start_best[1][0][1]) == 2000
                and tank_level(game, start_target)[0] == "buildcraftenergy:oil",
                {"trials": start_trials, "best": start_best,
                 "target": tank_level(game, start_target)})
    for _ in range(20):
        if heat_info(game, start)["output"] is None:
            break
        game.wait(2)
    final_target = tank_level(game, start_target)
    checks.that("heat output: the rest of the start output drains to the same neighbour",
                final_target[0] == "buildcraftenergy:oil"
                and final_target[1] == start_baseline + 2000 * start_trials
                and heat_info(game, start)["output"] is None,
                final_target)

    # End output: only the block directly above, at most 1 000 mB per tick.
    game.set(end_target, "buildcraftfactory:tank")
    game.wait(10)
    checks.that("heat output: the end drains its output into the block above",
                tank_level(game, end_target)[0:2] == ("buildcraftenergy:oil_heat_1", 1300)
                and heat_info(game, start)["end_output"] is None,
                {"target": tank_level(game, end_target),
                 "info": heat_info(game, start)})
    end_baseline = tank_level(game, end_target)[1]
    end_trials = 0
    end_best = None
    while end_trials < 6:
        end_trials += 1
        t_start = set_heat_tank(game, end, "output", "oil_heat_1", 2000)
        samples = []
        for _ in range(10):
            info = heat_info(game, start)
            amount = out_amount(info, "end_output")
            samples.append((info["time"], amount))
            if amount == 0:
                break
        if any(0 < amount < 2000 for _, amount in samples):
            end_best = (t_start, samples)
            break
        for _ in range(10):
            if out_amount(heat_info(game, start), "end_output") == 0:
                break
            game.wait(1)
    checks.that("heat output: the end pushes at most 1000 mB/t into the block above",
                end_best is not None and end_best[0] is not None
                and end_best[1][-1][1] == 0
                and all(dt > 0 and 0 <= delta <= 1000 * dt
                        for dt, delta in zip(
                            [b[0] - a[0] for a, b in zip(end_best[1], end_best[1][1:])],
                            [a[1] - b[1] for a, b in zip(end_best[1], end_best[1][1:])]))
                and sum(a[1] - b[1] for a, b in zip(end_best[1], end_best[1][1:]))
                + (2000 - end_best[1][0][1]) == 2000
                and tank_level(game, end_target)[0] == "buildcraftenergy:oil_heat_1",
                {"trials": end_trials, "best": end_best,
                 "target": tank_level(game, end_target)})
    for _ in range(20):
        if heat_info(game, start)["end_output"] is None:
            break
        game.wait(2)
    final_target = tank_level(game, end_target)
    checks.that("heat output: the rest of the end output drains to the block above",
                final_target[0] == "buildcraftenergy:oil_heat_1"
                and final_target[1] == end_baseline + 2000 * end_trials
                and heat_info(game, start)["end_output"] is None,
                final_target)


def heat_owner(game, checks):
    game.new_world("heatowner")
    game.command("clear")
    game.give(HEAT, 1)
    pos = (4, TOP, 8)
    game.place(pos, HEAT)
    placed = game.block(pos)
    facing_match = re.search(r"facing=(\w+)", placed)
    facing = facing_match.group(1) if facing_match else None
    name = player_name(game)
    info = heat_info(game, pos)
    checks.that("heat owner: a player-placed exchanger records the placing player's name",
                HEAT in placed and facing is not None and name
                and info["owner"] == name,
                {"block": placed, "owner": info["owner"], "player": name})
    if facing is None:
        return
    chain = chain_positions(pos, facing, 3)
    game.set(chain[1], f"{HEAT}[facing={facing}]")
    game.set(chain[2], f"{HEAT}[facing={facing}]")
    game.wait(8)
    start, middle, end = chain
    info = heat_info(game, start)
    checks.that("heat owner: the player-placed block becomes the chain start and keeps its owner",
                info["section"] == "start" and info["owner"] == name,
                info)

    # A chain laid down by /setblock has no owner until a player opens its menu, as
    # TileBC_Neptune.onPlayerOpen claims it in BCCE.
    bare = make_heat_chain(game, (9, TOP, 9), "north", 3)
    checks.that("heat owner: a chain placed without a player has no owner",
                heat_info(game, bare[0])["owner"] in ("", "-"),
                heat_info(game, bare[0]))
    game.command("clear")
    game.wait(2)
    game.stand(bare[0][0], TOP, bare[0][2] + 2)
    checks.aimed("heat owner: crosshair on the unowned chain's start to open its menu", bare[0])
    game.raw("interact", *bare[0], "south", timeout=60)
    game.wait(8)
    if screen(game) == "container":
        game.raw("close", timeout=20)
        game.wait(3)
    checks.that("heat owner: opening the menu claims the controller for the opening player",
                heat_info(game, bare[0])["owner"] == name,
                {"owner": heat_info(game, bare[0])["owner"], "player": name})


def heat_persist(game, checks):
    world = game.new_world("heatpersist")
    game.command("clear")
    game.give(HEAT, 1)
    pos = (8, TOP, 8)
    game.place(pos, HEAT)
    placed = game.block(pos)
    facing_match = re.search(r"facing=(\w+)", placed)
    facing = facing_match.group(1) if facing_match else "east"
    chain = chain_positions(pos, facing, 4)
    for at in chain[1:]:
        game.set(at, f"{HEAT}[facing={facing}]")
    game.wait(8)
    start, end = chain[0], chain[-1]
    set_heat_tank(game, start, "input", "oil", 1357)
    set_heat_tank(game, start, "output", "oil", 468)
    set_heat_tank(game, end, "input", "oil_heat_1", 791)
    set_heat_tank(game, end, "output", "oil_heat_1", 246)
    set_heat_progress(game, start, 0, 1)
    game.wait(2)
    owner = heat_info(game, start)["owner"]
    checks.that("heat persist: the fixture has an owner, a preparing chain and four tanks",
                owner not in ("", "-") and heat_info(game, start)["state"] == 1
                and heat_info(game, start)["middle_count"] == 2,
                heat_info(game, start))

    def core(at):
        info = heat_info(game, at)
        return {
            "section": info["section"],
            "part": info["part"],
            "facing": info["facing"],
            "middle_count": info["middle_count"],
            "end": info["end"],
            "has_end": info["has_end"],
            "state": info["state"],
            "owner": info["owner"],
            "input": info["input"],
            "output": info["output"],
            "end_input": info["end_input"],
            "end_output": info["end_output"],
        }

    before_start = heat_info(game, start)
    before_cores = [core(at) for at in chain]
    before_blocks = [game.block(at) for at in chain]
    (EVIDENCE / "heat-persist-before.json").write_text(
        json.dumps({"start": before_start, "cores": before_cores, "blocks": before_blocks},
                   ensure_ascii=False, indent=2) + "\n")

    game.title()
    game.stop()
    game.start()
    game.open_world(world)
    game.wait(2)
    after_start = heat_info(game, start)
    after_cores = [core(at) for at in chain]
    after_blocks = [game.block(at) for at in chain]
    dt = after_start["time"] - before_start["time"]
    (EVIDENCE / "heat-persist-after.json").write_text(
        json.dumps({"start": after_start, "cores": after_cores, "blocks": after_blocks,
                    "dt": dt}, ensure_ascii=False, indent=2) + "\n")
    checks.that("heat persist: tanks, sections, owner and block states survive a new process",
                after_cores == before_cores and after_blocks == before_blocks,
                {"before": before_cores, "after": after_cores,
                 "before_blocks": before_blocks, "after_blocks": after_blocks})
    checks.that("heat persist: the warm-up progress stays on the same clock across the restart",
                after_start["state"] == 1 and after_start["progress"] < 120
                and before_start["progress"] + dt < 120
                and after_start["progress"] == before_start["progress"] + dt,
                {"before": before_start["progress"], "after": after_start["progress"],
                 "dt": dt, "time_before": before_start["time"],
                 "time_after": after_start["time"]})

    # Reset a small progress, leave the area so the chunk unloads for 120 ticks, and come back.
    # A Preparing chain must not advance while unloaded and must still have its state and tanks.
    set_heat_progress(game, start, 10, 1)
    game.wait(1)
    before_unload = heat_info(game, start)
    before_unload_core = [core(at) for at in chain]
    game.command("tp @s 20000 100 20000")
    game.wait(120)
    unloads = {}
    for at in chain:
        line = game.command(f"bc heat unloads {at[0]} {at[1]} {at[2]}")[0]
        unloads[str(at)] = int(line.rsplit("=", 1)[1])
    game.stand(0, TOP, 0)
    game.wait(5)
    after_unload = heat_info(game, start)
    after_unload_core = [core(at) for at in chain]
    (EVIDENCE / "heat-persist-unload.json").write_text(
        json.dumps({"before": before_unload, "after": after_unload, "unloads": unloads},
                   ensure_ascii=False, indent=2) + "\n")
    checks.that("heat persist: leaving the area really unloads the exchanger chunk",
                all(count > 0 for count in unloads.values()), unloads)
    checks.that("heat persist: unloading and returning preserves tanks, owner, visible state and sections",
                after_unload_core == before_unload_core
                and after_unload["visible"][:3] == before_unload["visible"][:3],
                {"before": before_unload, "after": after_unload})
    checks.that("heat persist: the warm-up did not advance during the 120 unloaded ticks",
                after_unload["state"] == 1 and after_unload["progress"] < 120
                and after_unload["progress"] >= before_unload["progress"]
                and after_unload["progress"] - before_unload["progress"]
                < (after_unload["time"] - before_unload["time"]) - 60,
                {"before": before_unload["progress"], "after": after_unload["progress"],
                 "time_before": before_unload["time"], "time_after": after_unload["time"]})


def refinery(game, checks):
    """Oil tank -> heat exchanger -> distiller -> storage tanks, all direct and adjacent.

    The exchanger heats oil (Start input) to oil_heat_1 at the End output and cools oil_heat_2
    (End input) to oil_heat_1 at the Start output.  The Start output pushes into the adjacent
    distiller, which distils oil_heat_1 into gas and liquid.  Every interface is the real fluid
    capability on the touching faces; pipes are exercised separately in `refinery_pipe`.
    """
    game.new_world("refinery")
    wanted = recipe("distiller.json", "buildcraftenergy:oil_heat_1")
    chain = make_heat_chain(game, (10, TOP, 2), "north", 4)
    start, end = chain[0], chain[-1]
    distiller = (start[0] + 1, TOP, start[2])
    gas_tank = (distiller[0], TOP + 1, distiller[2])
    liquid_tank = (distiller[0], TOP - 1, distiller[2])
    heated_tank = (end[0], TOP + 1, end[2])
    oil_tank = (start[0], TOP - 1, start[2])
    hot_tank = (end[0] - 1, TOP, end[2])
    engine_pos = (distiller[0], TOP, distiller[2] + 1)
    power_pos = (engine_pos[0], TOP - 1, engine_pos[2])

    game.set(distiller, f"{DISTILLER}[facing=north]")
    game.set(engine_pos, f"{ENGINE}[type=creative,facing=north]")
    game.command(f"data merge block {engine_pos[0]} {engine_pos[1]} {engine_pos[2]} {{CurrentOutputIndex:1}}")
    for pos in (oil_tank, hot_tank, heated_tank, gas_tank, liquid_tank):
        game.set(pos, "buildcraftfactory:tank")
    game.wait(12)

    info = heat_info(game, start)
    checks.that("refinery: the 4-segment chain runs north with its end to the west",
                info["section"] == "start" and info["middle_count"] == 2
                and info["facing"] == "north" and info["has_end"]
                and info["end"] == f"{end[0]},{end[1]},{end[2]}",
                info)
    placed = put_tank(game, oil_tank, "oil", 1000)
    placed_hot = put_tank(game, hot_tank, "oil_heat_2", 1000)
    checks.that("refinery: the two source tanks take the 1 000 mB charges",
                placed == 1000 and placed_hot == 1000
                and tank_level(game, oil_tank)[0:2] == ("buildcraftenergy:oil", 1000)
                and tank_level(game, hot_tank)[0:2] == ("buildcraftenergy:oil_heat_2", 1000),
                {"oil": tank_level(game, oil_tank), "hot": tank_level(game, hot_tank)})

    moved_oil = move_fluid(game, oil_tank, "up", start, "down", 1000)
    moved_hot = move_fluid(game, hot_tank, "east", end, "west", 1000)
    after_moves = heat_info(game, start)
    checks.that("refinery: adjacent capabilities load the cold input with oil and the hot input with oil_heat_2",
                moved_oil == 1000 and moved_hot == 1000
                and after_moves["input"] == ("buildcraftenergy:oil", 1000)
                and after_moves["end_input"] == ("buildcraftenergy:oil_heat_2", 1000)
                and tank_level(game, oil_tank)[1] == 0
                and tank_level(game, hot_tank)[1] == 0,
                {"oil_moved": moved_oil, "hot_moved": moved_hot, "info": after_moves})

    game.wait(2)
    before_engine = engine(game, engine_pos)
    before_state = machine_state(game, distiller)
    recipes_done = 1000 // wanted["input"]["amount_mb"]
    gas_need = recipes_done * wanted["gas"]["amount_mb"]
    liquid_need = recipes_done * wanted["liquid"]["amount_mb"]
    checks.that("refinery: the distiller starts with an empty battery and no escrow",
                before_state["battery"] == 0 and before_state["distill_power"] == 0
                and before_state["pending"] == 0, before_state)
    game.set(power_pos, "minecraft:redstone_block")

    steps = []
    bad = []
    previous_liquid = 0
    saw_running = False
    saw_products = False
    finished = False
    for _ in range(140):
        game.wait(10)
        heat = heat_info(game, start)
        tanks, _ = contents(game, distiller)
        start_in = heat["input"][1] if heat["input"] else 0
        end_in = heat["end_input"][1] if heat["end_input"] else 0
        dist_in = tanks.get("in", (None, 0, 0))[1]
        gas_out = tanks.get("gasOut", (None, 0, 0))[1]
        liquid_out = tanks.get("liquidOut", (None, 0, 0))[1]
        step = {
            "time": heat["time"],
            "state": heat["state"],
            "progress": heat["progress"],
            "oil_left": start_in,
            "hot_left": end_in,
            "start_output": heat["output"],
            "end_output": heat["end_output"],
            "distiller_in": dist_in,
            "distiller_gas": gas_out,
            "distiller_liquid": liquid_out,
            "heated_tank": list(tank_level(game, heated_tank)),
        }
        steps.append(step)
        if heat["state"] == 2:
            saw_running = True
        if liquid_out > 0 or gas_out > 0:
            saw_products = True
        if start_in != end_in:
            bad.append({"why": "heat sides consumed different amounts", **step})
        if gas_out != wanted["gas"]["amount_mb"] * liquid_out:
            bad.append({"why": "gas/liquid ratio is not the recipe's", **step})
        if liquid_out < previous_liquid:
            bad.append({"why": "distiller liquid output went backwards", **step})
        if dist_in < 0 or dist_in > 4000:
            bad.append({"why": "distiller input out of range", **step})
        previous_liquid = liquid_out
        if (start_in == 0 and end_in == 0 and dist_in == 0
                and liquid_out == liquid_need and gas_out == gas_need):
            finished = True
            break

    checks.that("refinery: the line warms up, runs and distils all 1 000 mB of oil_heat_1",
                finished and saw_running and saw_products,
                {"finished": finished, "saw_running": saw_running,
                 "saw_products": saw_products, "steps": len(steps)})
    checks.that("refinery: every 10-tick step keeps both heat sides, the recipe ratio and monotonic output",
                bad == [],
                {"bad": bad[:3], "steps": len(steps)})
    (EVIDENCE / "refinery-steps.json").write_text(
        json.dumps({"steps": steps, "bad": bad}, ensure_ascii=False, indent=2) + "\n")

    final_heat = heat_info(game, start)
    heated = tank_level(game, heated_tank)
    gas_before = contents(game, distiller)[0]
    gas_moved = move_fluid(game, distiller, "up", gas_tank, "down", 10000)
    liquid_moved = move_fluid(game, distiller, "down", liquid_tank, "up", 10000)
    gas_stored = tank_level(game, gas_tank)
    liquid_stored = tank_level(game, liquid_tank)
    dist_after, _ = contents(game, distiller)
    checks.that("refinery: the heated output fills the tank above the end with 1 000 mB oil_heat_1",
                final_heat["end_output"] is None
                and heated[0] == "buildcraftenergy:oil_heat_1" and heated[1] == 1000,
                {"heat": final_heat, "heated": heated})
    checks.that("refinery: the Start output reached the adjacent distiller without a pipe",
                final_heat["output"] is None
                and gas_before.get("in", (None, 0, 0))[1] == 0,
                {"heat": final_heat, "distiller": gas_before})
    checks.that("refinery: the distiller's gas and liquid move into their storage tanks",
                gas_moved == gas_need and liquid_moved == liquid_need
                and gas_stored[0] == wanted["gas"]["fluid"] and gas_stored[1] == gas_need
                and liquid_stored[0] == wanted["liquid"]["fluid"] and liquid_stored[1] == liquid_need
                and dist_after.get("gasOut", (None, 0, 0))[1] == 0
                and dist_after.get("liquidOut", (None, 0, 0))[1] == 0,
                {"gas_moved": gas_moved, "liquid_moved": liquid_moved,
                 "gas": gas_stored, "liquid": liquid_stored, "distiller": dist_after})
    checks.that("refinery: 1 000 mB oil + 1 000 mB oil_heat_2 balance to 1 000 oil_heat_1 plus the recipe's products",
                heated[1] + gas_stored[1] + liquid_stored[1] == 1000 + gas_need + liquid_need
                and tank_level(game, oil_tank)[1] == 0
                and tank_level(game, hot_tank)[1] == 0,
                {"heated": heated, "gas": gas_stored, "liquid": liquid_stored,
                 "oil_source": tank_level(game, oil_tank),
                 "hot_source": tank_level(game, hot_tank)})

    game.set(power_pos, "minecraft:stone")
    game.wait(4)
    after_engine = engine(game, engine_pos)
    after_state = machine_state(game, distiller)
    after_mj = mj(game, distiller)
    generated = after_engine["gen"] - before_engine["gen"]
    pushed = after_engine["pushed"] - before_engine["pushed"]
    recipe_power = wanted["power_uj"]
    spent = pushed - after_state["battery"] - after_state["distill_power"] - after_state["pending"]
    (EVIDENCE / "refinery-power.json").write_text(
        json.dumps({"before_engine": before_engine, "after_engine": after_engine,
                    "before_state": before_state, "after_state": after_state,
                    "after_mj": after_mj, "recipes": recipes_done,
                    "recipe_power": recipe_power, "spent": spent},
                   ensure_ascii=False, indent=2) + "\n")
    checks.that("refinery: the creative engine generated exactly what it pushed",
                generated == pushed and after_engine["power"] == 0,
                (before_engine, after_engine))
    checks.that("refinery: the distiller battery and MJ capability agree after the run",
                after_mj is not None and after_mj[0] == after_state["battery"]
                and after_mj[1] == 1_024_000_000,
                (after_mj, after_state))
    checks.that("refinery: engine push = battery + pending + recipe energy for every complete recipe",
                pushed == after_state["battery"] + after_state["distill_power"]
                + after_state["pending"] + recipes_done * recipe_power
                and spent == recipes_done * recipe_power,
                {"generated": generated, "pushed": pushed, "state": after_state,
                 "spent": spent, "want_spent": recipes_done * recipe_power})


def refinery_pipe(game, checks):
    """The same oil line with fluid pipes for the feeds, the Start output and the two outputs."""
    game.new_world("refinerypipe")
    wanted = recipe("distiller.json", "buildcraftenergy:oil_heat_1")
    recipes_done = 1000 // wanted["input"]["amount_mb"]
    gas_need = recipes_done * wanted["gas"]["amount_mb"]
    liquid_need = recipes_done * wanted["liquid"]["amount_mb"]
    chain = make_heat_chain(game, (10, TOP, 4), "north", 4)
    start, end = chain[0], chain[-1]

    distiller = (11, TOP, 5)
    gold_out = (11, TOP, 4)
    oil_tank = (12, TOP - 1, 2)
    wood_oil = (11, TOP - 1, 2)
    gold_oil = [(10, TOP - 1, 2), (10, TOP - 1, 3), (10, TOP - 1, 4)]
    hot_tank = (6, TOP, 5)
    wood_hot = (6, TOP, 4)
    heated_tank = (end[0], TOP + 1, end[2])
    gas_tank = (10, TOP + 1, 5)
    wood_gas = (11, TOP + 1, 5)
    liquid_tank = (12, TOP - 1, 5)
    wood_liquid = (11, TOP - 1, 5)
    dist_engine = (11, TOP, 6)
    dist_power = (11, TOP - 1, 6)
    pipe_engines = {
        "oil": ((11, TOP, 2), "down", (12, TOP, 2)),
        "hot": ((6, TOP + 1, 4), "down", (5, TOP + 1, 4)),
        "gas": ((11, TOP + 2, 5), "down", (12, TOP + 2, 5)),
        "liquid": ((11, TOP - 2, 5), "up", (12, TOP - 2, 5)),
    }

    game.set(distiller, f"{DISTILLER}[facing=north]")
    game.set(dist_engine, f"{ENGINE}[type=creative,facing=north]")
    game.command(f"data merge block {dist_engine[0]} {dist_engine[1]} {dist_engine[2]} {{CurrentOutputIndex:1}}")
    game.set(gold_out, f"{PIPE}[kind=gold_fluid]")
    for at in gold_oil:
        game.set(at, f"{PIPE}[kind=gold_fluid]")
    for at in (wood_oil, wood_hot, wood_gas, wood_liquid):
        game.set(at, f"{PIPE}[kind=wood_fluid]")
    for at in (oil_tank, hot_tank, heated_tank, gas_tank, liquid_tank):
        game.set(at, "buildcraftfactory:tank")
    for _, (engine_at, facing, _) in pipe_engines.items():
        game.set(engine_at, f"{ENGINE}[type=creative,facing={facing}]")
    game.wait(24)

    game.bc("pipe", "dir", *wood_oil, "east")
    game.bc("pipe", "dir", *wood_hot, "south")
    game.bc("pipe", "dir", *wood_gas, "down")
    game.bc("pipe", "dir", *wood_liquid, "up")
    game.wait(10)

    placed_oil = put_tank(game, oil_tank, "oil", 1000)
    placed_hot = put_tank(game, hot_tank, "oil_heat_2", 1000)
    checks.that("refinery pipe: the two source tanks take the 1 000 mB charges for the wood pipes",
                placed_oil == 1000 and placed_hot == 1000
                and tank_level(game, oil_tank)[0:2] == ("buildcraftenergy:oil", 1000)
                and tank_level(game, hot_tank)[0:2] == ("buildcraftenergy:oil_heat_2", 1000),
                {"oil": tank_level(game, oil_tank), "hot": tank_level(game, hot_tank)})
    game.wait(4)
    before_engine = engine(game, dist_engine)
    before_state = machine_state(game, distiller)
    checks.that("refinery pipe: the distiller starts with an empty battery and no escrow",
                before_state["battery"] == 0 and before_state["distill_power"] == 0
                and before_state["pending"] == 0, before_state)
    for _, (_, _, redstone_at) in pipe_engines.items():
        game.set(redstone_at, "minecraft:redstone_block")
    game.set(dist_power, "minecraft:redstone_block")

    pipes = [gold_out] + gold_oil + [wood_oil, wood_hot, wood_gas, wood_liquid]
    pipe_fluids = {str(at): "buildcraftenergy:oil" for at in [wood_oil] + gold_oil}
    pipe_fluids[str(gold_out)] = "buildcraftenergy:oil_heat_1"
    pipe_fluids[str(wood_hot)] = "buildcraftenergy:oil_heat_2"
    pipe_fluids[str(wood_gas)] = wanted["gas"]["fluid"]
    pipe_fluids[str(wood_liquid)] = wanted["liquid"]["fluid"]
    steps = []
    bad = []
    saw_running = False
    saw_flow = False
    finished = False
    for _ in range(180):
        game.wait(10)
        heat = heat_info(game, start)
        tanks, _ = contents(game, distiller)
        levels = {
            "oil": tank_level(game, oil_tank),
            "hot": tank_level(game, hot_tank),
            "heated": tank_level(game, heated_tank),
            "gas": tank_level(game, gas_tank),
            "liquid": tank_level(game, liquid_tank),
        }
        probes = {str(at): pipe_probe(game, at) for at in pipes}
        start_in = heat["input"][1] if heat["input"] else 0
        end_in = heat["end_input"][1] if heat["end_input"] else 0
        dist_in = tanks.get("in", (None, 0, 0))[1]
        gas_out = tanks.get("gasOut", (None, 0, 0))[1]
        liquid_out = tanks.get("liquidOut", (None, 0, 0))[1]
        step = {
            "time": heat["time"],
            "state": heat["state"],
            "oil_left": start_in,
            "hot_left": end_in,
            "distiller": {"in": dist_in, "gasOut": gas_out, "liquidOut": liquid_out},
            "tanks": {name: list(value) for name, value in levels.items()},
            "pipes": {at: probe["total"] for at, probe in probes.items()},
        }
        steps.append(step)
        if heat["state"] == 2:
            saw_running = True
        if any(probe["total"] > 0 for probe in probes.values()):
            saw_flow = True
        for at, probe in probes.items():
            if probe["total"] > 0 and probe["fluid"] != pipe_fluids[at]:
                bad.append({"why": f"pipe {at} carried {probe['fluid']}", **step})
        if start_in < 0 or end_in < 0 or dist_in < 0 or gas_out < 0 or liquid_out < 0:
            bad.append({"why": "negative amount", **step})
        if dist_in > 0 and tanks["in"][0] != "buildcraftenergy:oil_heat_1":
            bad.append({"why": "distiller input holds the wrong fluid", **step})
        if gas_out > 0 and tanks["gasOut"][0] != wanted["gas"]["fluid"]:
            bad.append({"why": "distiller gas tank holds the wrong fluid", **step})
        if liquid_out > 0 and tanks["liquidOut"][0] != wanted["liquid"]["fluid"]:
            bad.append({"why": "distiller liquid tank holds the wrong fluid", **step})
        if levels["heated"][1] > 0 and levels["heated"][0] != "buildcraftenergy:oil_heat_1":
            bad.append({"why": "heated storage holds the wrong fluid", **step})
        if levels["gas"][1] > 0 and levels["gas"][0] != wanted["gas"]["fluid"]:
            bad.append({"why": "gas storage holds the wrong fluid", **step})
        if levels["liquid"][1] > 0 and levels["liquid"][0] != wanted["liquid"]["fluid"]:
            bad.append({"why": "liquid storage holds the wrong fluid", **step})
        if (levels["oil"][1] == 0 and levels["hot"][1] == 0
                and levels["heated"][0] == "buildcraftenergy:oil_heat_1"
                and levels["heated"][1] == 1000
                and levels["gas"][0] == wanted["gas"]["fluid"] and levels["gas"][1] == gas_need
                and levels["liquid"][0] == wanted["liquid"]["fluid"] and levels["liquid"][1] == liquid_need
                and start_in == 0 and end_in == 0
                and dist_in == 0 and gas_out == 0 and liquid_out == 0
                and all(probe["total"] == 0 for probe in probes.values())):
            finished = True
            break

    checks.that("refinery pipe: the wood-pipe feeds, gold route and output pipes run to completion",
                finished and saw_running and saw_flow and bad == [],
                {"finished": finished, "saw_running": saw_running, "saw_flow": saw_flow,
                 "bad": bad[:3], "steps": len(steps)})
    (EVIDENCE / "refinery-pipe-steps.json").write_text(
        json.dumps({"steps": steps, "bad": bad}, ensure_ascii=False, indent=2) + "\n")

    final_heat = heat_info(game, start)
    stored = {
        "heated": tank_level(game, heated_tank),
        "gas": tank_level(game, gas_tank),
        "liquid": tank_level(game, liquid_tank),
        "oil_source": tank_level(game, oil_tank),
        "hot_source": tank_level(game, hot_tank),
    }
    final_pipes = {str(at): pipe_probe(game, at) for at in pipes}
    checks.that("refinery pipe: the pipes carry the fluids and finish empty",
                all(probe["total"] == 0 for probe in final_pipes.values()),
                final_pipes)
    checks.that("refinery pipe: 1 000 mB oil + 1 000 mB oil_heat_2 become 1 000 heated oil_heat_1 plus products",
                stored["heated"][0] == "buildcraftenergy:oil_heat_1" and stored["heated"][1] == 1000
                and stored["gas"][0] == wanted["gas"]["fluid"] and stored["gas"][1] == gas_need
                and stored["liquid"][0] == wanted["liquid"]["fluid"] and stored["liquid"][1] == liquid_need
                and stored["oil_source"][1] == 0 and stored["hot_source"][1] == 0
                and final_heat["input"] is None and final_heat["end_input"] is None,
                {"stored": stored, "heat": final_heat, "steps": len(steps)})

    game.set(dist_power, "minecraft:stone")
    game.wait(4)
    after_engine = engine(game, dist_engine)
    after_state = machine_state(game, distiller)
    after_mj = mj(game, distiller)
    generated = after_engine["gen"] - before_engine["gen"]
    pushed = after_engine["pushed"] - before_engine["pushed"]
    recipe_power = wanted["power_uj"]
    spent = pushed - after_state["battery"] - after_state["distill_power"] - after_state["pending"]
    (EVIDENCE / "refinery-pipe-power.json").write_text(
        json.dumps({"before_engine": before_engine, "after_engine": after_engine,
                    "before_state": before_state, "after_state": after_state,
                    "after_mj": after_mj, "recipes": recipes_done,
                    "recipe_power": recipe_power, "spent": spent},
                   ensure_ascii=False, indent=2) + "\n")
    checks.that("refinery pipe: the distiller engine generated exactly what it pushed",
                generated == pushed and after_engine["power"] == 0,
                (before_engine, after_engine))
    checks.that("refinery pipe: engine push = battery + pending + recipe energy for every complete recipe",
                after_mj is not None and after_mj[0] == after_state["battery"]
                and after_mj[1] == 1_024_000_000
                and pushed == after_state["battery"] + after_state["distill_power"]
                + after_state["pending"] + recipes_done * recipe_power
                and spent == recipes_done * recipe_power,
                {"generated": generated, "pushed": pushed, "state": after_state,
                 "mj": after_mj, "spent": spent, "want_spent": recipes_done * recipe_power})


def gui(game, checks):
    """The 176x171 heat exchanger panel at 1280x720 / GUI scale 2."""
    game.title()
    game.stop()
    game.window = (1280, 720)
    game.scale = 2
    game.start()
    game.new_world("gui")
    chain = make_heat_chain(game, (10, TOP, 2), "north", 3)
    start, middle, end = chain
    game.raw("command", "clear", timeout=30)
    game.wait(2)
    game.stand(start[0], TOP, start[2] + 2)
    checks.aimed("heat gui: crosshair on the start section to open its menu", start)
    game.raw("interact", *start, "south", timeout=60)
    game.wait(15)

    widgets = ui_widgets(game)
    slot_bounds = [widgets.get(f"slot-{300 + index}", {}).get("bounds") for index in range(4)]
    expected = [(240, 117), (240, 158), (384, 106), (384, 148)]
    layout_ok = all(
        bounds is not None and len(bounds) >= 4
        and round(bounds[0]) == x and round(bounds[1]) == y
        and round(bounds[2]) == 16 and round(bounds[3]) == 16
        for bounds, (x, y) in zip(slot_bounds, expected)
    )
    checks.that("heat gui: the panel is centred at (232,94) with BCCE's four slot positions",
                screen(game) == "container" and layout_ok,
                {"screen": screen(game), "slots": slot_bounds})

    game.raw("scroll-at", 100, 60, 0, timeout=30)
    game.wait(20)
    empty = game.shot("heat-gui-empty.png")
    checks.that("heat gui: the screenshot is 1280x720 at GUI scale 2",
                picture(empty).size == (1280, 720), picture(empty).size)
    rect = ui_compare("heat-gui-empty", BCCE_HEAT / "empty-window.png", empty)
    checks.that(f"heat gui: the empty panel matches the BCCE baseline ({rect['pixel_match']:.4f})",
                rect["pixel_match"] >= 0.97, rect)

    gauges = [
        ("hot_in", 284, 125),
        ("cold_in", 293, 167),
        ("heated_out", 347, 115),
        ("cooled_out", 356, 156),
    ]
    empty_tips = {}
    for name, x, y in gauges:
        game.raw("scroll-at", x, y, 0, timeout=30)
        game.wait(15)
        shot = game.shot(f"heat-gui-tip-{name}.png")
        empty_tips[name] = changed_pixels(empty, shot)
    checks.that("heat gui: hovering each of the four tank gauges shows a tooltip",
                all(count > 100 for count, _ in empty_tips.values()), empty_tips)

    # A filled tank's tooltip names the fluid and amount: it differs from the empty tooltip in
    # the region above the gauge.
    game.raw("scroll-at", 100, 60, 0, timeout=30)
    game.wait(5)
    set_heat_tank(game, start, "input", "oil", 1000)
    game.wait(16)
    filled_plain = game.shot("heat-gui-filled-nohover.png")
    game.raw("scroll-at", 293, 167, 0, timeout=30)
    game.wait(15)
    filled_tip = game.shot("heat-gui-tip-cold-filled.png")
    filled_count, filled_bbox = changed_pixels(filled_plain, filled_tip)
    tooltip_region = (2 * 293 - 180, 2 * 167 - 120, 2 * 293 + 180, 316)
    empty_vs_filled = changed_pixels(empty, filled_tip, tooltip_region)
    checks.that("heat gui: a filled gauge's tooltip shows its fluid and amount above the gauge",
                filled_count > 100 and filled_bbox is not None
                and empty_vs_filled[0] > 30,
                {"count": filled_count, "bbox": filled_bbox,
                 "region_diff": empty_vs_filled})
    game.raw("scroll-at", 100, 60, 0, timeout=30)
    game.wait(10)

    # Help ledger: open it, hover all five BCCE help regions, and confirm each changes the text.
    game.raw("click-at", 221, 111, timeout=30)
    game.wait(40)
    hint = game.shot("heat-gui-help-hint.png")

    def purple(shot):
        return sum(
            1 for r, g, b in picture(shot).crop((120, 185, 464, 535)).getdata()
            if r > 105 and b > 170 and b > g + 40
        )

    checks.that("heat gui: the help ledger opens with its purple panel and hint",
                purple(hint) > 300, purple(hint))
    help_targets = gauges + [("progress", 320, 141)]
    help_diffs = {}
    for name, x, y in help_targets:
        game.raw("scroll-at", x, y, 0, timeout=30)
        game.wait(20)
        shot = game.shot(f"heat-gui-help-{name}.png")
        help_diffs[name] = changed_pixels(hint, shot, (120, 185, 464, 535))
    checks.that("heat gui: hovering each of the five help regions changes the open help ledger",
                all(count > 30 for count, _ in help_diffs.values()), help_diffs)

    game.raw("scroll-at", 100, 60, 0, timeout=30)
    game.raw("click-at", 221, 111, timeout=30)
    game.wait(30)
    name = player_name(game)
    owner = heat_info(game, start)["owner"]
    checks.that("heat gui: opening the menu recorded the player as the controller owner",
                owner == name, {"owner": owner, "player": name})
    game.raw("click-at", 419, 111, timeout=30)
    game.wait(40)
    owned = game.shot("heat-gui-owner.png")
    owner_img = picture(owned).crop((816, 185, 1160, 535))
    light = sum(1 for r, g, b in owner_img.getdata() if b > 200 and g > 180 and r > 150)
    dark = sum(
        1 for r, g, b in picture(owned).crop((840, 210, 1140, 320)).getdata()
        if max(r, g, b) - min(r, g, b) < 50 and r < 110
    )
    checks.that("heat gui: the owner ledger opens with its light panel and drawn text",
                light > 500 and dark > 30, {"light": light, "dark": dark})
    game.raw("click-at", 419, 111, timeout=30)
    game.wait(20)


RUN = {
    "split": split,
    "recipes": recipes,
    "ramp": ramp,
    "refund": refund,
    "faces": faces,
    "hand": hand,
    "drop": drop,
    "persist": persist,
    "stop_dimensions": stop_dimensions,
    "txn": txn,
    "heat_structure": heat_structure,
    "heat_flows": heat_flows,
    "heat_balance": heat_balance,
    "heat_faces": heat_faces,
    "heat_hand": heat_hand,
    "heat_slots_menu": heat_slots_menu,
    "heat_rotate": heat_rotate,
    "heat_drop": heat_drop,
    "heat_output": heat_output,
    "heat_owner": heat_owner,
    "heat_persist": heat_persist,
    "refinery": refinery,
    "refinery_pipe": refinery_pipe,
    "gui": gui,
    "advancement": advancement,
    "world_render": world_render,
    "perf": perf,
}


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
