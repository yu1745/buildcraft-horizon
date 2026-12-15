#!/usr/bin/env python3
"""Work package 01 (materials and basic items) in a real client, over the control socket.

  items     every id 01 registers: the client knows the item, its model and texture resolve, and it
            has an English and a Chinese name; the two debug items other packages own are left out
  tab       the main creative tab: its icon, its entries and their order, against the audit list
  craft     the gear chain for real in a crafting table, wood through diamond; then other recipes
            by their own ingredients, each read back from the result slot
  wrench    the real wrench: an engine turned a step at a time, three vanilla blocks turned (one
            needing the sneak), a pipe left alone by a click, then an engine, a pipe and a single
            pluggable taken by a left-click break and recovered
  brush     the paintbrush and the map location, as the items behave: a click paints a block, a
            clean brush washes it back, a map location records the spot it is used on
  pictures  every item icon in one picture, beside the mod's own textures; the laser beams

  tests/wp01.py [--task wp01] [--only items,tab,craft,wrench,brush,pictures]

The package is built first (./scripts/build.sh wp01). Every part gets a new world with a stone
platform at y=200; the worlds are deleted at the end. Screenshots, raw numbers and every command
with its reply go to evidence/wp01/. The exit code is 1 when a check fails. The client is started
here and stopped by its own pid, never by name.
"""
import argparse
import hashlib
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

EVIDENCE = ROOT / "evidence" / "wp01"
TOP = 200
NS = "buildcraftcore"
WRENCH = NS + ":wrench"
GEARS = [NS + ":gears/gear_" + kind for kind in ("wood", "stone", "iron", "gold", "diamond")]
BRUSH_CLEAN = NS + ":paintbrush/clean"
MAP_LOCATION = NS + ":map_location"
SHARD = NS + ":fragile_fluid_shard"
MODULE = NS + ":redstone_control_module"
ENGINE = NS + ":engine"
STIRLING = "buildcraftenergy:engine_stone"
PIPE = "buildcrafttransport:pipe_holder"
STONE_PIPE = PIPE + "[kind=stone_item]"
BLOCKER = "buildcrafttransport:plug_blocker"
BLOCKER_ID = "buildcrafttransport:blocker"
LASER_TEST = NS + ":laser_test"
DYES = ["white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray", "light_gray",
        "cyan", "purple", "blue", "brown", "green", "red", "black"]
SOCKET_ERRORS = (ControlError, OSError, ValueError)
REGISTRY = ROOT / "docs" / "wp01-registry.json"
# The two debug items other packages own: they carry no name of their own on purpose.
# The packages' debug items (`buildcraftlib:`), except BCCE's own guide book there.
LIB, LIB_OWN = "buildcraftlib:", {"buildcraftlib:guide"}
# The main creative tab as the audit lists it: 01's own entries, in BCCE's order.
TAB_MAIN = "buildcraftcore:main"


def registry():
    """The audit's list: every id this build registers, and which package owns it."""
    return json.loads(REGISTRY.read_text())


def port_items():
    """Every item this build registers (the audit's `port` list), minus the debug items."""
    return [item for item in registry()["port"]["items"] if not item.startswith(LIB) or item in LIB_OWN]


def tab_entries():
    """The main tab's entries as the audit lists them (BCCE's own order)."""
    return registry()["port"]["tabs"][TAB_MAIN]["items"]


def lang():
    """The mod's own name tables, English and Chinese."""
    table = {}
    for code in ("en_us", "zh_cn"):
        path = ROOT / "assets" / "buildcraft" / "lang" / (code + ".json")
        table[code] = json.loads(path.read_text())
    return table


def item_name_key(item):
    """The translation key an item's definition names, or None when it has none."""
    path = item.replace(":", "/horizon/item/", 1)
    for candidate in (ROOT / "data" / (path + ".json"),):
        if candidate.exists():
            data = json.loads(candidate.read_text())
            component = (data.get("components") or {}).get("minecraft:item_name") or {}
            return component.get("translate")
    return None


def item_definition(item):
    """The item definition's JSON, or None."""
    namespace, _, path = item.partition(":")
    definition = ROOT / "assets" / namespace / "items" / (path + ".json")
    return json.loads(definition.read_text()) if definition.exists() else None


def named_models(node, models=None, textures=None):
    """The model ids and the texture ids an item definition names, however deep: a plain
    `model`, a `range_dispatch`'s entries and fallback, a `neoforge:fluid_container`'s own
    `textures`. Returns (models, textures)."""
    models = [] if models is None else models
    textures = [] if textures is None else textures
    if isinstance(node, dict):
        for key, value in node.items():
            if key == "model" and isinstance(value, str):
                models.append(value)
            elif key == "textures" and isinstance(value, dict):
                textures += [texture for texture in value.values() if isinstance(texture, str)]
            else:
                named_models(value, models, textures)
    elif isinstance(node, list):
        for value in node:
            named_models(value, models, textures)
    return models, textures


def texture_path(name):
    """Where a texture id's PNG lives in the package, or None."""
    namespace, _, path = name.partition(":")
    found = ROOT / "assets" / namespace / "textures" / (path + ".png")
    return found if found.exists() else None


def model_textures(model):
    """The textures a model file names, by walking its parent chain (a model id already carries
    its `item/` or `block/` folder)."""
    if not model:
        return []
    namespace, _, path = model.partition(":")
    seen, found = set(), []
    pending = [path]
    while pending:
        current = pending.pop()
        if current in seen:
            continue
        seen.add(current)
        candidate = ROOT / "assets" / namespace / "models" / (current + ".json")
        if not candidate.exists():
            continue
        data = json.loads(candidate.read_text())
        found += [texture for texture in (data.get("textures") or {}).values()
                  if isinstance(texture, str) and not texture.startswith("#")]
        parent = (data.get("parent") or "").split(":")[-1]
        if parent and parent not in ("item/generated", "item/handheld", "builtin/generated",
                                     "block/block", "block/cube_all", "block/cube"):
            pending.append(parent)
    return found


def screen_of(game):
    return game.raw("ui", timeout=30).get("screen")


def component(stack, key):
    """One component of a stack, as the `inventory` reply writes it: an SNBT string, so the text
    is taken from the key on."""
    text = (stack or {}).get("components") or ""
    at = text.find(key)
    return "" if at < 0 else text[at:at + 200]


def on_ground(game, radius=48):
    """The item entities near the player, by item: a part taken off a pipe drops at the pipe and is
    pushed out of the core, so it is not always picked up at once."""
    found = {}
    for entity in game.raw("entities", radius, timeout=30).get("entities") or []:
        if entity.get("kind") == "item":
            item = entity["item"]["item"]
            found[item] = found.get(item, 0) + entity["item"]["count"]
    return found


def holdings(game):
    """What the player has in the inventory, and what lies near them on the ground."""
    counts = dict(game.inventory().get("counts") or {})
    for item, count in on_ground(game).items():
        counts[item] = counts.get(item, 0) + count
    return counts


def gained(before, after):
    """What `after` holds other than `before`, by item."""
    return {item: count - before.get(item, 0) for item, count in after.items()
            if count != before.get(item, 0)}


def parts(game, x):
    """The `bc plug` line for the pipe at `x`: its pluggables by face, its wires and its signal."""
    return " ".join(game.raw("command", "bc plug %d %d 0" % (x, TOP), timeout=60).get("chat") or [])


def close_screen(game):
    """Whatever a click opened is closed again, so the next click reaches the world."""
    opened = None
    for _ in range(3):
        if screen_of(game) == "playing":
            return opened
        opened = opened or screen_of(game)
        game.raw("key", "escape", "tap", timeout=30)
        game.wait(3)
    return opened


class Game:
    """The task's client: started, driven and stopped here."""

    def __init__(self, task, log):
        self.task, self.log = task, log
        self.dir = game_dir(task)
        self.hdb = Hdb(control_socket(task), trace=self.trace)
        self.process = None
        self.worlds = []
        self.output = None

    def trace(self, command, reply):
        self.log.write(time.strftime("%H:%M:%S ") + command + "\n    "
                       + json.dumps(reply, ensure_ascii=False)[:800] + "\n")
        self.log.flush()

    def say(self, text):
        print(text, flush=True)
        self.log.write("## " + text + "\n")
        self.log.flush()

    def raw(self, *words, timeout=90):
        return self.hdb.request(" ".join(str(word) for word in words), timeout)

    def command(self, text):
        return self.raw("command", text, timeout=120)["chat"]

    def start(self):
        if self.running():
            raise SystemExit("the client is running")
        try:
            self.hdb.ready(2)
        except (TimeoutError, *SOCKET_ERRORS):
            pass
        else:
            raise SystemExit("a client of task " + self.task + " is already running; stop it first")
        self.output = open(EVIDENCE / "client.log", "a")
        self.process = subprocess.Popen(
            [str(ROOT / "scripts" / "run.sh"), self.task], stdout=self.output, stderr=subprocess.STDOUT,
            start_new_session=True)
        (EVIDENCE / "client.pid").write_text(str(self.process.pid) + "\n")
        self.hdb.ready(180)
        # Read the client's cores back while it is alive, the only moment the kernel tells.
        self.affinity = None
        status = Path("/proc") / str(self.process.pid) / "status"
        if status.exists():
            for line in status.read_text().splitlines():
                if line.startswith("Cpus_allowed_list:"):
                    self.affinity = line.split(":", 1)[1].strip()
        for key, value in (("tutorialStep", "none"), ("chatVisibility", "2"), ("enableVsync", "false"),
                           ("maxFps", "260"), ("inactivityFpsLimit", "minimized")):
            try:
                self.raw("options-set", key, value, timeout=20)
            except SOCKET_ERRORS:
                pass

    def running(self):
        return self.process is not None and self.process.poll() is None

    def stop(self):
        if self.running():
            os.kill(self.process.pid, signal.SIGTERM)
            self.wait_gone(20)
        if self.output:
            self.output.close()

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

    def new_world(self, tag):
        if self.in_world():
            self.title()
        name = "Wp01-" + tag + "-" + str(os.getpid() % 100000)
        self.raw("open", name, 0, "creative", timeout=180)
        self.hdb.loaded(300)
        self.worlds.append(name)
        self.command("gamerule minecraft:spawn_mobs false")
        self.raw("fill", -16, TOP - 1, -16, 24, TOP - 1, 24, "minecraft:stone", timeout=120)
        self.raw("fill", -16, TOP, -16, 24, TOP + 8, 24, "minecraft:air", timeout=120)
        self.raw("time", 6000, timeout=30)
        self.wait(20)
        self.stand(0.5, TOP, 6.5)
        return name

    def wait(self, ticks):
        self.raw("wait", ticks, timeout=ticks / 20 + 90)

    def player(self):
        return self.raw("state", timeout=30)["player"]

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
        raise SystemExit("could not stand the player at %s %s %s: %s" % (x, y, z, position))

    def look_at(self, point):
        eye = self.player()["eye"]
        dx, dy, dz = (point[axis] - eye[axis] for axis in range(3))
        yaw = math.degrees(math.atan2(-dx, dz))
        pitch = -math.degrees(math.atan2(dy, math.hypot(dx, dz)))
        self.raw("look", "%.4f" % yaw, "%.4f" % pitch, timeout=30)

    def click(self, sneak=False):
        """A right click where the crosshair is: the client's target is the last frame's, so two
        ticks are waited either side. `sneak` holds shift across the click, which is what lets an
        item past a block whose own use would take the click."""
        self.wait(2)
        if sneak:
            # The sneak has to be the player's on the tick the click is sent, so the key is held a
            # few ticks either side of it (two was measured flaky on a busy machine).
            self.raw("key", "shift", "down", timeout=30)
            self.wait(4)
        reply = self.raw("mouse", "right", "click", timeout=30)
        self.wait(4)
        if sneak:
            self.raw("key", "shift", "up", timeout=30)
            self.wait(2)
        return reply

    def mine(self, gone, rounds=8, ticks=8):
        """The left button held until `gone()` holds."""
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

    def mode(self, name):
        self.command("gamemode " + name)
        self.wait(5)

    def give(self, item, count=1, select=True):
        """`give` runs a server console command and answers at once, so the item lands a tick or
        two later; the hotbar slot is selected once it is there."""
        self.raw("give", item, count, timeout=30)
        self.wait(4)
        if select:
            self.raw("select", item, timeout=30)
            self.wait(2)

    def inventory(self):
        return self.raw("inventory", timeout=30)

    def held(self):
        return (self.inventory().get("held") or {}).get("item")

    def block(self, *pos):
        return self.raw("getblock", *pos, timeout=30)["block"]

    def shot(self, name):
        path = EVIDENCE / name
        path.unlink(missing_ok=True)
        self.raw("screenshot", path, timeout=30)
        deadline = time.monotonic() + 15
        while not path.exists():
            if time.monotonic() > deadline:
                raise SystemExit("no screenshot came for " + name)
            time.sleep(0.05)
        time.sleep(0.3)
        return path

    def title(self):
        if not self.in_world():
            return
        try:
            self.raw("close", timeout=20)
            self.raw("pause", timeout=20)
            self.raw("click-button", "Save and Quit to Title", timeout=180)
        except SOCKET_ERRORS:
            pass
        for _ in range(60):
            if not self.in_world():
                return
            time.sleep(1)

    def delete_worlds(self):
        self.title()
        for world in self.raw("worlds", timeout=30)["worlds"]:
            if world["folder"] in self.worlds or world["folder"].startswith("Wp01-"):
                self.raw("world-delete", world["folder"], "--confirm", timeout=180)


class Checks:
    def __init__(self, game):
        self.game, self.results = game, []

    def that(self, name, ok, detail=""):
        self.results.append({"check": name, "ok": bool(ok),
                             "detail": detail if isinstance(detail, dict) else str(detail)[:600]})
        self.game.say(("PASS " if ok else "FAIL ") + name + ("" if ok else ": " + str(detail)[:300]))

    def failed(self):
        return [result for result in self.results if not result["ok"]]


def items(game, checks):
    """Every id this build registers: known to the client, a model and a texture, and both names."""
    game.new_world("items")
    names = lang()
    owned = port_items()
    rows, missing_name, missing_texture, missing_model = [], [], [], []
    for item in owned:
        key = item_name_key(item)
        english = (names["en_us"].get(key) if key else None)
        chinese = (names["zh_cn"].get(key) if key else None)
        definition = item_definition(item)
        # A definition may name its model in several shapes: a plain `model`, a `range_dispatch`'s
        # entries and fallback, or a `neoforge:fluid_container`'s own textures. Every model id it
        # names is followed to its own textures, and each of those must be a PNG.
        models, own = named_models(definition) if definition else ([], [])
        own = [texture for texture in own if texture not in models]
        textures = list(own)
        for model in models:
            textures += model_textures(model)
        # A `minecraft:` texture is the game's own, not the package's.
        absent = sorted({texture for texture in textures
                         if not texture.startswith("minecraft:") and texture_path(texture) is None})
        # A `neoforge:fluid_container` names its textures and needs no model id at all: Horizon
        # resolves that type itself (`horizon-assets` item_model.rs).
        if definition is None or not (models or own):
            missing_model.append(item)
        elif absent or not textures:
            missing_texture.append((item, absent or ["no texture named"]))
        if not english or not chinese:
            missing_name.append((item, key, english, chinese))
        rows.append({"item": item, "key": key, "en": english, "zh": chinese, "models": models,
                     "textures": sorted(set(textures)), "absent": absent})
    # The client knows each one: `give` resolves the id against the live registry.
    unknown = []
    for item in owned:
        reply = game.raw("give", item, 1, timeout=30)
        if not reply.get("ok"):
            unknown.append((item, reply.get("error")))
    game.wait(10)
    checks.that("items: all %d registered ids resolve in the client's registry" % len(owned),
                not unknown, unknown[:8])
    checks.that("items: every one has an item definition with a model", not missing_model,
                missing_model[:8])
    checks.that("items: every model's textures resolve to a PNG in the package",
                not missing_texture, missing_texture[:8])
    checks.that("items: every one has an English and a Chinese name", not missing_name,
                missing_name[:8])
    (EVIDENCE / "items.json").write_text(json.dumps(rows, ensure_ascii=False, indent=1) + "\n")
    game.say("## %d ids: %d with a model, %d named, %d texture references"
             % (len(owned), len(rows) - len(missing_model), len(rows) - len(missing_name),
                sum(len(row["textures"]) for row in rows)))


def tab(game, checks):
    """The main creative tab: icon, entries and order, against the audit."""
    game.new_world("tab")
    expected = tab_entries()
    shipped = json.loads((ROOT / "data" / NS / "horizon" / "creative_tab" / "main.json").read_text())
    checks.that("tab: the main tab's icon is the wrench",
                shipped.get("icon") == WRENCH, shipped.get("icon"))
    checks.that("tab: the shipped tab holds the audit's %d entries in the same order" % len(expected),
                shipped.get("items") == expected,
                {"shipped": len(shipped.get("items") or []), "audit": len(expected),
                 "first_difference": next((index for index, (a, b) in
                                           enumerate(zip(shipped.get("items") or [], expected)) if a != b),
                                          None)})
    # A block with an item of its own is in the audit's block list.
    checks.that("tab: every entry is an item this build registers",
                all(entry in [*port_items(), *registry()["port"]["blocks"]] for entry in expected),
                [entry for entry in expected if entry not in [*port_items(), *registry()["port"]["blocks"]]][:8])
    # The tab as the client itself built it: the creative inventory the client exported for this
    # build, which the game writes under its own cache. Its mod pages are the clientside truth.
    exported = None
    for path in sorted(Path(game.dir).glob(".horizon-cache/mod-content/*/creative-inventory.json")):
        exported = json.loads(path.read_text())
    pages = (exported or {}).get("tabs") or []
    ours = [page for page in pages if page.get("id") == TAB_MAIN]
    page = ours[0] if ours else {}
    def id_of(reference):
        found = re.search(r'id:"([^"]+)"', reference or "")
        return found.group(1) if found else reference
    exported_items = [id_of(entry) for entry in page.get("items") or []]
    checks.that("tab: the client's own creative export carries the mod's main page", bool(ours),
                {"pages": [page.get("id") for page in pages]})
    checks.that("tab: that page's icon is the wrench and it holds the audit's %d entries in order" % len(expected),
                id_of(page.get("icon")) == WRENCH and exported_items == expected,
                {"icon": page.get("icon"), "items": len(exported_items), "want": len(expected),
                 "first_difference": next((index for index, (a, b) in
                                           enumerate(zip(exported_items, expected)) if a != b), None)})
    # And the screen itself opens, which is where those 30 are drawn.
    game.command("gamemode creative")
    game.wait(5)
    game.raw("key", "e", "tap", timeout=30)
    game.wait(8)
    screen = game.raw("ui", timeout=30)
    game.shot("wp01-creative-tab.png")
    checks.that("tab: the creative screen opens and draws slots",
                screen.get("screen") == "creative"
                and sum(1 for widget in screen.get("widgets") or [] if widget.get("kind") == "slot") > 20,
                {"screen": screen.get("screen"), "slots": sum(1 for widget in screen.get("widgets") or []
                                                              if widget.get("kind") == "slot")})
    close_screen(game)


def recipes():
    """Every recipe this package imported, as the grid it fills: (row, column) -> ingredient."""
    found, refused = {}, []
    for path in sorted(ROOT.glob("data/*/recipe/**/*.json")):
        data = json.loads(Path(path).read_text())
        # Validate every file before indexing by result. WP24 assembly recipes
        # share gate outputs and have their own strict-NBT ingredient codec.
        assembly = data.get("type") == "buildcraftsilicon:assembly"

        def valid(value):
            if isinstance(value, list):
                return bool(value) and all(valid(option) for option in value)
            if isinstance(value, str):
                return bool(value)
            return (assembly and isinstance(value, dict)
                    and value.get("type") == "buildcraftlib:strict_nbt"
                    and isinstance(value.get("item"), str)
                    and isinstance(value.get("nbt", ""), str))

        ingredients = list((data.get("key") or {}).values()) + (data.get("ingredients") or [])
        if not all(valid(value) for value in ingredients):
            refused.append(str(path.relative_to(ROOT)))
        if assembly:
            continue
        result = data.get("result") or {}
        item = result.get("id") or result.get("item")
        if not item:
            continue
        key = data.get("key") or {}

        def first(ingredient):
            """A key maps to an item or to a list of alternatives; the first is enough here."""
            if isinstance(ingredient, list):
                return ingredient[0] if ingredient else None
            return ingredient

        grid = {}
        if data.get("type", "").endswith("crafting_shaped"):
            for row, line in enumerate(data.get("pattern") or []):
                for column, letter in enumerate(line):
                    if letter != " ":
                        grid[(row, column)] = first(key.get(letter))
        else:
            for index, ingredient in enumerate(data.get("ingredients") or []):
                if isinstance(ingredient, list):
                    ingredient = ingredient[0] if ingredient else None
                grid[(index // 3, index % 3)] = ingredient
        found[item] = {"grid": grid, "count": result.get("count", 1), "type": data.get("type"),
                       "path": str(Path(path).relative_to(ROOT))}
    return found, refused


def substitute(ingredient, have):
    """A concrete item for an ingredient: a tag takes the first of its items the player carries."""
    if ingredient is None:
        return None
    if ingredient.startswith("#"):
        members = tag_items(ingredient[1:])
        chosen = sorted(item for item in have if item in members)
        return chosen[0] if chosen else None
    return ingredient


TAG_CACHE = {}


def tag_items(tag):
    """The items a tag holds, read from the package's own tag files (one level of nesting)."""
    if tag in TAG_CACHE:
        return TAG_CACHE[tag]
    namespace, _, path = tag.partition(":")
    held = set()
    for base in ("data",):
        path_file = ROOT / base / namespace / "tags" / "item" / (path + ".json")
        if path_file.exists():
            data = json.loads(path_file.read_text())
            for entry in data.get("values") or []:
                name = entry if isinstance(entry, str) else entry.get("id")
                if name and name.startswith("#"):
                    held |= tag_items(name[1:])
                elif name:
                    held.add(name)
    # The vanilla tags this build does not carry: the planks and the dyes a player has anyway.
    held |= VANILLA_TAGS.get(tag, set())
    TAG_CACHE[tag] = held
    return held


# The vanilla tags this build does not carry, by the members a player has anyway.
VANILLA_TAGS = {
    "minecraft:planks": {"minecraft:oak_planks", "minecraft:spruce_planks", "minecraft:birch_planks"},
    "c:planks": {"minecraft:oak_planks", "minecraft:spruce_planks", "minecraft:birch_planks"},
    "minecraft:wooden_slabs": {"minecraft:oak_slab"},
    "c:player_workstations/crafting_tables": {"minecraft:crafting_table"},
    "minecraft:stone_tool_materials": {"minecraft:cobblestone", "minecraft:stone"},
    "minecraft:stone_crafting_materials": {"minecraft:cobblestone", "minecraft:stone"},
}


def craft(game, checks):
    """The gear chain and a dozen more recipes, for real in a crafting table."""
    game.new_world("craft")
    game.raw("setblock", 3, TOP, 0, "minecraft:crafting_table", timeout=30)
    game.wait(4)
    known, refused = recipes()
    checks.that("craft: every recipe uses its own ingredient format", not refused, refused)
    if refused:
        return
    # What the player carries: every ingredient the recipes ask for, tags resolved to a concrete
    # item, so each grid can be filled. One stack a recipe needs is one item, and `give` tops up.
    everything = set()
    for entry in known.values():
        for ingredient in entry["grid"].values():
            if not ingredient:
                continue
            if ingredient.startswith("#"):
                everything |= tag_items(ingredient[1:])
            else:
                everything.add(ingredient)
    game.wait(20)

    def table_open():
        """A crafting table's screen is the player's own with a 3x3 grid, so the screen reply
        says inventory and craft_size 3; with no screen open it says playing."""
        state = game.raw("screen", timeout=30)
        return state.get("screen") == "inventory" and state.get("craft_size") == 3

    def open_table():
        game.stand(3.5, TOP, 2.5)
        game.look_at((3.5, TOP + 0.5, 0.5))
        game.click()
        game.wait(6)
        if not table_open():
            raise SystemExit("the crafting table did not open: " + str(game.raw("screen", timeout=30)))

    def ensure_table():
        if not table_open():
            open_table()
        return table_open()


    def slots():
        """Every slot of the open table by its number, with what it holds. The `screen` command
        tells slot contents (the result slot included); `ui` gives the drawn bounds only."""
        reply = game.raw("screen", timeout=30)
        return {entry["slot"]: {"item": entry.get("item"), "count": entry.get("count", 1)}
                for entry in reply.get("slots") or []}

    def carried():
        """What the cursor holds: the `screen` command tells it, not `ui`."""
        return game.raw("screen", timeout=30).get("carried")

    def click(slot, right=False, shift=False):
        words = ["click-slot", slot] + (["right"] if right else []) + (["shift"] if shift else [])
        game.raw(*words, timeout=40)
        game.wait(3)

    def empty_grid():
        """Take every grid stack back out; shift puts it straight into the inventory."""
        for slot in range(100, 109):
            for _ in range(4):
                if not (slots().get(slot) or {}).get("item"):
                    break
                click(slot, shift=True)
                game.wait(2)

    def place_one(index, item):
        """One `item` into grid cell `index`: pick it up from its inventory slot, right click the
        cell (one item a click), then put the rest of the stack back. The inventory reply's
        `hotbar` and `main` carry the slot numbers `click-slot` takes."""
        def stacks_of(item):
            inventory = game.inventory()
            stacks = (inventory.get("hotbar") or []) + (inventory.get("main") or [])
            return ([entry["slot"] for entry in stacks if entry.get("item") == item],
                    [entry["slot"] for entry in stacks if not entry.get("item")], inventory)

        held, free, inventory = stacks_of(item)
        if not held:
            # A server command answers at once and lands a tick or two later, and it can take the
            # open screen down with it, so the table is put back if it did.
            game.raw("give", item, 1, timeout=30)
            game.wait(4)
            ensure_table()
            held, free, inventory = stacks_of(item)
        if not held:
            raise SystemExit("no %s in the inventory: %s" % (item, inventory.get("counts")))
        click(held[0])
        click(100 + index, right=True)
        if carried():
            click(free[0] if free else held[0])
            game.wait(2)

    def stock(grid):
        """One stack of each ingredient a recipe asks for, given just before that recipe is made:
        the inventory holds 36 stacks and every recipe's ingredient together is 41, so giving
        them all at once overflows it. A tag is resolved to the first of its members on hand."""
        need = {}
        for ingredient in grid.values():
            if ingredient is None:
                continue
            concrete = substitute(ingredient, everything)
            need[concrete] = need.get(concrete, 0) + 1
        counts = game.inventory().get("counts") or {}
        for item, amount in sorted(need.items()):
            short = amount - counts.get(item, 0)
            if short <= 0:
                continue
            # Exactly what the grid takes: the stack leaves the inventory whole as it is placed,
            # so a recipe leaves no leftovers behind and the 36 slots do not fill up.
            game.raw("give", item, short, timeout=30)
            game.wait(4)
        return need

    def place(grid):
        """Fill the 3x3 by the recipe, read the result slot (waiting for the table to make it),
        take that result, and put the grid back. Returns (result stack, what the player gained)."""
        stock(grid)
        ensure_table()
        empty_grid()
        filled = {}
        for (row, column), ingredient in sorted(grid.items()):
            if ingredient is None:
                continue
            concrete = substitute(ingredient, everything)
            place_one(row * 3 + column, concrete)
            filled[(row, column)] = concrete
        # What the table actually holds, which is what the recipe is matched against.
        on_grid = {str(slot): held for slot, held in sorted(slots().items())
                   if 100 <= slot < 200 and held.get("item")}
        stack = None
        for _ in range(10):
            held = slots().get(200) or {}
            stack = {"item": held.get("item"), "count": held.get("count")} if held.get("item") else None
            if stack:
                break
            game.wait(2)
        # The result is taken with a plain click, the cursor is read back (that stack is the
        # evidence the slot was really emptied), then it is put down in the grid, which is empty
        # again now, and the grid goes back into the inventory. Reading the counts around the
        # whole thing says what the player gained.
        before = game.inventory().get("counts")
        taken = None
        if stack:
            click(200)
            taken = carried()
            if taken:
                click(100)
                game.wait(2)
        empty_grid()
        after = game.inventory().get("counts")
        gained = {item: after.get(item, 0) - before.get(item, 0)
                  for item in set(before) | set(after) if after.get(item, 0) != before.get(item, 0)}
        grid_now = [slot for slot, held in slots().items()
                    if 100 <= slot < 200 and held.get("item")]
        return {"result": stack, "taken": taken, "gained": gained,
                "filled": {str(key): value for key, value in filled.items()},
                "on_grid": on_grid, "left_in_grid": grid_now}

    # The gear chain, in order: wood, stone, iron, gold, diamond.
    # A debugging aid: `WP01_CRAFT_LIMIT=1` runs the first recipe only.
    limit = int(os.environ.get("WP01_CRAFT_LIMIT", "0"))
    gears = GEARS[:limit] if limit else GEARS
    chain = []
    for gear in gears:
        entry = known[gear]
        made = place(entry["grid"])
        got = made["result"]
        chain.append(dict(made, gear=gear))
        checks.that("craft: %s comes out of the table as the recipe says, and is taken" % gear,
                    got is not None and got.get("item") == gear and got.get("count") == entry["count"]
                    and made["gained"] == {gear: entry["count"]} and not made["left_in_grid"],
                    {"got": got, "want": {"item": gear, "count": entry["count"]}, "made": made})
    (EVIDENCE / "craft-chain.json").write_text(json.dumps(chain, ensure_ascii=False, indent=1) + "\n")

    # A dozen more, chosen to cover what the 42 recipes hold: a shaped 9-cell recipe, a
    # shapeless 2-cell one, tag ingredients, the three namespaces, and the gears the chain above
    # just made (each of those grids is filled with a gear that came out of the table itself).
    OTHERS = [NS + ":wrench", NS + ":redstone_control_module", NS + ":engine_redstone",
              NS + ":map_location", NS + ":paintbrush/clean", NS + ":paintbrush/red",
              NS + ":paintbrush/white", "buildcraftenergy:engine_stone",
              "buildcraftenergy:engine_iron", "buildcrafttransport:wood_item",
              "buildcrafttransport:void_item", "buildcrafttransport:stripes_item",
              "buildcrafttransport:filtered_buffer"]
    picked = [] if limit else [item for item in OTHERS if item in known]
    done = []
    for item in picked:
        entry = known[item]
        made = place(entry["grid"])
        got = made["result"]
        done.append(dict(made, item=item))
        checks.that("craft: %s comes out of the table as the recipe says, and is taken" % item,
                    got is not None and got.get("item") == item and got.get("count") == entry["count"]
                    and made["gained"] == {item: entry["count"]} and not made["left_in_grid"],
                    {"got": got, "want": {"item": item, "count": entry["count"]}, "made": made})
    (EVIDENCE / "craft-others.json").write_text(json.dumps(done, ensure_ascii=False, indent=1) + "\n")
    close_screen(game)


def wanted_cores():
    """The cores scripts/run.sh gives the client: BC_CLIENT_CPUS, else this process's own, else 4-7."""
    if os.environ.get("BC_CLIENT_CPUS"):
        return os.environ["BC_CLIENT_CPUS"]
    if len(os.sched_getaffinity(0)) == os.cpu_count():
        return "4-7"
    for line in Path("/proc/self/status").read_text().splitlines():
        if line.startswith("Cpus_allowed_list:"):
            return line.split(":", 1)[1].strip()


def wrench(game, checks):
    """The real wrench: what it turns, what it leaves alone, and what a break takes off."""
    game.new_world("wrench")
    game.give(WRENCH)
    checks.that("wrench: the wrench 01 ships is a real item in hand", game.held() == WRENCH,
                game.inventory().get("held"))

    # An engine turns a step along BCCE's order (ROTATE_FACING: east, south, down, west, north, up)
    # on a plain click and while sneaking, and never opens its menu: BCCE's
    # `TileEngineStone_BC8.onActivated` answers PASS for a wrench ("the wrench owns both normal and
    # sneak rotation; never open the GUI"), and `src/energy/mod.rs` hands the click over the same
    # way (`Some(Pass)`, which is what lets the item's `use_on` run).
    # The block's property is `type` (not the item's id), and `type=stone` drops the Stirling
    # engine's own item: `data/buildcraftcore/loot_table/blocks/engine.json`.
    game.raw("setblock", 0, TOP, 0, ENGINE + "[type=stone,facing=north]", timeout=30)
    game.wait(6)
    game.stand(0.5, TOP, 3.5)
    turns = []
    for _ in range(6):
        game.look_at((0.5, TOP + 0.5, 0.5))
        before = game.block(0, TOP, 0)
        game.click()
        game.wait(4)
        after = game.block(0, TOP, 0)
        turns.append({"before": before, "after": after})
    # `rotate.rs`'s ROTATE_FACING is east, south, down, west, north, up (BCCE's order); one click
    # is one step, so from north the six clicks are up, east, south, down, west, north.
    order = [re.search(r"facing=(\w+)", turn["after"]).group(1) for turn in turns]
    checks.that("wrench: six clicks turn the engine one step each along BCCE's order, from north "
                "back to north", order == ["up", "east", "south", "down", "west", "north"],
                {"turns": turns, "order": order})
    game.shot("wp01-wrench-engine.png")
    (EVIDENCE / "wrench-engine.json").write_text(json.dumps(turns, ensure_ascii=False, indent=1) + "\n")

    # Three vanilla blocks: stairs and an observer on a plain click, a furnace and a hopper only
    # while sneaking (their own use opens the menu first; the sneak is how an item gets past it).
    # Standing two blocks off keeps the aim on the thin shapes: a sneak lowers the eye by a third of
    # a block, and from further off the crosshair misses a hopper's middle
    # (`evidence/wp01/probe-wrench-hopper.log`: it turns at 2.5 and not at 3.5).
    vanilla = []
    for label, state, sneak, want in (
            ("oak_stairs", "minecraft:oak_stairs[facing=north,half=bottom,shape=straight]", False, "facing=east"),
            ("observer", "minecraft:observer[facing=north]", False, "facing=up"),
            ("furnace", "minecraft:furnace[facing=north]", True, "facing=east"),
            ("hopper", "minecraft:hopper[facing=north]", True, "facing=down")):
        game.raw("setblock", 4, TOP, 0, state, timeout=30)
        game.wait(4)
        game.stand(4.5, TOP, 2.5)
        game.look_at((4.5, TOP + 0.5, 0.5))
        before = game.block(4, TOP, 0)
        game.click(sneak=sneak)
        close_screen(game)
        after = game.block(4, TOP, 0)
        vanilla.append({"block": label, "sneak": sneak, "before": before, "after": after})
        checks.that("wrench: it turns %s on a %s click" % (label, "sneaking" if sneak else "plain"),
                    want in after and want not in before, {"before": before, "after": after})
    (EVIDENCE / "wrench-vanilla.json").write_text(json.dumps(vanilla, ensure_ascii=False, indent=1) + "\n")

    # What the handlers decide for themselves. An end rod is not a full cube and turns all the same;
    # stairs facing east lose an upper half and keep a lower one; a wall sign goes to the next side
    # that has a block behind it, a cocoa pod to the next jungle log, and a button refuses.
    rules = []
    for label, around, state, want in (
            ("end_rod", (), "minecraft:end_rod[facing=north]", "facing=up"),
            ("upper stairs", (), "minecraft:oak_stairs[facing=east,half=top,shape=straight]",
             "facing=south,half=bottom"),
            ("lower stairs", (), "minecraft:oak_stairs[facing=east,half=bottom,shape=straight]",
             "facing=south,half=bottom"),
            # From south BCCE's order is west, north, east. West needs the block to its east, which
            # is air; north needs the one to its south, which is air too; east needs the west one.
            ("oak_wall_sign", ((4, -1, "stone"), (3, 0, "stone")),
             "minecraft:oak_wall_sign[facing=south]", "facing=east"),
            ("cocoa", ((4, -1, "jungle_log"), (3, 0, "stone"), (5, 0, "jungle_log")),
             "minecraft:cocoa[age=2,facing=north]", "facing=east"),
            ("stone_button", ((4, -1, "stone"), (3, 0, "stone")),
             "minecraft:stone_button[face=wall,facing=south]", "facing=south")):
        game.raw("setblock", 4, TOP, 0, "minecraft:air", timeout=30)
        for x, z in ((4, -1), (3, 0), (5, 0)):
            block = next((name for at_x, at_z, name in around if (at_x, at_z) == (x, z)), "air")
            game.raw("setblock", x, TOP, z, "minecraft:" + block, timeout=30)
        game.raw("setblock", 4, TOP, 0, state, timeout=30)
        game.wait(4)
        game.stand(4.5, TOP, 2.5)
        depth = {"cocoa": 0.25, "oak_wall_sign": 0.06, "stone_button": 0.06}.get(label, 0.5)
        # A sign's own use opens its editor, a button's presses it: the sneak gets past both. It
        # also lowers the eye by 0.35, so the look is taken that much higher.
        game.look_at((4.5, TOP + 0.85, depth))
        before = game.block(4, TOP, 0)
        game.raw("key", "shift", "down", timeout=30)
        game.wait(4)
        aimed = ((game.raw("state", timeout=30).get("looking_at") or {}).get("block") or {}).get("block", "")
        game.raw("mouse", "right", "click", timeout=30)
        game.wait(4)
        game.raw("key", "shift", "up", timeout=30)
        game.wait(2)
        close_screen(game)
        after = game.block(4, TOP, 0)
        rules.append({"block": label, "aimed": aimed, "before": before, "after": after})
        checks.that("wrench: %s comes to %s" % (label, want),
                    aimed.split("[")[0] == before.split("[")[0] and all(part in after for part in want.split(",")),
                    {"aimed": aimed, "before": before, "after": after})
    for x, z in ((4, 0), (4, -1), (3, 0), (5, 0)):
        game.raw("setblock", x, TOP, z, "minecraft:air", timeout=30)
    (EVIDENCE / "wrench-rules.json").write_text(json.dumps(rules, ensure_ascii=False, indent=1) + "\n")

    # A block with no handler leaves the click to the other hand (BCCE's `PASS`): the stone there
    # is placed on the stone clicked.
    game.raw("setblock", 4, TOP, 0, "minecraft:stone", timeout=30)
    game.give("minecraft:stone", 1)
    game.raw("key", "f", "tap", timeout=30)
    game.wait(4)
    game.give(WRENCH, 1)
    game.stand(4.5, TOP, 3.5)
    game.look_at((4.5, TOP + 0.5, 1.0))
    game.click()
    game.wait(4)
    placed = game.block(4, TOP, 1)
    checks.that("wrench: on plain stone it passes, and the stone in the off hand is placed",
                placed == "minecraft:stone", {"placed": placed, "held": game.held()})
    for z in (0, 1):
        game.raw("setblock", 4, TOP, z, "minecraft:air", timeout=30)
    game.raw("key", "f", "tap", timeout=30)
    game.wait(4)

    # A pipe: the click leaves every part where it was (a pipe has no rotation handler), and the
    # break is what takes a part off.
    game.raw("setblock", 8, TOP, 0, STONE_PIPE, timeout=30)
    game.wait(6)
    game.give(BLOCKER, 4)
    for face, stand, point in (("north", (8.5, TOP, -2.5), (8.5, TOP + 0.5, 0.25)),
                               ("south", (8.5, TOP, 2.5), (8.5, TOP + 0.5, 0.75)),
                               ("up", (8.5, TOP, 2.5), (8.5, TOP + 0.75, 0.75))):
        game.stand(*stand)
        game.look_at(point)
        game.click()
        game.wait(4)
    game.give(WRENCH, 1)
    game.stand(8.5, TOP, 2.5)
    game.look_at((8.5, TOP + 0.5, 0.75))
    before_parts = parts(game, 8)
    game.click()
    game.wait(4)
    after_parts = parts(game, 8)
    checks.that("wrench: a click with the wrench leaves a pipe's three blockers exactly as they were",
                before_parts == after_parts and "blocker" in before_parts,
                {"before": before_parts, "after": after_parts})

    # A break is what takes things apart, wrench in hand or not: BCCE's `onDestroyedByPlayer` for a
    # pipe's parts, the ordinary block break for an engine, which drops its item through the loot
    # table. A drop lands at the block and is only picked up from close by, so what the player has is
    # read together with what lies on the ground (`holdings`).
    game.mode("survival")
    game.stand(0.5, TOP, 2.5)
    game.look_at((0.5, TOP + 0.5, 0.5))
    before = holdings(game)
    # BCCoreBlocks.ENGINE_BC8: strength(5), requiresCorrectToolForDrops. Horizon
    # mining::destroy_progress gives 1 / 5 / 100 per tick without a pickaxe.
    # Test both sides of that boundary in ONE continuous stroke. Check at 400
    # (the old deadline), then release after 501 updates (f32 accumulation).
    game.wait(2)
    state = game.raw("state", timeout=30)
    target = state["looking_at"]["block"]
    checks.that("wrench: survival stroke starts on the stone engine with a wrench",
                state["held"]["item"] == WRENCH and target["pos"] == [0, TOP, 0]
                and target["block"] == ENGINE and "type=stone" in target["state"],
                {"hand": state["held"], "target": target})
    game.raw("mouse", "left", "down", timeout=30)
    try:
        game.wait(400)
        intermediate = game.raw("state", timeout=30)["looking_at"]["block"]
        game.wait(5 * 100 + 1 - 400)
    finally:
        game.raw("mouse", "left", "up", timeout=30)
    game.wait(4)
    checks.that("wrench: the same stone engine is still under the crosshair at 400 ticks",
                intermediate["pos"] == target["pos"] and intermediate["state"] == target["state"],
                intermediate)
    broke = game.block(0, TOP, 0) == "minecraft:air"
    game.wait(20)
    got = gained(before, holdings(game))
    checks.that("wrench: a left-click break with the wrench takes the engine off and gives nothing "
                "back (an engine needs a pickaxe to drop)", broke and not got,
                {"broke": broke, "gained": got})

    # With a pickaxe in hand the same break gives the Stirling engine's own item back: the
    # `type=stone` pool of `data/buildcraftcore/loot_table/blocks/engine.json`.
    game.mode("creative")
    game.raw("setblock", 0, TOP, 0, ENGINE + "[type=stone,facing=north]", timeout=30)
    game.wait(4)
    game.give("minecraft:iron_pickaxe")
    game.mode("survival")
    game.stand(0.5, TOP, 2.5)
    game.look_at((0.5, TOP + 0.5, 0.5))
    before = holdings(game)
    broke = game.mine(lambda: game.block(0, TOP, 0) == "minecraft:air", rounds=40, ticks=10)
    game.wait(20)
    got = gained(before, holdings(game))
    checks.that("wrench: with a pickaxe the break gives the Stirling engine's item back",
                broke and got.get(STIRLING) == 1, {"broke": broke, "gained": got})

    game.stand(8.5, TOP, 2.5)
    game.look_at((8.5, TOP + 0.5, 0.75))
    before = holdings(game)
    broke = game.mine(lambda: game.block(8, TOP, 0) == "minecraft:air", rounds=12, ticks=10)
    game.wait(20)
    after = holdings(game)
    got = gained(before, after)
    checks.that("wrench: a break takes the pipe off and gives the pipe and its three blockers back",
                broke and got.get("buildcrafttransport:stone_item") == 1 and got.get(BLOCKER) == 3,
                {"broke": broke, "gained": got})

    # One pluggable off a pipe that stays: aimed from its own side, the break takes that one only.
    game.raw("setblock", 12, TOP, 0, STONE_PIPE, timeout=30)
    game.wait(6)
    game.give(BLOCKER, 2)
    game.stand(12.5, TOP, 2.5)
    game.look_at((12.5, TOP + 0.5, 0.75))
    game.click()
    game.wait(6)
    # A second one on the opposite face, so the break has something to leave alone.
    game.stand(12.5, TOP, -2.5)
    game.look_at((12.5, TOP + 0.5, 0.25))
    game.click()
    game.wait(6)
    before_parts = parts(game, 12)
    game.give(WRENCH, 1)
    game.stand(12.5, TOP, 2.5)
    game.look_at((12.5, TOP + 0.5, 0.75))
    before = holdings(game)
    broke = game.mine(lambda: "south" not in parts(game, 12), rounds=24, ticks=10)
    game.wait(20)
    after_parts = parts(game, 12)
    after = holdings(game)
    checks.that("wrench: a break aimed at one pluggable takes that one off and leaves the pipe",
                broke and "north" in after_parts and "south" not in after_parts
                and "north" in before_parts and "south" in before_parts
                and game.block(12, TOP, 0) != "minecraft:air"
                and after.get(BLOCKER, 0) == before.get(BLOCKER, 0) + 1,
                {"broke": broke, "before ": before_parts, "after": after_parts,
                 "blockers": after.get(BLOCKER, 0) - before.get(BLOCKER, 0)})
    game.mode("creative")


def brush(game, checks):
    """The paintbrush and the map location, as the items behave."""
    game.new_world("brush")
    # A clean brush does nothing on a block: `shouldOverrideBlockUse` is false when it holds no
    # colour, so the click is the block's own.
    game.raw("setblock", 0, TOP, 0, "minecraft:white_wool", timeout=30)
    game.raw("setblock", 4, TOP, 0, "minecraft:white_wool", timeout=30)
    game.wait(4)
    game.give(BRUSH_CLEAN)
    game.stand(0.5, TOP, 2.5)
    game.look_at((0.5, TOP + 0.5, 0.5))
    before = game.block(0, TOP, 0)
    game.click()
    game.wait(4)
    after = game.block(0, TOP, 0)
    checks.that("brush: a clean brush leaves a block alone (it holds no colour)",
                before == after, {"before": before, "after": after})
    # A coloured brush paints the block it is clicked on.
    game.give(NS + ":paintbrush/red")
    game.stand(4.5, TOP, 2.5)
    game.look_at((4.5, TOP + 0.5, 0.5))
    before = game.block(4, TOP, 0)
    game.click()
    game.wait(4)
    after = game.block(4, TOP, 0)
    checks.that("brush: a red brush paints white wool red",
                "white_wool" in before and "red_wool" in after, {"before": before, "after": after})
    # A clean brush on wool changes nothing: BCCE's `CustomPaintHelper.recoloredState` has no
    # colourless wool to turn `red_wool` into, so the paint is refused and the block stays.
    game.give(BRUSH_CLEAN)
    game.stand(4.5, TOP, 2.5)
    game.look_at((4.5, TOP + 0.5, 0.5))
    game.click()
    game.wait(4)
    refused = game.block(4, TOP, 0)
    checks.that("brush: the clean brush leaves red wool red (BCCE washes no wool)",
                "red_wool" in refused, {"after": after, "now": refused})
    # Stained glass is what the clean brush does wash: BCCE's colourless destinations are glass,
    # glass pane, candle, terracotta and shulker box.
    game.raw("setblock", 6, TOP, 0, "minecraft:glass", timeout=30)
    game.wait(4)
    game.give(NS + ":paintbrush/red")
    game.stand(6.5, TOP, 2.5)
    game.look_at((6.5, TOP + 0.5, 0.5))
    game.click()
    game.wait(4)
    painted = game.block(6, TOP, 0)
    game.give(BRUSH_CLEAN)
    game.stand(6.5, TOP, 2.5)
    game.look_at((6.5, TOP + 0.5, 0.5))
    game.click()
    game.wait(4)
    washed = game.block(6, TOP, 0)
    checks.that("brush: the clean brush washes red stained glass back to glass",
                "red_stained_glass" in painted and washed == "minecraft:glass",
                {"painted": painted, "washed": washed})
    game.shot("wp01-brush-painted.png")

    # A map location records the spot it is used on in the stack's own custom data
    # (`src/core/map_location.rs`: a kind, the side and the three coordinates), which the
    # `inventory` reply shows in the held stack's components.
    game.give(MAP_LOCATION)
    game.raw("setblock", 8, TOP, 0, "minecraft:stone", timeout=30)
    game.wait(4)
    game.stand(8.5, TOP, 2.5)
    game.look_at((8.5, TOP + 0.5, 0.5))
    game.click()
    game.wait(6)
    held = game.raw("inventory", timeout=30).get("held") or {}
    recorded = component(held, "minecraft:custom_data")
    (EVIDENCE / "brush-map.json").write_text(
        json.dumps({"recorded_at": "click on stone", "held": held, "custom_data": recorded},
                   ensure_ascii=False, indent=1) + "\n")
    checks.that("brush: the map location is still the item in hand, holding the spot it recorded",
                held.get("item") == MAP_LOCATION and all(part in recorded for part in ("x:8", "y:200", "z:0")),
                {"held": held, "custom_data": recorded})
    # A sneak click in the air clears it again: BCCE's `ItemMapLocation.use`.
    game.look_at((8.5, TOP + 40.0, 2.5))
    game.click(sneak=True)
    game.wait(4)
    after = game.raw("inventory", timeout=30).get("held") or {}
    cleared = component(after, "minecraft:custom_data")
    checks.that("brush: a sneak click in the air clears what the map location recorded",
                after.get("item") == MAP_LOCATION and "kind" not in cleared,
                {"held": after, "before": recorded, "after": cleared})


def pictures(game, checks):
    """Every item's icon in one picture beside BCCE's own texture, and the laser beams."""
    game.new_world("pictures")
    owned = port_items()
    # The creative screen, on the mod's own page: every entry 01 owns is drawn there.
    game.command("gamemode creative")
    game.wait(5)
    game.raw("key", "e", "tap", timeout=30)
    game.wait(8)
    game.shot("wp01-creative-icons.png")
    close_screen(game)
    # One cell each: what the game draws for the item, and BCCE's texture for it beside.
    mosaic, matches = icon_mosaic(game, owned)
    drawn = [item for item, found in matches.items() if found.get("drawn")]
    textured = [item for item, found in matches.items() if found.get("texture")]
    checks.that("pictures: every one of the %d ids is drawn in a slot of its own" % len(owned),
                len(drawn) == len(owned), sorted(set(owned) - set(drawn))[:8])
    checks.that("pictures: every icon has its verified source texture (BCCE or vanilla material)",
                set(owned) == set(textured),
                {"textured": len(textured), "missing": sorted(set(owned) - set(textured))})
    # The chests are the picture's props; they go before the laser shots, which stand where one of
    # them was.
    for index in range(0, len(owned), CHEST_SLOTS):
        game.raw("setblock", 2 * (index // CHEST_SLOTS), TOP, 0, "minecraft:air", timeout=30)
    size = Image.open(EVIDENCE / "wp01-icons-mosaic.png").size
    checks.that("pictures: the icon mosaic was written, two cells a row (drawn, then BCCE)",
                size == (10 * 32 * 2, ((len(owned) + 9) // 10) * 32), size)
    # The laser: the debug block draws a beam on each of its six faces.
    for kind in ("power", "marker", "stripes"):
        game.raw("setblock", 0, TOP, 0, LASER_TEST + "[kind=" + kind + "]", timeout=30)
        game.wait(6)
        game.stand(0.5, TOP, 6.5)
        game.look_at((0.5, TOP + 0.5, 0.5))
        game.shot("wp01-laser-" + kind + ".png")
    # Looking along the beam, from above: a power laser runs out of the block's north face. A stone
    # step stands the player up there (in the air they would fall).
    game.raw("setblock", 0, TOP, 0, LASER_TEST + "[kind=power]", timeout=30)
    game.raw("setblock", 0, TOP + 3, 6, "minecraft:stone", timeout=30)
    game.wait(6)
    game.stand(0.5, TOP + 4, 6.5)
    game.look_at((0.5, TOP + 0.5, -3.0))
    game.shot("wp01-laser-above.png")
    game.stand(6.5, TOP, 0.5)
    game.look_at((-3.0, TOP + 0.5, 0.5))
    game.shot("wp01-laser-east.png")
    shots = sorted(path.name for path in EVIDENCE.glob("wp01-*.png"))
    checks.that("pictures: the icon and laser captures were written", len(shots) >= 7, shots)
    for name in ("wp01-creative-icons.png", "wp01-laser-power.png", "wp01-laser-above.png"):
        path = EVIDENCE / name
        size = Image.open(path).size if path.exists() else None
        checks.that("pictures: " + name + " is a real capture", size == (960, 540), size)


PARTS = {"items": items, "tab": tab, "craft": craft, "wrench": wrench, "brush": brush,
         "pictures": pictures}


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--task", default=os.environ.get("BC_TASK", "wp01"))
    parser.add_argument("--only", default=",".join(PARTS), help="the parts to run")
    args = parser.parse_args()
    parts = args.only.split(",")
    unknown = [part for part in parts if part not in PARTS]
    if unknown:
        parser.error("unknown part(s) %s; known: %s" % (", ".join(unknown), ", ".join(PARTS)))
    EVIDENCE.mkdir(parents=True, exist_ok=True)
    trace = "run.log" if set(parts) == set(PARTS) else "run-%s.log" % ",".join(parts)
    game = Game(args.task, open(EVIDENCE / trace, "w"))
    checks = Checks(game)
    started = time.monotonic()
    try:
        game.start()
        checks.that("the client is bound to the cores it was given, 4-7 by default (scripts/run.sh)",
                    game.affinity == wanted_cores(), {"affinity": game.affinity, "pid": game.process.pid})
        for part in parts:
            PARTS[part](game, checks)
    finally:
        try:
            game.delete_worlds()
        except (*SOCKET_ERRORS, KeyError, SystemExit) as error:
            game.say("the test worlds were not all deleted: %s" % error)
        game.stop()
    failed = checks.failed()
    summary = {"checks": checks.results, "failed": len(failed),
               "seconds": round(time.monotonic() - started, 1), "parts": parts}
    (EVIDENCE / "summary.json").write_text(json.dumps(summary, ensure_ascii=False, indent=1) + "\n")
    print("%d passed, %d failed in %.0f s" % (len(checks.results) - len(failed), len(failed),
                                              summary["seconds"]), flush=True)
    return 1 if failed else 0


# bc103 excludes .build-bcce-src. A packaged PNG can stand in for the
# original only if its bytes match the independently materialised BCCE file.
ICON_HASHES = ROOT / "tests/wp01-icons.json"
VANILLA_MATERIALS = {"buildcraftcompat:mj_converter": "minecraft:block/iron_block",
                     "buildcraftsilicon:plug/facade": "minecraft:block/stone"}
GATE = "buildcraftsilicon:plug/gate/"


def icon_source(item, originals):
    definition = item_definition(item)["model"]
    if item == "buildcraftrobotics:robot":
        # No board and no power: BCCE models/item/robot.json's parent.
        definition = definition["fallback"]["fallback"]
        if definition["model"] != "buildcraftrobotics:item/robot/off/empty":
            return None
    models, textures = named_models(definition)
    for model in models:
        textures.extend(model_textures(model))
    if item in VANILLA_MATERIALS:
        material = VANILLA_MATERIALS[item]
        png = game_dir("wp01").parent / "resources/assets/minecraft/textures" / (material.split(":")[1] + ".png")
        return png if material in textures and png.is_file() else None
    if item.startswith(GATE):
        variant = item.removeprefix(GATE)
        if models != [f"buildcraftsilicon:block/gate/{variant}_west"]:
            return None
        logic = "and" if "_and_" in variant else "or"
        key = f"gate_{logic}"
    else:
        key = item
    if key not in originals:
        return None
    for name in textures:
        png = texture_path(name)
        if png and hashlib.sha256(png.read_bytes()).hexdigest() == originals[key]["sha256"]:
            return png
    return None


CHEST_SLOTS = 27


def icon_cells(game, items, chest, name):
    """Fill a chest with `items` one a slot, open it, and crop each slot's icon out of the shot."""
    game.raw("setblock", *chest, "minecraft:chest[facing=north]", timeout=30)
    game.wait(4)
    for item in items:
        game.raw("container", *chest, item, 1, timeout=30)
        game.wait(1)
    filled = game.raw("container", *chest, timeout=30)
    held = [slot for slot in (filled.get("slots") or []) if slot and slot.get("item")]
    if len(held) != len(items):
        raise SystemExit("the chest took %d of %d items: %s" % (len(held), len(items), filled))
    game.stand(chest[0] + 0.5, TOP, 2.5)
    game.look_at((chest[0] + 0.5, TOP + 0.5, 0.5))
    game.click()
    game.wait(6)
    if screen_of(game) != "container":
        raise SystemExit("the chest at %s did not open: %s" % (chest, screen_of(game)))
    shot = Image.open(game.shot(name)).convert("RGB")
    screen = game.raw("ui", timeout=30)
    scale = shot.width / screen["gui_size"][0]
    cells = {}
    for widget in screen.get("widgets") or []:
        if widget.get("kind") != "slot":
            continue
        stack = widget.get("stack") or {}
        if not stack.get("item"):
            continue
        x, y, w, h = (value * scale for value in widget["bounds"])
        cells[stack["item"]] = shot.crop((round(x) + 1, round(y) + 1, round(x + w) - 1, round(y + h) - 1))
    close_screen(game)
    return cells


def icon_mosaic(game, item_list, columns=10, cell=32):
    """One picture of every item's icon, cropped out of chests the game draws (27 a chest), and
    each cell put beside the texture it should be. Returns (mosaic, matches)."""
    cells = {}
    for index in range(0, len(item_list), CHEST_SLOTS):
        chunk = item_list[index:index + CHEST_SLOTS]
        chest = (2 * (index // CHEST_SLOTS), TOP, 0)
        cells.update(icon_cells(game, chunk, chest, "wp01-icons-chest-%d.png" % (index // CHEST_SLOTS)))
    rows = (len(item_list) + columns - 1) // columns
    mosaic = Image.new("RGB", (columns * cell * 2, rows * cell), (24, 24, 24))
    originals = json.loads(ICON_HASHES.read_text())
    matches = {}
    for index, item in enumerate(item_list):
        icon = cells.get(item)
        left = (index % columns) * cell * 2
        top = (index // columns) * cell
        if icon is None:
            matches[item] = {"drawn": False}
            continue
        drawn = icon.resize((cell - 4, cell - 4), Image.NEAREST)
        mosaic.paste(drawn, (left + 2, top + 2))
        source = icon_source(item, originals)
        reference = None
        if source is not None:
            reference = Image.open(source).convert("RGBA").resize((cell - 4, cell - 4), Image.NEAREST)
            mosaic.paste(reference.convert("RGB"), (left + cell + 2, top + 2))
        # How much of the texture's own opaque paint shows up in the drawn cell, colour for colour:
        # the slot's background shows through the texture's transparent pixels, so those are
        # skipped. A missing or wrong texture shows as a low share.
        paste = None
        if reference is not None:
            painted = matched = 0
            for (r, g, b), (rr, gg, bb, ra) in zip(drawn.convert("RGB").getdata(), reference.getdata()):
                if ra <= 8:
                    continue
                painted += 1
                if abs(r - rr) <= 28 and abs(g - gg) <= 28 and abs(b - bb) <= 28:
                    matched += 1
            paste = matched / painted if painted else 0.0
        matches[item] = {"drawn": True, "texture": source.name if source else None,
                         "share_of_texture_in_cell": round(paste, 3) if paste is not None else None}
    mosaic.save(EVIDENCE / "wp01-icons-mosaic.png")
    (EVIDENCE / "wp01-icons.json").write_text(json.dumps(matches, ensure_ascii=False, indent=1) + "\n")
    return mosaic, matches


if __name__ == "__main__":
    sys.exit(main())
