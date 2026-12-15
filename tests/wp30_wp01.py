"""在相同条件下复查 WP01 的两个失败项。原用例布置、输入与断言均保留。"""
from pathlib import Path
import json
import shutil
import sys
import wp01


class Observe(wp01.Game):
    first_mine = True

    def raw(self, *words, timeout=90):
        if self.first_mine and words == ("mouse", "left", "down"):
            self.first_mine = False
            state = super().raw("state")
            target = state["looking_at"]["block"]
            self.say(json.dumps({"hand": state["held"], "target": target}, ensure_ascii=False))
            assert state["held"]["item"] == "buildcraftcore:wrench"
            assert target["pos"] == [0, wp01.TOP, 0] and target["block"] == "buildcraftcore:engine"
        return super().raw(*words, timeout=timeout)

    def mine(self, gone, rounds=8, ticks=8):
        result = super().mine(gone, rounds, ticks)
        if not result:
            self.raw("state")
            self.shot("mine-failed.png")
        return result


def main():
    task = sys.argv[sys.argv.index("--task") + 1]
    root = Path(__file__).resolve().parents[1]
    wp01.BCCE_SOURCE = root / ".build-wp30-ref"
    assert (wp01.BCCE_SOURCE / "assets/buildcraftcore").is_dir()
    wp01.Game = Observe
    sys.argv = [sys.argv[0], "--task", task, "--only", "wrench,pictures"]
    mod = wp01.game_dir(task) / "horizon-mods/buildcraft.hmod"
    original = mod.read_bytes()
    failed = []
    try:
        for name, data in [("wp30", original), ("ab5f66b", (root / "wp30-base.hmod").read_bytes())]:
            wp01.EVIDENCE = root / "evidence/wp30/regression" / ("wp01-" + name)
            wp01.EVIDENCE.mkdir(exist_ok=True, parents=True)
            log = wp01.EVIDENCE / "client.log"
            log.write_text("")
            mod.write_bytes(data)
            shutil.rmtree(wp01.game_dir(task) / ".horizon-cache", ignore_errors=True)
            print(name, flush=True)
            if wp01.main():
                failed.append(name)
            (wp01.EVIDENCE / "client.pid").unlink(missing_ok=True)
            assert "stopped its group" not in log.read_text(errors="replace")
    finally:
        mod.write_bytes(original)
        shutil.rmtree(wp01.game_dir(task) / ".horizon-cache", ignore_errors=True)
    assert not failed, failed


if __name__ == "__main__":
    main()
