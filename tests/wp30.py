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


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--task", required=True)
    parser.add_argument("--only", default="smoke")
    args = parser.parse_args()
    E.mkdir(exist_ok=True, parents=True)
    (E / "client.log").write_text("")
    with (E / "run.log").open("w") as log:
        game = wp03.Game(args.task, log)
        try:
            smoke(game)
        finally:
            game.stop()
            (E / "client.pid").unlink(missing_ok=True)
            assert "stopped its group" not in (E / "client.log").read_text(errors="replace")
    print("设置持久化通过")


if __name__ == "__main__":
    main()
