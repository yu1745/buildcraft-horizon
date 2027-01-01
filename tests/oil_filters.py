"""Fresh-world oil blacklist/whitelist and profile checks. Requires a private task."""
import argparse
import os
from pathlib import Path
import wp05
import wp18
from hdb import game_dir, control_socket


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--task", required=True)
    opt = parser.parse_args()
    if control_socket(opt.task).exists():
        raise SystemExit("Task socket already exists")
    path = game_dir(opt.task) / "config/buildcraft/server-defaults.properties"
    path.parent.mkdir(parents=True, exist_ok=True)
    before = path.read_bytes() if path.exists() else None
    out = wp18.OUT = wp05.EVIDENCE = wp05.ROOT / "evidence" / f"oil-filter-{os.getpid()}"
    out.mkdir(parents=True)
    cases = [
        ("allowed", {"dimensionWhitelist":"overworld","biomeWhitelist":"desert, bad id"}, True),
        ("blocked", {"biomeWhitelist":"desert","biomeBlacklist":"minecraft:desert"}, False),
        ("dimension", {"dimensionWhitelist":"overworld","dimensionBlacklist":"overworld"}, False),
        ("other", {"dimensionWhitelist":"the_end"}, False),
        ("other_biome", {"biomeWhitelist":"plains"}, False),
        ("disabled", {"generationProfile":"CUSTOM","customGenerationRate":"0"}, False),
        ("short", {"spouts/large_min_height":"4","spouts/large_max_height":"4"}, True),
    ]
    try:
        for label, config, allowed in cases:
            path.write_text("".join(f"buildcraftenergy:worldgen/oil/{k}={v}\n" for k,v in config.items()))
            with (out / f"{label}.log").open("w") as log:
                game = wp18.Game(opt.task, log)
                try:
                    game.start()
                    game.world(f"Filter-{label}-{os.getpid()}")
                    game.visit(wp18.X,wp18.Z)
                    blocks = game.scan(wp18.X,-64,wp18.Z,wp18.X,180,wp18.Z)
                    oil = [y for (_,y,_),b in blocks.items() if b == wp18.SPOUT_SOURCE]
                    game.say(f"{label} config={config} count={len(oil)} top={max(oil, default=None)}")
                    assert bool(oil) == allowed and wp18.SOURCE not in blocks.values()
                    if label == "allowed":
                        default_top = max(oil)
                    if label == "short":
                        assert max(oil) == default_top - 2 * (16 - 4)
                finally:
                    game.quit()
                    game.stop()
    finally:
        if before is None:
            path.unlink(missing_ok=True)
        else:
            path.write_bytes(before)


if __name__ == "__main__":
    main()
