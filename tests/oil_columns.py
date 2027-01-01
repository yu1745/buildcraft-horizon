"""Visit fresh terrain at Java candidate coordinates and compare the source columns.

The table contains the union of Java's possible standard / excessive candidates
for chunk origins [-32,31]². Rows include misses. Never write into those columns.
"""
import argparse
import json
import os
from pathlib import Path
import wp05
import wp18
from wp18_save import Save


def sample(g, out):
    groups = {}
    for line in Path(__file__).with_name("wp18-java-columns.txt").read_text().splitlines():
        seed, x, z, biome, count, bottom, top = line.split()
        groups.setdefault(int(seed), []).append((int(x),int(z),biome,int(count),bottom,top))
    results = []
    for seed, rows in groups.items():
        name = f"Columns-{seed}-{os.getpid()}"
        g.world(name, seed)
        g.command("gamemode spectator")
        observed = []
        for x,z,biome,count,bottom,top in rows:
            g.visit(x,z)
            column = g.scan(x,-64,z,x,180,z)
            assert (x,-64,z) in column, (seed,x,z,"unloaded")
            sources = sorted(y for (_,y,_),b in column.items() if b == wp18.SPOUT_SOURCE)
            assert wp18.SOURCE not in column.values(), (x,z)
            observed.append(dict(seed=seed,x=x,z=z,java=[biome,count,bottom,top],
                                 horizon=[None,len(sources),str(min(sources,default=None)),
                                          str(max(sources,default=None))],sources=sources))
            g.say(str(observed[-1])[:165])
            if sources:
                wp18.picture(g, f"{seed}-{x}-{z}", x,z,max(sources)-16)
        g.raw("save")
        g.title()
        save = Save(g, name, seed)
        for row in observed:
            row["horizon"][0] = save.biome(row["x"],row["z"])
        results.extend(observed)
        (out/"columns.json").write_text(json.dumps(results,indent=2))
    assert len(results) == 27 and all(bool(r["java"][1]) == bool(r["sources"]) for r in results), "oil occurrence mismatch, see columns.json"
    differences = [r for r in results if r["java"] != r["horizon"]]
    g.say(f"Compared {len(results)} columns, {len(differences)} differences including biome/terrain")
    for row in differences:
        g.say(str(row)[:165])


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--task",required=True)
    opt = parser.parse_args()
    out = wp18.OUT = wp05.EVIDENCE = wp05.ROOT / "evidence" / f"columns-{os.getpid()}"
    out.mkdir(parents=True)
    with (out/"commands.log").open("w") as log:
        game = wp18.Game(opt.task,log)
        try:
            game.start()
            sample(game,out)
        finally:
            game.quit()
            game.stop()
