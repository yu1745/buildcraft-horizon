"""WP30 实机，限 bc103 的隔离游戏目录。"""
import argparse
from pathlib import Path
import wp03
from PIL import Image, ImageChops

E = wp03.EVIDENCE = Path(__file__).resolve().parents[1] / "evidence/wp30"
KEY = "buildcraftcore.display.updates.automaticcheck"


def show(g, page):
    g.raw("command", "bc " + page)
    g.wait(3)
    assert g.raw("scroll-at", 320, 180, 0)["screen"] == "mod"
    g.wait(1)


def smoke(g):
    g.start()
    world = g.new_world("settings")
    show(g, "updates")
    before = g.shot("on.png")
    g.raw("click-at", 288, 158)
    g.wait(2)
    g.raw("scroll-at", 320, 180, 0)
    after = g.shot("off.png")
    g.quit()
    files = list((g.dir / "horizon-mods").rglob(KEY))
    g.say(str(files))
    if not files:
        g.say(str(list((g.dir / "horizon-mods/.horizon-mod-data/buildcraft").glob("*"))))
    assert len(files) == 1 and files[0].read_text().strip() == "false"
    g.start()
    g.open_world(world)
    show(g, "updates")
    again = g.shot("restart.png")
    g.quit()
    def button(path):
        return Image.open(path).convert("RGB").crop((300, 300, 980, 332))
    assert ImageChops.difference(button(before), button(after)).getbbox()
    assert not ImageChops.difference(button(after), button(again)).getbbox()


def click(g, x, y):
    g.raw("click-at", x, y)
    g.wait(2)


def edit(g, key, value=None):
    click(g, 100, 56)
    g.raw("type", key)
    g.wait(2)
    click(g, 530, 106)
    if value is not None:
        g.raw("type", value)
        g.wait(2)


def state(g, profile="DEFAULT", loss="false", battery=1024000000, notify="false"):
    line = g.command("bc configstate")[0]
    assert f"profile={profile} loss={loss} distiller={battery} auto=true notify={notify}" in line, line


def functional(g):
    import wp17
    cfg = g.dir / "config/buildcraft"
    server = cfg / "server-defaults.properties"
    assert not server.exists()
    cfg.mkdir(parents=True, exist_ok=True)
    release = cfg / "update.properties"
    release.write_text("currentVersion=8.0.34\nlatestVersion=8.0.35\ntarget=1.21.1-neoforge\n")
    g.start()
    world = g.new_world("functional")
    g.shot("entry.png")
    auto_opened = g.raw("scroll-at", 320, 180, 0)["screen"] == "mod"
    g.say(f"自动提醒={auto_opened} 文件={list(cfg.glob('*'))}")
    if not auto_opened:
        show(g, "warning")
    g.shot("update_warning.png")
    click(g, 450, 200)
    g.raw("scroll-at", 10, 10, 0)
    g.wait(1)
    g.shot("update_settings.png")
    click(g, 320, 236)
    click(g, 450, 226)
    state(g, notify="true")
    initial = server.read_text()
    rows = [r.split("|") for r in (wp03.ROOT / "docs/wp30.md").read_text().splitlines() if r.startswith("|buildcraft")]
    assert len(rows) == 257
    installed = dict(line.split("=", 1) for line in initial.splitlines() if "=" in line)
    for index, (_, key, kind, value, _, scope, *_) in enumerate(rows):
        if scope == "服务端":
            actual = installed[key]
        else:
            name, actual = g.command(f"bc configstate {index}")[0].split("=", 1)
            assert name == key
        assert (float(actual) == float(value) if kind == "小数" else actual == value.strip('"')), (key, actual, value)
        g.say(f"默认 {key}={actual}")
    show(g, "config")
    g.shot("configuration.png")
    edit(g, "buildcraftcore:display/updates/notifications")
    edit(g, "buildcraftcore:debug/loggingProfile")
    edit(g, "buildcrafttransport:general/pipes/energyLossEnabled")
    edit(g, "buildcraft:balance/machine/use_config")
    prefix = "buildcraft:balance/machine/buildcraftfactory/distiller/"
    edit(g, prefix + "battery_capacity_mj", "0")
    click(g, 570, 345)
    g.shot("invalid.png")
    assert server.read_text() == initial and g.raw("scroll-at", 320, 180, 0)["screen"] == "mod"
    edit(g, prefix + "battery_capacity_mj", "128")
    edit(g, prefix + "energy_cost_multiplier", "2")
    click(g, 570, 345)
    g.shot("confirm.png")
    click(g, 400, 211)
    state(g)
    changed = server.read_text()
    (E / "saved.properties").write_text(changed)
    assert "loggingProfile=DEBUG" in changed and "energyLossEnabled=true" in changed
    assert "battery_capacity_mj=128.0" in changed and "energy_cost_multiplier=2.0" in changed
    g.quit()
    log = E / "client.log"
    marker = "[BCCE/Config] profile=DEBUG"
    assert marker not in log.read_text()
    g.start()
    g.open_world(world)
    g.shot("no-warning.png")
    assert not g.menu_open() and release.exists()
    state(g, "DEBUG", "true", 128000000)
    pos = (3, 200, 4)
    g.raw("setblock", *pos, wp17.DISTILLER + "[facing=west]")
    g.wait(2)
    wp17.set_energy(g, pos, 128000000)
    wp17.set_tank(g, pos, "in", "oil", 8)
    g.wait(40)
    assert wp17.machine_state(g, pos)["battery"] == 64000000
    show(g, "logging")
    g.shot("logging_settings.png")
    click(g, 100, 56)
    g.raw("type", "buildcraftcore:debug/loggingProfile")
    g.wait(2)
    click(g, 610, 106)
    click(g, 570, 345)
    click(g, 400, 211)
    assert "loggingProfile=DEFAULT" in server.read_text()
    g.quit()
    part = log.read_text()
    assert marker in part
    g.start()
    g.open_world(world)
    state(g, "DEFAULT", "true", 128000000)
    g.quit()
    assert marker not in log.read_text()[len(part):]
    server.write_bytes(b"\xff\xfe=broken")
    g.start()
    g.open_world(world)
    state(g)
    g.quit()
    assert server.read_bytes() == b"\xff\xfe=broken"
    assert auto_opened


def compare(g):
    import json
    import subprocess
    failures = []
    for page in ("configuration", "update_settings", "update_warning"):
        widgets = json.loads((wp03.BASELINE.parent / page / "screen.json").read_text())["widgets"]
        controls = [(w["x"], w["y"], w["width"], w["height"]) for w in widgets if w["visible"]]
        assert len(controls) == (5 if page == "configuration" else 4)
        metrics = E / f"{page}.json"
        args = [wp03.ROOT / "tools/ui-compare", wp03.BASELINE.parent / page / "empty-window.png",
                E / f"{page}.png", E / f"{page}-compare.png", "--body", 0, 0, 640, 360,
                "--metrics", metrics, "--diff", E / f"{page}-diff.png"]
        for rect in [(0, 0, 640, 360), *controls]:
            args.extend(["--rect", *rect])
        subprocess.run(list(map(str, args)), check=True, stdout=subprocess.DEVNULL)
        full, *parts = json.loads(metrics.read_text())["rects"]
        score = sum(p["pixel_match"] * p["pixels"] for p in parts) / sum(p["pixels"] for p in parts)
        g.say(f"{page} 整窗 {full['pixel_match']:.6%} 控件 {score:.6%}")
        if score < 0.97:
            failures.append(page)
    assert not failures, failures


def perf(g):
    """相同构建、世界和默认值，首次空场与重新载入默认文件成对。"""
    import hashlib
    import json
    import re
    import statistics
    import wp21
    wp21.EVIDENCE = E
    mod = g.dir / "horizon-mods/buildcraft.hmod"
    digest = hashlib.sha256(mod.read_bytes()).hexdigest()
    server = g.dir / "config/buildcraft/server-defaults.properties"
    assert not server.exists()
    numbers = {"empty": [], "defaults": []}
    peaks = []
    reports = []
    g.say(f"同一构建 sha256={digest}")
    try:
        g.start()
        world = g.new_world("perf")
        for label in numbers:
            if label == "defaults":
                g.open_world(world)
            g.command("gamerule minecraft:spawn_mobs false")
            g.command("kill @e[type=!minecraft:player]")
            g.raw("options-set", "maxFps", "60")
            g.stand(0, 200, 0)
            g.wait(100)
            state(g, notify="true")
            saved = server.read_bytes()
            if label == "empty":
                initial = saved
            assert initial == saved
            for n in range(3):
                g.command("bc perf 200")
                g.wait(210)
                line = " ".join(g.command("bc perf"))
                reports.append(line)
                before = wp21.profile_start(g)
                g.wait(5)
                report = wp21.profile_stop(g, f"{label}-{n}.json", before)
                hook, row = wp21.slowest_hook(report)
                assert report["dropped"] == 0
                peaks.append(row["peak_ms"])
                assert "ticks=200 running=false" in line
                totals = {key: float(ms) for key, ms in re.findall(r"([\w:]+) calls=\d+ total_ms=([\d.]+)", line)}
                assert "level_tick_post" in totals
                ms = totals["level_tick_post"] / 200
                numbers[label].append(ms)
                g.say(f"{label} {n} level_tick_post={ms} ms/tick 峰值 {hook} {row['peak_ms']} ms")
        g.quit()
    finally:
        g.stop()
    assert hashlib.sha256(mod.read_bytes()).hexdigest() == digest
    pairs = [a-b for a, b in zip(numbers["defaults"], numbers["empty"])]
    delta = statistics.median(pairs)
    g.say(f"配对差中位数 {delta} ms/tick 最大回调 {max(peaks)} ms")
    record = dict(numbers, delta=delta, differences=pairs, peaks=peaks, reports=reports, sha256=digest)
    (E / "perf.json").write_text(json.dumps(record, indent=2))
    assert delta <= 0.02 and max(peaks) < 50


def main():
    global E
    parser = argparse.ArgumentParser()
    parser.add_argument("--task", required=True)
    parser.add_argument("--only", choices=["smoke", "functional", "perf", "compare"])
    args = parser.parse_args()
    root = E
    failures = []
    for run in (smoke, functional, perf, compare):
        if args.only and args.only != run.__name__:
            continue
        E = wp03.EVIDENCE = root / ("functional" if run == compare else run.__name__)
        E.mkdir(exist_ok=True, parents=True)
        if run != compare:
            (E / "client.log").write_text("")
        with (E / ("compare.log" if run == compare else "run.log")).open("w") as log:
            game = wp03.Game(args.task, log)
            # 调度器可在同一任务目录复用配置。隔离已有文件，结束后原样还原。
            files = [game.dir / "config/buildcraft" / name for name in
                     ("server-defaults.properties", "update.properties", "ignored-version.txt", "client.properties", "world.properties")]
            files.extend(game.dir / "horizon-mods/.horizon-mod-data/buildcraft" / k
                         for k in (KEY, KEY.replace("automaticcheck", "notifications")))
            backup = {}
            if run != compare:
                for p in files:
                    if p.exists():
                        backup[p] = p.read_bytes()
                        game.say(f"隔离 {p.name} {len(backup[p])} 字节")
                        p.unlink()
            try:
                run(game)
                game.say(run.__name__ + " 通过")
            except (AssertionError, OSError, ValueError, RuntimeError) as error:
                import traceback
                traceback.print_exc(file=log)
                traceback.print_exc()
                failures.append(run.__name__)
            finally:
                game.stop()
                (E / "client.pid").unlink(missing_ok=True)
                if run != compare:
                    assert "stopped its group" not in (E / "client.log").read_text(errors="replace")
                if run != compare:
                    for p in files:
                        if p in backup:
                            p.write_bytes(backup[p])
                        else:
                            p.unlink(missing_ok=True)
    assert not failures, failures


if __name__ == "__main__":
    main()
