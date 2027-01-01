#!/usr/bin/env python3
"""Work package 03 (the GUI framework) in a real client, driven over the control socket.

  fuel     the Stirling engine's fuel slot, used as a player uses it: coal goes in by a click and
           is drawn with its count, one at a time by the right button, comes out by a click, is
           used up while the engine burns, and is still drawn after the menu is closed and opened
           again and after the world is saved, left and entered again
  regress  the Stirling menu beside ui-baseline/bcce/engine_stone: the empty panel, and the power
           ledger open with coal in the slot (R0's numbers, which must not drop; 0.99 for the panel)
  help     the help ledger: it opens, a control with help is outlined under the pointer and its
           title and text are shown in the ledger
  scale    GUI scale 3 beside 2: the same panel coordinates hit the same controls
  edge     a 640 by 480 window: the help ledger keeps to the room on its side and wraps its text;
           the machine's ledgers keep their layout, as in BCCE (only the help ledger fits the screen)
  demo     the debug menu `buildcraftlib:gui_demo`, one of every control of `src/gui`: each is
           drawn, pressed, hovered, scrolled and typed into, and what the server keeps is read back
  persist  the client quits and comes back: the world's machines still show what they held

  tests/wp03.py [--task wp03] [--only fuel,regress,help,scale,edge,demo,persist]

The package is built first (./scripts/build.sh wp03). Every part but `persist` gets a new world
with a stone platform at y=200; the worlds are deleted at the end. Screenshots, comparisons, raw
numbers and every command with its reply go to evidence/wp03/. The exit code is 1 when a check
fails. The client is started here and stopped by its own pid, never by name.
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

from PIL import Image, ImageChops

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
from hdb import ControlError, Hdb, control_socket, game_dir  # noqa: E402

EVIDENCE = ROOT / "evidence" / "wp03"
BASELINE = ROOT.parent / "ui-baseline" / "bcce" / "engine_stone"
PANEL_TEXTURE = ROOT / "assets/buildcraftenergy/textures/gui/steam_engine_gui.png"
ENGINE = "buildcraftcore:engine"
STIRLING = "buildcraftenergy:engine_stone"
DEMO = "buildcraftlib:gui_demo"
TOP = 200
SOCKET_ERRORS = (ControlError, OSError, ValueError)
# The Stirling menu (176 by 166) and the demo menu (268 by 236), GUI pixels from the panel's top
# left: `src/gui/engine.rs`, `src/gui/demo.rs`.
# The right stack: the owner's tab, then the power ledger's; the help ledger is on the left.
POWER_TAB = (176 + 11, 46)
HELP_TAB = (-11, 15)
FUEL_SLOT = (89, 50)
NEUTRAL = (3, 3)
R0 = {"empty": 1.0, "panel": 0.9948, "ledger": 0.9869}  # README.md, R0's record, to four places
DEMO_AT = {
    "slot": (8, 14, 18, 18), "output": (28, 14, 18, 18), "fixed": (48, 14, 18, 18),
    "ghost0": (68, 15, 16, 16), "ghost1": (88, 15, 16, 16), "ghost2": (108, 15, 16, 16),
    "record": (128, 14, 18, 18), "preview": (152, 14, 18, 18),
    "large": (8, 36, 200, 20), "small": (8, 60, 200, 15), "half": (8, 79, 100, 15),
    "toggle": (112, 79, 50, 15), "on": (166, 79, 25, 15), "off": (194, 79, 25, 15),
    "left": (8, 98, 10, 16), "right": (20, 98, 10, 16), "lock": (58, 98, 16, 16),
    "image": (80, 100, 11, 11), "tiny": (99, 101, 10, 10), "vanilla": (116, 98, 32, 20),
    "tip": (152, 98, 56, 18), "guide": (216, 98, 50, 15), "gauge": (8, 118, 8, 32), "arrow": (20, 126, 24, 16),
    "tank": (48, 118, 20, 32), "field": (72, 118, 80, 16),
    "lista": (156, 118, 26, 32), "listb": (194, 118, 26, 32), "listc": (216, 60, 28, 36),
    "tracka": (184, 118, 6, 32), "trackb": (222, 118, 6, 32), "trackc": (248, 60, 6, 36),
    "hotbar0": (8, 208, 18, 18),
}
PARTS = ("fuel", "regress", "help", "scale", "edge", "demo", "persist")
# Where this run's part of evidence/wp03/client.log begins: set in `main`.
LOG_FROM = 0


class Game:
    """The task's client: started, driven and stopped here."""

    def __init__(self, task, log):
        self.task, self.log = task, log
        self.dir = game_dir(task)
        self.hdb = Hdb(control_socket(task), trace=self.trace)
        self.process = None
        self.worlds = []
        self.output = None
        self.window = (1280, 720)
        # GUI scale the client runs at: screen pixels per GUI pixel.
        self.px = 2
        # The open panel's top left on screen and its width, GUI pixels (`origin`).
        self._origin = [0.0, 0.0]
        self.width = 176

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
            # No answer at all: the mod's hooks are no longer run (its group was stopped).
            raise SystemExit(f"no answer to {text!r}: the mod's group may have been stopped "
                             f"(see {EVIDENCE / 'client.log'})")
        return lines

    def start(self, window=(1280, 720), scale=2):
        if self.running():
            raise SystemExit("the client is running")
        try:
            self.hdb.ready(2)
        except (TimeoutError, *SOCKET_ERRORS):
            pass
        else:
            raise SystemExit(f"a client of task {self.task} is already running; stop it first")
        self.window, self.px = window, scale
        options = self.dir / "options.txt"
        lines = options.read_text().splitlines() if options.exists() else []
        lines = [line for line in lines if not line.startswith("guiScale:")] + [f"guiScale:{scale}"]
        options.write_text("\n".join(lines) + "\n")
        self.output = open(EVIDENCE / "client.log", "a")
        self.process = subprocess.Popen(
            [str(ROOT / "scripts" / "run.sh"), self.task, "--no-pause"], stdout=self.output, stderr=subprocess.STDOUT,
            env=dict(os.environ, BC_WIDTH=str(window[0]), BC_HEIGHT=str(window[1])), start_new_session=True)
        (EVIDENCE / "client.pid").write_text(f"{self.process.pid}\n")
        self.hdb.ready(60)
        for key, value in (("tutorialStep", "none"), ("chatVisibility", "2"), ("enableVsync", "false"),
                           ("maxFps", "260"), ("inactivityFpsLimit", "minimized")):
            try:
                self.raw("options-set", key, value, timeout=20)
            except SOCKET_ERRORS:
                pass

    def running(self):
        return self.process is not None and self.process.poll() is None

    def quit(self):
        """The client's own `quit`: the world is saved before it goes."""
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

    def new_world(self, tag):
        if self.in_world():
            self.title()
        name = f"Wp03-{tag}-{os.getpid() % 100000}"
        self.raw("open", name, 0, "creative", timeout=60)
        self.hdb.loaded(300)
        self.worlds.append(name)
        self.command("gamerule doMobSpawning false")
        no_toasts(self)
        self.raw("fill", -14, TOP - 1, -14, 22, TOP - 1, 22, "minecraft:stone", timeout=60)
        self.raw("fill", -14, TOP, -14, 22, TOP + 14, 22, "minecraft:air", timeout=60)
        self.raw("time", 6000)
        self.stand(0, TOP, 0)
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
        self.wait(10)
        self.stand(0, TOP, 0)

    def stand(self, x, y, z):
        """The player on the block at (x, y, z), looking south and a little down."""
        position = None
        for _ in range(5):
            self.raw("tp", x + 0.5, y, z + 0.5, timeout=30)
            self.wait(2)
            position = self.status()["player"]["position"]
            if abs(position[0] - x - 0.5) < 0.6 and abs(position[2] - z - 0.5) < 0.6 and abs(position[1] - y) < 1.6:
                self.raw("look", 0, 20, timeout=30)
                return
            # A landing inside something is refused: go up first.
            self.raw("tp", x + 0.5, y + 30, z + 0.5, timeout=30)
        raise SystemExit(f"could not stand the player at {x} {y} {z}: {position}")

    def place(self, pos, item):
        """The control's `place`: the item goes at `pos` as a right click puts it. It is tried a
        few times: on a loaded machine the client does not always look where it was told to by
        the time the placement is made."""
        self.stand(pos[0] + 1, pos[1], pos[2])
        for attempt in range(5):
            self.raw("look", 90, 45, timeout=30)
            try:
                self.raw("place", *pos, "--item", item, timeout=30)
                return
            except ControlError:
                if attempt == 4:
                    raise
                self.wait(10)

    def wait(self, ticks):
        self.raw("wait", ticks, timeout=ticks / 20 + 60)

    def block(self, x, y, z):
        return self.raw("getblock", x, y, z, timeout=30)["block"]

    def wait_block(self, x, y, z, prefix, ticks=80):
        for _ in range(ticks):
            state = self.block(x, y, z)
            if state.startswith(prefix):
                return state
            self.wait(1)
        return self.block(x, y, z)

    def screen(self):
        return self.status()["screen"]

    def menu_open(self):
        return self.screen() not in (None, "none", "playing")

    def open_menu(self, pos, face="north"):
        """Opens the block's menu the way a player does; False when it does not open. The player
        stands next to the block on the side `face` and looks at it."""
        step = {"north": (0, -1), "south": (0, 1), "east": (1, 0)}[face]
        yaw = {"north": 0, "south": 180, "east": 270}[face]
        self.stand(pos[0] + step[0], pos[1], pos[2] + step[1])
        self.raw("look", yaw, 20, timeout=30)
        for _ in range(4):
            self.raw("interact", *pos, face, "--hold", 0.3, timeout=30)
            self.wait(3)
            if self.menu_open():
                self.wait(3)
                return True
        return False

    def ui(self):
        """The host's widgets of the open screen: id -> the widget."""
        return {widget["id"]: widget for widget in self.raw("ui", timeout=30)["widgets"]}

    def origin(self, first_slot):
        """The panel's top left on screen, from where the host draws the menu's first container
        slot (`first_slot`: the slot's top left from the panel's)."""
        bounds = self.ui()["slot-300"]["bounds"]
        return [bounds[0] - first_slot[0], bounds[1] - first_slot[1]]

    def at(self, offset, dx=0.5, dy=0.5):
        """A point inside the control at panel `offset` (x, y, width, height)."""
        x, y, w, h = offset if len(offset) == 4 else (offset[0], offset[1], 0, 0)
        return [round(self._origin[0] + x + w * dx), round(self._origin[1] + y + h * dy)]

    def shot(self, name):
        path = EVIDENCE / name
        path.unlink(missing_ok=True)
        self.raw("screenshot", path, timeout=30)
        deadline = time.monotonic() + 15
        while not path.exists():
            if time.monotonic() > deadline:
                raise SystemExit(f"no screenshot came for {name}")
            time.sleep(0.05)
        time.sleep(0.3)
        return path

    def click(self, offset, right=False, shift=False, dx=0.5, dy=0.5):
        """A click on the control at panel `offset`, with Shift held if `shift`."""
        at = self.at(offset, dx, dy)
        self.press_at(at, right, shift)
        self.wait(2)
        return at

    def press_at(self, at, right=False, shift=False):
        if shift:
            self.raw("key", "shift", "down", timeout=20)
        self.raw("click-at", *at, *(["right"] if right else []), timeout=30)
        if shift:
            self.raw("key", "shift", "up", timeout=20)

    def pick(self, slot):
        """Clicks the player's inventory slot `slot` (0 is the first hotbar one): what it holds
        goes to the cursor, or the cursor's stack goes back."""
        self.raw("click-slot", slot, timeout=30)
        self.wait(2)

    def carried(self):
        return self.raw("menu", timeout=30)["carried"]

    def items(self, pos):
        """What the server's container at `pos` holds, by slot."""
        return self.raw("container", *pos, timeout=30)["slots"]

    def power_tab(self):
        """The power ledger's tab, the second of the panel's right stack."""
        return (self.width + 11, 46)

    def away(self):
        """The pointer off every control and ledger: the panel's top left corner."""
        self.point(*self.at(NEUTRAL))
        self.wait(2)

    def on_screen(self, box):
        """A rectangle of the open panel (from its top left) as one of the window, GUI pixels."""
        return (self._origin[0] + box[0], self._origin[1] + box[1], box[2], box[3])

    def changed(self, first, second, box):
        """`changed` on a rectangle of the open panel."""
        return changed(first, second, self.on_screen(box), self.px)

    def share(self, path, box, is_colour):
        """`share` on a rectangle of the open panel; the bounds are from the panel's top left."""
        found, bounds = share(path, self.on_screen(box), self.px, is_colour)
        if bounds is None:
            return found, None
        return found, [bounds[0] - self._origin[0], bounds[1] - self._origin[1], bounds[2], bounds[3]]

    def point(self, x, y):
        """The pointer at GUI (x, y), without pressing: a wheel turn of no notch."""
        self.raw("scroll-at", x, y, 0, timeout=20)

    def hover(self, offset, dx=0.5, dy=0.5):
        self.point(*self.at(offset, dx, dy))
        self.wait(2)

    def slot300(self):
        """What the client's copy of the menu's first container slot holds."""
        return (self.ui().get("slot-300") or {}).get("stack")

    def nbt(self, pos):
        return self.raw("command", f"data get block {pos[0]} {pos[1]} {pos[2]}", timeout=30)["chat"]

    def title(self):
        """Back to the title screen, the world saved."""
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
            # A run that was cut short leaves its worlds behind; every `Wp03-` is a test's.
            if world["folder"] in self.worlds or world["folder"].startswith("Wp03-"):
                self.raw("world-delete", world["folder"], "--confirm", timeout=120)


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


def changed(first, second, box, scale):
    """The share of pixels of `box` (a rectangle of the window, GUI pixels) in the window scaled
    by `scale` that differ between two captures."""
    at = (int(box[0] * scale), int(box[1] * scale), int((box[0] + box[2]) * scale), int((box[1] + box[3]) * scale))
    a, b = picture(first).crop(at), picture(second).crop(at)
    histogram = ImageChops.difference(a, b).convert("L").histogram()
    return 1 - (histogram[0] + histogram[1]) / (a.width * a.height)


def share(path, box, scale, is_colour):
    """The share of pixels of `box` (a rectangle of the window, GUI pixels) whose colour
    `is_colour`, and their bounds (GUI pixels, from the window's top left), of the capture at
    `path`."""
    at = (int(box[0] * scale), int(box[1] * scale), int((box[0] + box[2]) * scale), int((box[1] + box[3]) * scale))
    image = picture(path).crop(at)
    found = [(x, y) for y in range(image.height) for x in range(image.width) if is_colour(image.getpixel((x, y)))]
    if not found:
        return 0.0, None
    xs, ys = [p[0] for p in found], [p[1] for p in found]
    return len(found) / (image.width * image.height), [box[0] + min(xs) / scale, box[1] + min(ys) / scale,
                                                        (max(xs) - min(xs) + 1) / scale, (max(ys) - min(ys) + 1) / scale]


def same(stack, item, count):
    """Whether the client's slot or the cursor holds `count` of `item`."""
    return stack is not None and stack["item"] == item and stack["count"] == count


def screen_box(origin, box, scale):
    """`box` (GUI pixels from the panel's top left) in the capture's pixels."""
    return (int((origin[0] + box[0]) * scale), int((origin[1] + box[1]) * scale),
            int((origin[0] + box[0] + box[2]) * scale), int((origin[1] + box[1] + box[3]) * scale))


def light(path, boxes):
    """The mean luminance (0 to 255) of the window's pixels in `boxes` (screen pixels): how
    brightly the world behind a menu is lit."""
    image = picture(path)
    total = count = 0
    for box in boxes:
        pixels = list(image.crop(box).getdata())
        total += sum(0.2126 * red + 0.7152 * green + 0.0722 * blue for red, green, blue in pixels)
        count += len(pixels)
    return total / count


def text_room(box):
    """Where a help ledger's text lies: its purple interior `box` less its border, the icon, the
    title and the margins (`ElementHelpInfo.addGuiElements`: the first line 20 under the icon's
    top, 14 from one line to the next)."""
    return (box[0] + 23, box[1] + 23, box[2] - 26, box[3] - 26)


def purple(rgb):
    """The help ledger's panel: 0xCC99FF tinted twice over its sprite (127, 71, 198)."""
    return rgb[0] > 105 and rgb[2] > 170 and rgb[2] > rgb[1] + 40 and rgb[0] > rgb[1] + 5


def ink(rgb):
    """The help ledger's text, drawn as `GuiElementText` draws colour 0: black."""
    return max(rgb) < 60


def orange(rgb):
    """The power ledger's panel: 0xD46C1F tinted twice over its sprite (137, 35, 3)."""
    return rgb[0] > 100 and 20 < rgb[1] < 70 and rgb[2] < 30


def strip(paths, out, box=None, scale=None):
    """Frames side by side, each cut to the panel with its ledgers (or to `box`)."""
    frames = []
    for path in paths:
        image = picture(path)
        if box is not None:
            frames.append(image.crop(box(path)))
        else:
            frames.append(image)
    height = max(frame.height for frame in frames)
    picture_out = Image.new("RGB", (sum(frame.width for frame in frames) + 6 * (len(frames) - 1), height), "#2c2c2c")
    x = 0
    for frame in frames:
        picture_out.paste(frame, (x, 0))
        x += frame.width + 6
    picture_out.save(EVIDENCE / out)


def ui_compare(tag, baseline, horizon, extents, rects=(), mask=False):
    """tools/ui-compare on one capture: the picture beside the baseline, and each rect's numbers."""
    metrics = EVIDENCE / f"{tag}.json"
    command = [sys.executable, str(ROOT / "tools" / "ui-compare"), str(baseline), str(horizon),
               str(EVIDENCE / f"{tag}-compare.png"), "--baseline-screen", str(BASELINE),
               "--current-body", "232", "97", "176", "166", "--extents", *(str(value) for value in extents),
               "--metrics", str(metrics),
               "--diff", str(EVIDENCE / f"{tag}-diff.png")]
    if mask:
        command += ["--mask", str(PANEL_TEXTURE)]
    for rect in rects:
        command += ["--rect", *(str(value) for value in rect)]
    subprocess.run(command, check=True, stdout=subprocess.DEVNULL)
    return json.loads(metrics.read_text())["rects"]


LEDGER = {"power": ((176, 0, 140, 120), orange), "help": ((-160, 0, 160, 120), purple)}


def ledger(game, which, want):
    """Puts the ledger `which` (`power` or `help`) open or closed as `want` says, clicking its tab
    only if it is not already: which the player chose before is remembered from menu to menu
    (`gui::remember`). Whether it is so in the end."""
    # The power ledger hangs from the panel's right edge, the help one from its left.
    box, colour = ((game.width, 0, 140, 120), orange) if which == "power" else LEDGER[which]
    for _ in range(3):
        game.away()
        game.wait(6)
        _, bounds = game.share(game.shot(f"state-{which}.png"), box, colour)
        opened = bounds is not None and bounds[2] > 30
        if opened == want:
            return True
        game.click(game.power_tab() if which == "power" else HELP_TAB)
    return False


def no_toasts(game):
    """Every recipe unlocked at once: picking coal up would otherwise raise a toast over the menu."""
    try:
        game.raw("command", "recipe give @s *", timeout=30)
    except SOCKET_ERRORS:
        pass


def stirling(game):
    """A Stirling engine placed by the player at (3, 200, 2), facing up; its position and state."""
    engine = (3, TOP, 2)
    game.raw("give", STIRLING, 1, timeout=30)
    game.wait(110)                    # the toast of new recipes goes first
    game.place(engine, STIRLING)
    for _ in range(80):
        state = game.block(*engine)
        if "type=stone" in state:
            break
        game.wait(1)
    return engine, game.block(*engine)


def open_stirling(game, engine):
    if not game.open_menu(engine):
        return False
    game._origin, game.width = game.origin((80, 41)), 176
    return True


def fuel(game, checks):
    """The fuel slot, used by hand. The world and the engine are left for `persist`."""
    name = game.new_world("fuel")
    engine, state = stirling(game)
    checks.that("fuel: the Stirling engine is placed, facing up", "type=stone" in state and "facing=up" in state, state)
    game.command("clear")
    game.raw("give", "minecraft:coal", 3, timeout=30)
    game.wait(5)
    slot = (78, 39, 20, 20)
    if not open_stirling(game, engine):
        checks.that("fuel: a right click opens the menu", False, game.screen())
        return None
    checks.that("fuel: a right click opens the menu with one container slot, empty", game.slot300() is None, game.ui().get("slot-300"))
    game.away()
    empty = game.shot("fuel-0-empty.png")
    def held(stack, item, count):
        return stack is not None and stack["item"] == item and stack["count"] == count

    # The right button puts one at a time; the cursor keeps the rest.
    game.pick(0)
    game.click(FUEL_SLOT, right=True)
    game.away()                        # the pointer off the slot: the host lights a hovered slot
    one = game.shot("fuel-1-one.png")
    checks.that("fuel: a right click with coal on the cursor puts one in (the cursor keeps 2)",
                held(game.slot300(), "minecraft:coal", 1) and held(game.carried(), "minecraft:coal", 2),
                {"slot": game.slot300(), "carried": game.carried()})
    game.click(FUEL_SLOT, right=True)
    game.wait(3)
    game.away()
    two = game.shot("fuel-2-two.png")
    checks.that("fuel: again: a second one (2), and the count drawn on the slot changes",
                held(game.slot300(), "minecraft:coal", 2) and game.changed(one, two, slot) > 0.01,
                {"slot": game.slot300(), "changed": game.changed(one, two, slot)})
    # The left button the rest.
    game.click(FUEL_SLOT)
    game.wait(4)
    game.away()
    placed = game.shot("fuel-3-placed.png")
    checks.that("fuel: a click puts the rest in (3 coal)", held(game.slot300(), "minecraft:coal", 3) and game.carried() is None,
                {"slot": game.slot300(), "carried": game.carried(), "server": game.nbt(engine)})
    drawn = game.changed(empty, placed, slot)
    checks.that(f"fuel: the client draws the stack and its count ({drawn:.1%} of the slot's pixels differ from the empty slot)",
                drawn > 0.15, drawn)
    # And takes it out.
    game.click(FUEL_SLOT)
    game.wait(4)
    game.away()                        # what the cursor holds is drawn at the pointer
    taken = game.shot("fuel-4-taken.png")
    checks.that(f"fuel: a click takes the stack out onto the cursor (x{game.carried() and game.carried()['count']}), the slot is drawn empty again",
                game.slot300() is None and held(game.carried(), "minecraft:coal", 3) and game.changed(empty, taken, slot) < 0.03,
                {"slot": game.slot300(), "carried": game.carried(), "changed": game.changed(empty, taken, slot)})
    game.click(FUEL_SLOT)
    game.wait(4)
    checks.that("fuel: the stack goes back in (3 coal)", held(game.slot300(), "minecraft:coal", 3) and game.carried() is None,
                {"slot": game.slot300(), "carried": game.carried()})
    game.raw("close", timeout=30)
    game.wait(3)
    again = open_stirling(game, engine)
    game.away()
    checks.that("fuel: closed and opened again, the slot shows the same stack", again and held(game.slot300(), "minecraft:coal", 3), game.slot300())
    reopened = game.shot("fuel-5-reopened.png")
    checks.that("fuel: drawn as before the menu was closed", game.changed(placed, reopened, slot) < 0.03, game.changed(placed, reopened, slot))
    # Burning: a Stirling engine burns while it has a redstone signal (`TileEngineStone_BC8.burn`),
    # one item at a time, whatever its power can reach. The signal arrives with the menu open.
    flame = (81, 25, 14, 14)
    checks.that("fuel: not burning, no flame is drawn over the slot", game.changed(empty, reopened, flame) < 0.02, game.changed(empty, reopened, flame))
    game.raw("setblock", engine[0] - 1, engine[1], engine[2], "minecraft:redstone_block", timeout=30)
    for _ in range(30):
        game.wait(2)
        if held(game.slot300(), "minecraft:coal", 2):
            break
    game.away()
    burning = game.shot("fuel-6-burning.png")
    checks.that("fuel: with the menu open, one coal is burnt and the slot shows 2",
                held(game.slot300(), "minecraft:coal", 2), {"slot": game.slot300(), "server": game.nbt(engine)})
    checks.that(f"fuel: the count drawn follows it ({game.changed(placed, burning, slot):.1%} of the slot changed) and the flame is drawn "
                f"({game.changed(empty, burning, flame):.1%} of its rectangle)",
                game.changed(placed, burning, slot) > 0.01 and game.changed(empty, burning, flame) > 0.1,
                [game.changed(placed, burning, slot), game.changed(empty, burning, flame)])
    game.raw("close", timeout=30)
    game.wait(3)
    strip([empty, one, two, placed, taken, burning], "fuel-strip.png",
          lambda path: screen_box(game._origin, (68, 14, 44, 50), 2))
    return name, engine


def freeze(game, pos, frozen):
    """`/bc freeze`: the engine at `pos` stops simulating (or goes on)."""
    line = game.raw("command", f"bc engine {pos[0]} {pos[1]} {pos[2]}", timeout=30)["chat"][0]
    if f"frozen={int(frozen)}" not in line:
        game.raw("command", f"bc freeze {pos[0]} {pos[1]} {pos[2]}", timeout=30)


def regress(game, checks):
    game.new_world("regress")
    engine, _ = stirling(game)
    game.command("clear")
    if not open_stirling(game, engine):
        checks.that("gui: a right click opens the menu", False, game.screen())
        return
    ledger(game, "help", False)
    ledger(game, "power", False)
    game.away()
    empty = game.shot("engine-stone-empty.png")
    rect = ui_compare("engine-stone-empty", BASELINE / "empty-window.png", empty, (22, 5, 24, 0),
                      rects=[(0, 0, 175, 166)], mask=True)[0]
    checks.that(f"gui: the empty menu matches the baseline's opaque panel pixels ({rect['pixel_match']:.4f}; R0 {R0['empty']:.4f})",
                rect["pixel_match"] >= 0.97 and rect["pixel_match"] >= R0["empty"], rect)
    # The baseline's state (ui-baseline active-state.json): 7 coal, one just lit, the power ledger
    # open. As in R0's `tests/slice1.py`: the engine frozen, its values written, the coal put in
    # by the console while the menu is closed, and the menu opened by hand.
    game.raw("close", timeout=30)
    game.wait(3)
    freeze(game, engine, True)
    game.command(f"data merge block {engine[0]} {engine[1]} {engine[2]} "
                 "{Pumping:1b,Heat:27.82d,Power:35000000L,Output:1000000L,Burn:1593,Total:1600}")
    game.raw("container", *engine, "minecraft:coal", 7, timeout=30)
    game.wait(5)
    if not open_stirling(game, engine):
        checks.that("gui: the menu opens with coal in it", False, game.screen())
        return
    checks.that("gui: the client's slot holds the 7 coal", game.slot300() == {"count": 7, "item": "minecraft:coal"}, game.slot300())
    game.click(game.power_tab())
    # The ledger has finished sliding: while it moves its text is drawn between pixels.
    settled(game, (176, 0, 140, 120), orange)
    game.away()
    game.wait(2)
    active = game.shot("engine-stone-active.png")
    rects = ui_compare("engine-stone-active", BASELINE / "active-ledger-window.png", active, (22, 5, 126, 0),
                       rects=[(0, 0, 175, 166), (176, 34, 124, 97)])
    panel, power = rects[0]["within_8"], rects[1]["within_8"]
    checks.that(f"gui: with coal in the slot and the power ledger open, the panel matches within 8 levels ({panel:.4f}; "
                f"exactly {rects[0]['pixel_match']:.4f}; R0 {R0['panel']:.4f}, floor 0.99)",
                panel >= 0.99 and panel >= R0["panel"] - 0.0001, rects[0])
    checks.that(f"gui: the open power ledger matches within 8 levels ({power:.4f}; exactly {rects[1]['pixel_match']:.4f}; "
                f"R0 {R0['ledger']:.4f})", power >= 0.97 and power >= R0["ledger"] - 0.0001, rects[1])
    # The world behind the menu: vanilla 1.21.1's one dark gradient over the blurred world, as
    # BCCE shows it (`gui::background`). The two scenes differ (the baseline's is a superflat
    # world with a structure in it), so this is a loose bound: a second layer of dark, as R0 drew,
    # takes the mean to less than half of the baseline's.
    sky = [(0, 0, 400, 180), (830, 520, 1280, 720), (480, 0, 800, 180), (0, 560, 400, 720)]
    lit, reference = light(active, sky), light(BASELINE / "active-ledger-window.png", sky)
    checks.that(f"gui: the world behind the menu is lit as the baseline's (mean luminance {lit:.1f} against {reference:.1f}, "
                 f"{lit / reference:.0%}; a second layer of dark would leave under half)",
                lit >= 0.6 * reference, {"ours": lit, "baseline": reference})
    game.raw("close", timeout=30)
    freeze(game, engine, False)


def settled(game, box, colour):
    """The bounds of `colour` in `box` (from the panel's top left) once they stop moving from one
    capture to the next: a ledger has finished sliding. None when none is there."""
    last = None
    for _ in range(12):
        game.wait(5)
        _, bounds = game.share(game.shot("state-settled.png"), box, colour)
        if bounds is not None and bounds == last:
            return bounds
        last = bounds
    return last


def help_ledger(game, checks):
    game.new_world("help")
    engine, _ = stirling(game)
    game.command("clear")
    if not open_stirling(game, engine):
        checks.that("help: a right click opens the menu", False, game.screen())
        return
    # The help ledger hangs from the panel's left edge: the whole side of the window is looked at.
    left = (-240, 0, 240, 200)
    ledger(game, "power", False)
    ledger(game, "help", False)
    game.away()
    closed = game.shot("help-0-closed.png")
    _, box = game.share(closed, (-40, 0, 40, 60), purple)
    checks.that(f"help: the help ledger is a closed tab at the panel's left ({box and round(box[2])} by {box and round(box[3])} GUI pixels of its colour; 22 by 24 with its border)",
                box is not None and 18 <= box[2] <= 23 and 20 <= box[3] <= 25 and abs(box[0] + box[2]) <= 1, box)
    game.click(HELP_TAB)
    wide = settled(game, left, purple)
    game.away()
    game.wait(2)
    opened = game.shot("help-1-open.png")
    checks.that(f"help: a click on the tab opens the ledger ({wide and round(wide[2]) + 2} GUI pixels wide, {wide and round(wide[3]) + 2} high, "
                f"its left edge at x = {wide and round(game._origin[0] + wide[0])})",
                wide is not None and wide[2] > 22 and game._origin[0] + wide[0] >= 0, wide)
    # `showHint`: until the pointer finds a control with help, the ledger says how it is used: in
    # black, 20 under the icon's top, 14 from one line to the next.
    hint, hint_box = game.share(opened, text_room(wide), ink) if wide else (0.0, None)
    checks.that(f"help: with nothing under the pointer the ledger shows its hint as black text ({hint:.1%} of its text room)",
                hint > 0.03, {"share": hint, "room": hint_box})
    # Every control with help is outlined while the ledger is open; the one under the pointer more.
    around = (60, 20, 60, 50)
    # 0xAA3333 as the help outline is tinted (each channel with itself).
    fuel_colour = lambda rgb: abs(rgb[0] - 113) <= 16 and abs(rgb[1] - 10) <= 14 and abs(rgb[2] - 10) <= 14
    game.hover(FUEL_SLOT)
    game.wait(4)
    on_fuel = game.shot("help-2-fuel.png")
    outline, outline_box = game.share(on_fuel, around, fuel_colour)
    checks.that(f"help: with the ledger open the fuel slot is outlined in its help's colour ({outline:.1%} of the area round it)",
                outline > 0.02, {"share": outline, "bounds": outline_box})
    top = (-wide[2] if wide else 0, 4, (wide[2] if wide else 0) + 2, 20)
    checks.that(f"help: the ledger shows the fuel's help: its top changed ({game.changed(opened, on_fuel, top):.1%})",
                game.changed(opened, on_fuel, top) > 0.02, game.changed(opened, on_fuel, top))
    game.hover((88, 32))
    game.wait(4)
    on_flame = game.shot("help-3-flame.png")
    checks.that(f"help: resting on the flame shows the other entry instead ({game.changed(on_fuel, on_flame, top):.1%} of the ledger's top changed)",
                game.changed(on_fuel, on_flame, top) > 0.02, game.changed(on_fuel, on_flame, top))
    # The ledger grows to what it explains and then stands still (`Ledger_Neptune.tick`): two
    # lines of text make it 27 + 14 x 2 = 55 high, each line one more 14; its inside is 2 less.
    room = settled(game, left, purple)
    settled_shot = game.shot("help-4-settled.png")
    lines = room and round((room[3] - 53) / 14)
    checks.that(f"help: once it has grown the ledger is {room and round(room[3]) + 2} GUI pixels high "
                f"({lines} line(s) of text after the first: 27 + 14 per line), its right edge on the panel's",
                room is not None and lines >= 0 and abs(room[3] - (53 + 14 * lines)) <= 1.5
                and abs(room[0] + room[2] + 1) <= 1.5, room)
    written, written_box = game.share(settled_shot, text_room(room), ink) if room else (0.0, None)
    checks.that(f"help: the text is drawn in black under the title ({written:.1%} of the text room)",
                written > 0.03, {"share": written, "room": written_box})
    strip([closed, opened, on_fuel, on_flame, settled_shot], "help-strip.png",
          lambda path: screen_box(game._origin, (-190, -2, 370, 110), 2))
    ledger(game, "help", False)
    game.raw("close", timeout=30)


def scale(game, checks):
    """The same panel coordinates at GUI scale 2 and 3."""
    game.new_world("scale")
    engine, _ = stirling(game)
    demo = (6, TOP, 2)
    game.raw("setblock", *demo, DEMO, timeout=30)
    game.command("clear")
    game.raw("give", "minecraft:coal", 3, timeout=30)
    game.wait(5)
    held = lambda stack: same(stack, "minecraft:coal", 3)
    opened, origin_of = {}, {}
    for scale in (2, 3):
        game.raw("options-set", "guiScale", scale, timeout=20)
        game.px = scale
        game.wait(5)
        gui = game.raw("ui", timeout=30)["gui_size"]
        expected = [(gui[0] - 176) / 2, (gui[1] - 166) / 2]
        if not open_stirling(game, engine):
            checks.that(f"scale {scale}: the Stirling menu opens", False, game.screen())
            continue
        origin = game._origin
        origin_of[scale] = list(origin)
        checks.that(f"scale {scale}: the panel is centred at ({origin[0]:.1f}, {origin[1]:.1f}) of {gui[0]:.0f} by {gui[1]:.0f}",
                    all(abs(a - b) < 1.5 for a, b in zip(origin, expected)), {"origin": origin, "expected": expected, "gui": gui})
        # The fuel slot: the click at its panel coordinates puts the coal in, and takes it out.
        game.pick(0)
        game.click(FUEL_SLOT)
        game.wait(4)
        game.away()
        game.shot(f"scale{scale}-fuel.png")
        checks.that(f"scale {scale}: a click at the fuel slot's panel coordinates puts the coal in",
                    held(game.slot300()), game.slot300())
        game.click(FUEL_SLOT)
        game.wait(3)
        checks.that(f"scale {scale}: and takes it out", game.slot300() is None and held(game.carried()),
                    {"slot": game.slot300(), "carried": game.carried()})
        game.pick(0)
        # The ledgers' tabs: the power ledger, then the help ledger.
        game.pick(0)
        game.click(game.power_tab())
        game.wait(12)
        game.away()
        game.wait(2)
        power = game.shot(f"scale{scale}-power.png")
        _, box = game.share(power, (176, 0, 140, 120), orange)
        checks.that(f"scale {scale}: a click at the power tab's panel coordinates opens the ledger "
                    f"({box and round(box[2])} GUI pixels wide, from the panel's edge to its far end)",
                    box is not None and 120 <= box[2] <= 126, box)
        game.click(game.power_tab())
        game.wait(10)
        game.click(HELP_TAB)
        game.wait(12)
        game.away()
        game.wait(2)
        opened[scale] = game.shot(f"scale{scale}-help.png")
        _, box = game.share(opened[scale], (-160, 0, 160, 120), purple)
        checks.that(f"scale {scale}: a click at the help tab's panel coordinates opens the ledger "
                    f"({box and round(box[2])} GUI pixels wide, its left edge at x = {box and round(game._origin[0] + box[0])})",
                    box is not None and box[2] > 30, box)
        game.raw("close", timeout=30)
        game.wait(3)
        # The demo menu: LARGE adds one.
        if game.open_menu(demo):
            game._origin = game.origin((8, 14))
            gui = game.raw("ui", timeout=30)["gui_size"]
            expected = [(gui[0] - 268) / 2, (gui[1] - 236) / 2]
            checks.that(f"scale {scale}: the demo panel is centred at ({game._origin[0]:.1f}, {game._origin[1]:.1f})",
                        all(abs(a - b) < 1.5 for a, b in zip(game._origin, expected)), {"origin": game._origin, "expected": expected})
            game.away()
            game.shot(f"scale{scale}-demo.png")
            game.click(DEMO_AT["large"])
            game.wait(4)
            raw = " ".join(game.nbt(demo))
            presses = re.findall(r"Press: (-?\d+)", raw)
            checks.that(f"scale {scale}: a click at LARGE's panel coordinates presses it (Press = {presses and presses[0]})",
                presses and int(presses[0]) == scale - 1, raw)
            ledger(game, "help", False)
            ledger(game, "power", False)
            game.raw("close", timeout=30)
            game.wait(3)
    game.raw("options-set", "guiScale", 2, timeout=20)
    game.px = 2
    if len(opened) == 2:
        # The same state at the two scales: the panel with its ledgers' room (the same GUI
        # rectangle) cut from each capture and brought to the same pixel size.
        room = (-60, -10, 300, 190)
        cuts = [picture(opened[s_]).crop(tuple(int(round(v * s_)) for v in screen_box(origin_of[s_], room, s_))).resize((600, 400), Image.BILINEAR) for s_ in (2, 3)]
        histogram = ImageChops.difference(cuts[0], cuts[1]).convert("L").histogram()
        alike = 1 - sum(histogram[48:]) / (600 * 400)
        checks.that(f"scale: the panel with its ledgers drawn at 3 is the one at 2 enlarged ({alike:.1%} of it within 48 levels)",
                    alike > 0.95, alike)
        strip([opened[2], opened[3]], "scale-strip.png")


def edge(game, checks, window):
    """A small window: what the ledgers do at its edges."""
    scale = 2
    width, height = window[0] // scale, window[1] // scale
    room = (width - 176) // 2
    game.new_world("edge")
    engine, _ = stirling(game)
    game.command("clear")
    if not open_stirling(game, engine):
        checks.that("edge: a right click opens the menu", False, game.screen())
        return
    gui = game.raw("ui", timeout=30)["gui_size"]
    checks.that(f"edge: the {window[0]}x{window[1]} window is laid out at GUI scale {scale} ({gui[0]:.0f} by {gui[1]:.0f})",
                [round(v) for v in gui] == [width, height], {"gui": gui, "window": window})
    game.away()
    closed = game.shot("edge-0-closed.png")
    left_of_panel = (-game._origin[0], 0, game._origin[0], height)
    _, tab = game.share(closed, left_of_panel, purple)
    ledger(game, "power", True)
    ledger(game, "help", True)
    game.away()
    # Both ledgers have finished sliding.
    settled(game, left_of_panel, purple)
    game.away()
    shot = game.shot("edge-1-ledgers.png")
    # The help ledger, left of the panel: its bounds are given from the window's left edge.
    _, help_box = game.share(shot, left_of_panel, purple)
    checks.that(f"edge: in a {window[0]}x{window[1]} window the help ledger opens ({tab and round(tab[2])} -> "
                f"{help_box and round(help_box[2])} GUI pixels wide) no wider than the room on its side ({room}; less two), "
                f"and its left edge is on the screen (x = {help_box and round(game._origin[0] + help_box[0])})",
                tab is not None and help_box is not None and tab[2] <= 23 and 22 < help_box[2] <= room
                and game._origin[0] + help_box[0] >= 0,
                {"tab": tab, "open": help_box, "room": room, "origin": game._origin})
    # The machine's ledger keeps its size and runs past the edge, as BCCE's do (`Ledger_Neptune.fitToScreen`
    # is false for them): its drawn height is the 97 of a full window, and it reaches the window's edge.
    _, power_box = game.share(shot, (176, 0, room, 130), orange)
    checks.that(f"edge: the power ledger keeps its size: {power_box and round(power_box[3])} GUI pixels high (97 in a full window), "
                f"drawn from the panel to the window's edge ({power_box and round(power_box[2])} of {room} GUI pixels)",
                power_box is not None and 92 <= power_box[3] <= 100 and power_box[2] >= room - 1,
                {"ledger": power_box, "room": room})
    # The help ledger's text wraps to what room it has (`HelpLedgerLayout.textWidth`: the room
    # less 32): resting on the fuel slot shows its help instead of the hint, and the ledger still
    # keeps to the room.
    _, plain = game.share(shot, left_of_panel, purple)
    top = (-room, 4, room, 30)
    game.hover(FUEL_SLOT)
    tall = settled(game, left_of_panel, purple)
    wrapped = game.shot("edge-2-wrapped.png")
    written, _ = game.share(wrapped, text_room(tall), ink) if tall else (0.0, None)
    checks.that(f"edge: with the fuel's help the ledger keeps to the room ({tall and round(tall[2])} GUI pixels wide of {room}) "
                f"and wraps its text there ({written:.1%} of its text room is black; the hint's ledger was {plain and round(plain[3])} "
                f"high, this is {tall and round(tall[3])})",
                tall is not None and 22 < tall[2] <= room and written > 0.03 and game.changed(shot, wrapped, top) > 0.02,
                {"with text": tall, "hint": plain, "room": room, "text": written})
    game.raw("close", timeout=30)
    game.wait(3)


def demo(game, checks, keep=False):
    """Every control of the debug menu. The world and the block are left for `persist`."""
    name = game.new_world("demo")
    block = (6, TOP, 3)
    game.raw("setblock", *block, DEMO, timeout=30)
    game.command("clear")
    game.raw("give", "minecraft:coal", 8, timeout=30)
    game.raw("give", "minecraft:iron_ingot", 5, timeout=30)
    game.raw("give", "minecraft:diamond", 3, timeout=30)
    game.wait(110)                    # the toast of new recipes goes first
    if not game.open_menu(block):
        checks.that("demo: a right click opens the menu", False, game.screen())
        return None
    game._origin, game.width = game.origin((8, 14)), 268
    scale = 2
    # In no creative tab and in no recipe: Horizon fills its tabs from these declarations alone, so
    # a player never comes across the demo but by `/give` or `setblock`.
    listed = sorted(str(path.relative_to(ROOT)) for name in ("creative_tab", "recipe")
                    for path in (ROOT / "data").glob(f"*/horizon/{name}/**/*.json") if "gui_demo" in path.read_text())
    checks.that("demo: the debug block is in no creative tab and in no recipe", not listed, listed)
    widgets = game.ui()
    ids = sorted(key for key in widgets if re.fullmatch(r"slot-3\d\d", key))
    checks.that(f"demo: the host draws three container slots ({', '.join(ids)}) where the menu says, and hides the record slot (303)",
                ids == ["slot-300", "slot-301", "slot-302"]
                and [round(v) for v in widgets["slot-300"]["bounds"]] == [round(game._origin[0] + 8), round(game._origin[1] + 14), 16, 16],
                {key: widgets[key] for key in ids})
    game.away()
    base = game.shot("demo-0-open.png")

    def raw():
        return " ".join(game.nbt(block))

    def number(key):
        found = re.findall(rf"\b{key}: (-?\d+)", raw())
        return int(found[0]) if found else None

    at = DEMO_AT
    # --- Every kind of button, the left button.
    keys = ("Press", "Small", "Half", "Tiny", "Lock", "Image", "Vanilla")
    for control in ("large", "small", "half", "tiny", "lock", "image", "vanilla"):
        game.click(at[control])
        game.wait(4)
    values = {key: number(key) for key in keys}
    checks.that(f"demo: a click on each kind of button reaches the server ({values})",
                values == {key: 1 for key in keys}, {"server": raw(), "values": values})
    pressed = game.shot("demo-1-buttons.png")
    labels = [game.changed(base, pressed, at[c]) for c in ("large", "small", "half")]
    actives = [game.changed(base, pressed, at[c]) for c in ("lock", "image")]
    checks.that(f"demo: the labels of the buttons show what the server keeps "
                f"({[round(share_ * 100, 1) for share_ in labels]}% of each button changed)",
                all(0.004 < share_ < 0.05 for share_ in labels), labels)
    checks.that("demo: the lock and the image button are drawn in their active look", all(share_ > 0.02 for share_ in actives), actives)
    # The right button the other way, Shift makes it ten.
    game.click(at["large"], right=True)
    game.wait(4)
    checks.that("demo: LARGE: the right button presses it the other way (Press = 0)", number("Press") == 0, raw())
    game.click(at["large"], shift=True)
    game.wait(4)
    checks.that("demo: LARGE: Shift makes it ten (Press = 10)", number("Press") == 10, raw())
    # The toggle switches back; the radio pair.
    game.click(at["toggle"])
    game.click(at["toggle"])
    game.wait(4)
    checks.that("demo: Toggle: on by one click, off by the next (Toggle = 0)", number("Toggle") == 0, raw())
    game.click(at["off"])
    game.wait(4)
    radios = game.shot("demo-2-radio.png")
    drawn = [game.changed(pressed, radios, at[c]) for c in ("on", "off")]
    checks.that("demo: the radio pair: Off is chosen (Radio = 1) and the choice is drawn",
                number("Radio") == 1 and max(drawn) > 0.02, [number("Radio"), drawn])
    game.click(at["on"])
    game.wait(4)
    checks.that("demo: and On again (Radio = 0)", number("Radio") == 0, raw())
    game.click(at["right"])
    game.wait(4)
    game.click(at["right"])
    game.wait(4)
    game.click(at["left"])
    game.wait(4)
    checks.that("demo: the arrows turn the page number (1/10 -> 3/10 -> 2/10; Page = 1)", number("Page") == 1, raw())
    # --- Hovering.
    game.hover(at["small"], 0.5, 2.0)
    game.wait(3)
    plain = game.shot("demo-3-plain.png")
    game.hover(at["large"])
    game.wait(4)
    hovered = game.shot("demo-4-hover.png")
    moved = game.changed(plain, hovered, at["large"])
    checks.that(f"demo: resting on LARGE changes its look ({moved:.1%} of its pixels)", moved > 0.05, moved)
    tip = game.changed(plain, hovered, (130, 24, 130, 24))
    checks.that(f"demo: and its tooltip is drawn by the pointer ({tip:.1%} of the area right of it)", tip > 0.2, tip)
    game.hover(at["tip"])
    game.wait(4)
    game.shot("demo-5-tooltip.png")
    # --- Ghost slots.
    game.pick(0)                      # the cursor holds 8 coal
    game.click(at["ghost0"])
    game.wait(4)
    game.away()
    game.wait(2)
    ghosts = game.shot("demo-6-ghost.png")
    checks.that("demo: a ghost slot takes a copy of what the cursor holds, and the cursor keeps it (coal x8)",
                '0: {count: 8, id: "minecraft:coal"}' in raw() and same(game.carried(), "minecraft:coal", 8), raw())
    drawn = game.changed(hovered, ghosts, (68, 15, 16, 16))
    checks.that(f"demo: the ghost slot is drawn ({drawn:.1%} of it changed)", drawn > 0.15, drawn)
    game.click(at["ghost0"])          # the same item again: the count adjusts
    game.wait(4)
    checks.that("demo: the same item again adds to the slot's count (8 + 8 = 16)", '0: {count: 16, id: "minecraft:coal"}' in raw(), raw())
    game.click(at["ghost0"], right=True)
    game.wait(4)
    checks.that("demo: the right button adds one (17)", '0: {count: 17, id: "minecraft:coal"}' in raw(), raw())
    game.pick(0)
    game.pick(1)                      # the cursor holds 5 iron
    game.click(at["ghost1"], right=True)
    game.wait(4)
    checks.that("demo: a new ghost slot with the right button takes one (iron x1)", '1: {count: 1, id: "minecraft:iron_ingot"}' in raw(), raw())
    game.click(at["ghost2"])          # the left button: all 5
    game.wait(4)
    checks.that("demo: the left button takes what the cursor holds in another slot (iron x5)", '2: {count: 5, id: "minecraft:iron_ingot"}' in raw(), raw())
    game.pick(1)
    game.click(at["ghost2"], shift=True)
    game.wait(4)
    checks.that("demo: Shift clears a ghost slot", "2: {" not in raw().split("Ghost: {", 1)[1], raw())
    # --- The record slot: a container slot the host hides, answered by the menu.
    game.pick(2)                      # the cursor holds 3 diamonds
    game.click(at["record"])
    game.wait(4)
    game.away()
    game.wait(2)
    recorded = game.shot("demo-7-record.png")
    items = game.items(block)
    checks.that("demo: a record slot keeps one of what the cursor holds in the machine's slot 3; the cursor keeps the rest",
                same(items[3], "minecraft:diamond", 1) and same(game.carried(), "minecraft:diamond", 3),
                {"container": items, "carried": game.carried()})
    drawn = game.changed(ghosts, recorded, (128, 14, 18, 18))
    checks.that(f"demo: the record slot is drawn by the menu ({drawn:.1%} of it changed)", drawn > 0.15, drawn)
    # --- What the host's slots take: nothing goes into the output slot or the fixed one by hand.
    game.click(at["output"])
    game.wait(4)
    checks.that("demo: nothing goes into an output slot by hand", game.items(block)[1] is None, game.items(block))
    game.click(at["fixed"])
    game.wait(4)
    checks.that("demo: nor into a fixed slot", game.items(block)[2] is None, game.items(block))
    game.click(at["slot"])            # the plain slot: the cursor's 3 diamonds go in
    game.wait(4)
    checks.that("demo: a plain container slot takes them (diamond x3)",
                same(game.items(block)[0], "minecraft:diamond", 3) and game.carried() is None,
                {"container": game.items(block), "carried": game.carried()})
    game.click(at["slot"])
    game.wait(4)
    checks.that("demo: and gives them back",
                game.items(block)[0] is None and same(game.carried(), "minecraft:diamond", 3),
                {"container": game.items(block), "carried": game.carried()})
    game.pick(2)
    # --- Scrollbars.
    game.hover(at["small"], 0.5, 2.0)
    top = game.shot("demo-8-list-top.png")
    game.raw("scroll-at", *game.at(at["lista"]), -2, timeout=20)
    game.wait(3)
    scrolled = game.shot("demo-9-list-scrolled.png")
    a_list = game.changed(top, scrolled, at["lista"])
    checks.that(f"demo: the wheel over a list scrolls it ({a_list:.1%} of its pixels changed)", a_list > 0.05, a_list)
    game.raw("scroll-at", *game.at(at["listb"]), -9, timeout=20)
    game.wait(3)
    end = game.shot("demo-10-list-end.png")
    b_list, b_still = game.changed(scrolled, end, at["listb"]), game.changed(top, scrolled, at["listb"])
    checks.that(f"demo: a list beside it did not move with the first ({b_still:.1%}) and scrolls itself ({b_list:.1%})",
                b_still < 0.02 and b_list > 0.05, [b_still, b_list])
    game.raw("scroll-at", *game.at(at["listb"]), 1, timeout=20)
    game.wait(3)
    back = game.shot("demo-11-list-back.png")
    turned = [game.changed(end, back, at["listb"]), game.changed(end, back, at["trackb"])]
    checks.that(f"demo: the wheel up turns it back one row ({turned[0]:.1%} changed; its thumb: {turned[1]:.1%})",
                turned[0] > 0.02 and turned[1] > 0.05, turned)
    game.raw("drag-at", *game.at(at["tracka"], 0.5, 0.2), *game.at(at["tracka"], 0.5, 0.98), timeout=20)
    game.wait(3)
    dragged = game.shot("demo-12-drag.png")
    a_drag = game.changed(scrolled, dragged, at["lista"])
    checks.that(f"demo: dragging a thumb scrolls its list ({a_drag:.1%} changed)", a_drag > 0.05, a_drag)
    before = game.shot("demo-13-share-top.png")
    game.raw("scroll-at", *game.at(at["listc"]), -12, timeout=20)
    game.wait(3)
    after = game.shot("demo-14-share-scrolled.png")
    share_list = [game.changed(before, after, at["listc"]), game.changed(before, after, at["trackc"])]
    checks.that(f"demo: a list whose thumb is the share shown scrolls too ({share_list[0]:.1%}; its thumb moves: {share_list[1]:.1%})",
                share_list[0] > 0.05 and share_list[1] > 0.05, share_list)
    # --- The text field.
    game.click(at["field"])
    game.wait(2)
    game.raw("type", "robot_7", timeout=20)
    game.wait(2)
    game.away()
    typing = game.shot("demo-15-typing.png")
    typed_in = game.changed(after, typing, at["field"])
    checks.that(f"demo: typing shows in the field ({typed_in:.1%} of it changed)", typed_in > 0.02, typed_in)
    game.raw("key", "enter", "tap", timeout=20)
    game.wait(8)
    typed = game.shot("demo-16-typed.png")
    checks.that("demo: Enter sends it: the server keeps Name = robot_7", 'Name: "robot_7"' in raw(), raw())
    echo = game.changed(typing, typed, (72, 134, 80, 10))
    checks.that(f"demo: the menu shows what the server kept under the field ({echo:.1%} changed)", echo > 0.02, echo)
    game.raw("type", "x", timeout=20)
    game.wait(2)
    game.raw("key", "enter", "tap", timeout=20)
    game.wait(8)
    checks.that("demo: the field takes a second text (Name = robot_7x)", 'Name: "robot_7x"' in raw(), raw())
    # --- A button the client answers itself: it asks the guide for a page, and the hand-over is
    # answered on the next client tick (the demo answers its own page; the guide is package 29's).
    game.away()
    before_guide = game.shot("demo-17a-guide-before.png")
    game.click(at["guide"])
    game.wait(6)
    game.away()
    game.wait(2)
    after_guide = game.shot("demo-17b-guide-after.png")
    asked = game.changed(before_guide, after_guide, at["guide"])
    checks.that(f"demo: a button the client answers itself asks the guide for a page and is answered on the next tick "
                f"({asked:.1%} of the button changed; nothing reaches the server)", asked > 0.02 and number("Press") == 10,
                {"changed": asked, "press": number("Press")})
    # --- A ghost slot under the pointer.
    game.hover(at["small"], 0.5, 2.0)
    off = game.shot("demo-17-ghost-off.png")
    game.hover(at["ghost1"])
    game.wait(4)
    on = game.shot("demo-18-ghost-on.png")
    lit = game.changed(off, on, (88, 15, 16, 16))
    checks.that(f"demo: resting on a filled ghost slot lights it ({lit:.0%} of it changed; its tooltip is in demo-18-ghost-on.png)",
                lit > 0.5, lit)
    # --- The gauge, the arrow and the tank.
    orange_gauge = lambda rgb: rgb[0] > 150 and 40 < rgb[1] < 140 and rgb[2] < 90
    dark = lambda rgb: max(rgb) < 120
    water = lambda rgb: rgb[2] > 180 and rgb[0] < 130 and rgb[1] < 170
    fills = [(game.share(path, at["gauge"], orange_gauge)[0], game.share(path, at["arrow"], dark)[0], game.share(path, at["tank"], water)[0])
             for path in (base, typed, on)]
    checks.that(f"demo: the tank is drawn filled ({fills[0][2]:.0%}); the gauge and the arrow are drawn and move "
                f"(gauge {[round(f[0], 2) for f in fills]}, arrow {[round(f[1], 2) for f in fills]})",
                fills[0][2] > 0.3 and max(f[0] for f in fills) > 0.2 and max(f[1] for f in fills) > 0.1
                and (fills[0][0] != fills[2][0] or fills[0][1] != fills[2][1]), fills)
    # --- The ledgers, and help.
    ledgers_open = [ledger(game, "power", True), ledger(game, "help", True)]
    game.hover(at["small"], 0.5, 2.0)
    game.wait(3)
    ledgers = game.shot("demo-19-ledgers.png")
    _, power_box = game.share(ledgers, (268, 0, 140, 120), orange)
    _, help_box = game.share(ledgers, (-160, 0, 160, 120), purple)
    opened = [box[2] if box else 0 for box in (power_box, help_box)]
    checks.that(f"demo: the power ledger ({opened[0]:.0f} GUI pixels wide) and the help ledger ({opened[1]:.0f}) open beside the demo menu",
                all(ledgers_open) and opened[0] > 30 and opened[1] > 22, {"power": power_box, "help": help_box, "set": ledgers_open})
    game.hover(at["large"])
    game.wait(4)
    helped = game.shot("demo-20-help.png")
    yellow = lambda rgb: rgb[0] > 200 and rgb[1] > 180 and rgb[2] < 110
    outline, _ = game.share(helped, (0, 30, 216, 32), yellow)
    checks.that(f"demo: with the help ledger open, resting on LARGE outlines it in its help's colour ({outline:.1%} of the band round it)",
                outline > 0.002, outline)
    checks.that("demo: the menu is still open after all of it", game.menu_open(), game.screen())
    strip([base, pressed, ghosts, recorded, dragged, typed, on, helped], "demo-strip.png",
          lambda path: screen_box(game._origin, (-30, -8, 330, 175), 2))
    game.raw("close", timeout=30)
    game.wait(3)
    ledger(game, "help", False)
    ledger(game, "power", False)
    # --- A fixed slot, filled by the console as no hand can: nothing comes out of it by hand.
    game.raw("container", *block, "minecraft:diamond", 3, timeout=30)
    game.wait(2)
    items = game.items(block)
    saved = re.search(r"Items: \[(.*?)\](?:, | ?\})", raw(), re.S)
    game.say(f"    the server's container: {items}; its saved Items: {saved and saved.group(1)}")
    if saved and items[0] is not None:
        # `Items` is the whole list: the record slot's entry stays in it, the first one is moved
        # to slot 2.
        entries = saved.group(1)
        first, rest = entries.split("},", 1) if "}," in entries else (entries, "")
        merged = re.sub(r"Slot: \d+b", "Slot: 2b", first + "}") + ("," + rest if rest else "")
        game.command(f"data merge block {block[0]} {block[1]} {block[2]} {{Items:[{merged}]}}")
        game.wait(5)
        filled = game.items(block)[2] is not None
        if game.open_menu(block):
            game._origin = game.origin((8, 14))
            game.pick(3)            # an empty hotbar slot: the cursor is empty
            game.click(at["fixed"])
            game.wait(4)
            game.away()
            game.wait(2)
            game.shot("demo-21-fixed.png")
            checks.that("demo: nothing comes out of a fixed slot by hand (it still holds what was put in it)",
                        filled and game.items(block)[2] is not None and game.carried() is None,
                        {"container": game.items(block), "carried": game.carried()})
            game.raw("close", timeout=30)
            game.wait(3)
    else:
        checks.that("demo: nothing comes out of a fixed slot by hand", False, f"the console's write did not land in slot 0: {items}")
    return (name, block) if keep else None


def persist(game, checks, worlds):
    """The client quits and comes back: what the machines show is what they kept."""
    fuel_world, engine = worlds["fuel"]
    demo_world, block = worlds["demo"]
    game.quit()
    game.start()
    game.open_world(fuel_world)
    game.open_world(demo_world)
    after = " ".join(game.nbt(block))
    checks.that("persist: the server still has what the menu changed (Press 10, Lock 1, the ghosts, the record slot, Name)",
                "Press: 10" in after and "Lock: 1" in after and '1: {count: 1, id: "minecraft:iron_ingot"}' in after
                and 'Name: "robot_7x"' in after, after)
    items = game.items(block)
    checks.that("persist: the record slot and the fixed slot kept their items", same(items[3], "minecraft:diamond", 1) and items[2] is not None, items)
    if game.open_menu(block):
        game._origin = game.origin((8, 14))
        game.away()
        game.wait(4)
        game.shot("persist-demo.png")
        game.raw("close", timeout=30)
        game.wait(3)
    game.title()
    game.open_world(fuel_world)
    checks.that("persist: the engine's slot still holds the 2 coal", same(game.items(engine)[0], "minecraft:coal", 2), game.items(engine))
    if open_stirling(game, engine):
        game.away()
        game.wait(4)
        game.shot("persist-engine.png")
        checks.that("persist: and the Stirling menu shows them after the world was saved, left and entered again",
                    same(game.slot300(), "minecraft:coal", 2), game.slot300())
        game.raw("close", timeout=30)
    # Only what this run's clients wrote: the log is appended to from run to run.
    with open(EVIDENCE / "client.log", "rb") as log:
        log.seek(LOG_FROM)
        text = log.read().decode(errors="replace")
    bad = [line[:220] for line in text.splitlines() if re.search(r"Failed to save chunk|NBT at byte|stopped its group|stopped with an error", line)]
    checks.that("persist: neither session failed to save the world or lost the mod's group (this run's log only)", not bad, bad)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--task", default=os.environ.get("BC_TASK", "wp03"))
    parser.add_argument("--only", default=",".join(PARTS), help="the parts to run")
    args = parser.parse_args()
    parts = args.only.split(",")
    unknown = [part for part in parts if part not in PARTS]
    if unknown:
        parser.error(f"unknown part(s) {', '.join(unknown)}; known: {', '.join(PARTS)}")
    if "persist" in parts and not {"fuel", "demo"} <= set(parts):
        parser.error("persist needs fuel and demo: they leave the worlds it enters again")
    EVIDENCE.mkdir(parents=True, exist_ok=True)
    whole = len(parts) == len(PARTS)
    # The client's log is appended to; a whole run starts it anew, a part is read from where it
    # starts (`persist` looks for a lost group in this run's part alone).
    global LOG_FROM
    if whole:
        (EVIDENCE / "client.log").write_text("")
    LOG_FROM = (EVIDENCE / "client.log").stat().st_size if (EVIDENCE / "client.log").exists() else 0
    trace = "run.log" if whole else f"run-{','.join(parts)}.log"
    summary_file = EVIDENCE / "summary.json"
    previous = json.loads(summary_file.read_text()) if summary_file.exists() and not whole else {}
    game = Game(args.task, open(EVIDENCE / trace, "w"))
    checks = Checks(game)
    worlds = {}
    started = time.monotonic()
    game.say(f"## wp03 {time.strftime('%Y-%m-%d %H:%M')} load {os.getloadavg()[0]:.1f} parts {','.join(parts)}")
    try:
        game.start()
        if "fuel" in parts:
            worlds["fuel"] = fuel(game, checks)
        if "regress" in parts:
            regress(game, checks)
        if "help" in parts:
            help_ledger(game, checks)
        if "scale" in parts:
            scale(game, checks)
        if "edge" in parts:
            game.title()
            game.stop()
            game.start((640, 480))
            edge(game, checks, (640, 480))
            game.title()
            game.stop()
            game.start()
        if "demo" in parts:
            worlds["demo"] = demo(game, checks, keep="persist" in parts)
        if "persist" in parts and worlds.get("fuel") and worlds.get("demo"):
            persist(game, checks, worlds)
    finally:
        try:
            game.delete_worlds()
        except (*SOCKET_ERRORS, KeyError, SystemExit) as error:
            game.say(f"the test worlds were not all deleted: {error}")
        game.stop()
    failed = checks.failed()
    # Parts run alone take the place of their own checks in the record; the others stay.
    record = previous.get("checks", [])
    record = [check for check in record if check["check"].split(":")[0] not in parts] + checks.results
    record.sort(key=lambda check: parts.index(check["check"].split(":")[0]) if check["check"].split(":")[0] in parts else -1)
    summary = {"checks": record, "failed": sum(not check["ok"] for check in record), "parts": parts,
               "load_at_start": os.getloadavg()[0], "seconds": round(time.monotonic() - started),
               "at": time.strftime("%Y-%m-%d %H:%M")}
    summary_file.write_text(json.dumps(summary, ensure_ascii=False, indent=2) + "\n")
    game.say(f"{len(checks.results) - len(failed)} passed, {len(failed)} failed in {summary['seconds']} s; "
             f"the record holds {len(record)} checks, {summary['failed']} failed")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
