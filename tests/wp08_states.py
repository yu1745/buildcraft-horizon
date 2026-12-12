#!/usr/bin/env python3
"""What the pipe block's state count costs, measured in a real client.

`buildcrafttransport:pipe_holder` has `kind` (40 values) and six connection bits: 2560 states.
A pluggable on a face could be told to the host's outline and collision tables only through the
block state, and the ways to do it are built and started here, each in its own client:

  r0     R0's declaration: tables keyed by the six connection bits (64 entries each).
  bits1  one more boolean, `plug` (5120 states): tables keyed by the connection bits and it.
  bits2  `plug` and `wire` (10240 states), what the package ships: tables keyed by the eight.
         (The first run of the measurement, kept in the logs, had arms 4..12 with `wire` rather
         than 3..13: the same boxes a state, the same count, so the same cost.)
  bits6  six booleans, `att_<side>` (163840 states): tables keyed by the twelve. The engine
         refuses it: a block may have 65536 states (`BlockDefinition`), and this one crashes at
         load; the client's log lines are kept as the evidence.

Each variant is built into the game directory of task wp08states, then started `--rounds` times
after a first, cold, start (the client exports a changed package and compiles it again). Every
start reads the client's own "resources loaded in" line and its block-state count, the resident
and peak memory of the process on the title screen, and the time a new world takes to open. The
variants alternate, so a load that drifts while the measurement runs falls on all of them.

  tests/wp08_states.py [--rounds 4] [--cycles 2] [--task wp08states] [--out occupancy-states.json]
                       [--variants r0,bits1,bits2,bits6]

The block's declaration file is swapped for each build and put back at the end (it is restored
from git in any case). Evidence: evidence/wp08/occupancy-states.json and the client logs beside
it. The client is stopped by its own pid.
"""
import argparse
import json
import os
import re
import signal
import statistics
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
from hdb import ControlError, Hdb, control_socket, game_dir  # noqa: E402
from import_resources import json_bytes  # noqa: E402
import slice1_assets  # noqa: E402

EVIDENCE = ROOT / "evidence" / "wp08"
BLOCK = ROOT / "data/buildcrafttransport/horizon/block/pipe_holder.json"
DIRS = slice1_assets.DIRS
AXES = slice1_assets.AXIS
KINDS = len(slice1_assets.PIPE_KINDS)
VARIANTS = ("r0", "bits1", "bits2", "bits6")


def side_box(side, low, high, start, end):
    """`low`..`high` across, `start`..`end` deep from face `side`, in blocks: a table box."""
    lo, hi = [low / 16] * 3, [high / 16] * 3
    axis = AXES[side]
    lo[axis], hi[axis] = ((16 - end) / 16, (16 - start) / 16) if side % 2 else (start / 16, end / 16)
    return lo + hi


def boxes(joined, plug=False, wire=False):
    """The boxes of one state: `slice1_assets.pipe_part_boxes`, the rule the shipped table is made by."""
    return slice1_assets.pipe_part_boxes(joined, plug, wire)


def table(names, shape):
    """A table keyed by the connection bits and then `names`' bits, one boolean each."""
    values = {}
    for number in range(1 << (6 + len(names))):
        joined, extra = number & 63, number >> 6
        flags = [bool(number >> side & 1) for side in range(6)] + [bool(extra >> index & 1) for index in range(len(names))]
        values[",".join("true" if flag else "false" for flag in flags)] = shape(joined, *([bool(extra >> index & 1) for index in range(len(names))]))
    return {"properties": list(DIRS) + list(names), "values": values}


def envelope(joined, *occupied):
    """The 6-bit declaration's boxes: the core, the arms, and an occupied face's envelope (a
    facade's 2 px panel and, where no arm is, the 3..13 by 2..4 box the other pluggables lie in)."""
    attached = sum(int(flag) << side for side, flag in enumerate(occupied))
    out = [[0.25] * 3 + [0.75] * 3]
    for side in range(6):
        if joined >> side & 1:
            out.append(side_box(side, 4, 12, 0, 4))
    for side in range(6):
        if attached >> side & 1:
            out.append(side_box(side, 0, 16, 0, 2))
            if not joined >> side & 1:
                out.append(side_box(side, 3, 13, 2, 4))
    return out


def declaration(variant):
    """The block's declaration for `variant`, from the one the package ships
    (`slice1_assets.pipe_block`, which is `bits2`)."""
    block = slice1_assets.pipe_block()
    if variant == "bits2":
        assert table(["plug", "wire"], boxes) == slice1_assets.pipe_part_shapes(), "the shipped table is not `boxes`"
        return block, variant
    if variant == "bits6":
        names = [f"att_{name}" for name in DIRS]
        for name in ("plug", "wire"):
            del block["state_properties"][name]
            del block["default_state"][name]
        for name in names:
            block["state_properties"][name] = {"type": "boolean"}
            block["default_state"][name] = "false"
        block["shapes"] = table(names, envelope)
        block["collision_shapes"] = table(names, envelope)
        return block, "bits6"
    names = ["plug"] if variant == "bits1" else []
    for name in ("plug", "wire")[len(names):]:
        del block["state_properties"][name]
        del block["default_state"][name]
    block["shapes"] = table(names, boxes)
    block["collision_shapes"] = table(names, boxes)
    return block, variant


def states_of(block):
    count = len(slice1_assets.PIPE_KINDS)
    for name, prop in block["state_properties"].items():
        if name != "kind":
            count *= 2 if prop["type"] == "boolean" else len(prop["values"])
    return count


def check(block):
    """Every table entry is at most 16 boxes of six numbers: what the host accepts."""
    for name in ("shapes", "collision_shapes"):
        for key, value in block[name]["values"].items():
            assert 1 <= len(value) <= 16 and all(len(box) == 6 for box in value), (name, key, value)
            assert len(key.split(",")) == len(block[name]["properties"]), (name, key)


def build(task):
    """`scripts/build.sh`: the hmod's size, or the build's last lines if it failed."""
    env = dict(os.environ, CARGO_TARGET_DIR=str(ROOT / "target"), CARGO_BUILD_JOBS="6")
    done = subprocess.run([str(ROOT / "scripts" / "build.sh"), task], env=env, capture_output=True, text=True)
    hmod = game_dir(task) / "horizon-mods" / "buildcraft.hmod"
    if done.returncode:
        raise SystemExit(f"the build failed:\n{done.stdout[-2000:]}\n{done.stderr[-4000:]}")
    return hmod.stat().st_size


def memory(pid):
    """VmRSS, VmHWM and VmHWM-independent peak (KB) of the process."""
    fields = {}
    for line in Path(f"/proc/{pid}/status").read_text().splitlines():
        match = re.match(r"(VmRSS|VmHWM|VmPeak):\s+(\d+) kB", line)
        if match:
            fields[match.group(1)] = int(match.group(2))
    return fields


def load():
    return os.getloadavg()


def wait_line(path, pattern, process, timeout, started):
    while True:
        if path.exists():
            found = next((line for line in path.read_text(errors="replace").splitlines() if re.search(pattern, line)), None)
            if found:
                return found
        if process.poll() is not None:
            raise SystemExit(f"the client exited with {process.returncode}; see {path}")
        if time.monotonic() - started > timeout:
            raise SystemExit(f"no {pattern!r} within {timeout} s; see {path}")
        time.sleep(0.1)


def start(task, label):
    """The task's client, its log and its pid, as slice1.py starts it."""
    game = game_dir(task)
    hdb = Hdb(control_socket(task))
    try:
        hdb.ready(2)
    except (TimeoutError, ControlError, OSError, ValueError):
        pass
    else:
        raise SystemExit(f"a client of task {task} is already running; stop it first")
    for folder in ("control", "home", "runtime"):
        (game / folder).mkdir(parents=True, exist_ok=True)
    os.chmod(game / "control", 0o700)
    log = EVIDENCE / f"states-client-{label}.log"
    output = log.open("w")
    started = time.monotonic()
    process = subprocess.Popen([str(ROOT / "scripts" / "run.sh"), task], stdout=output, stderr=subprocess.STDOUT,
                               start_new_session=True)
    return process, output, log, hdb, started


def stop(process, output):
    if process.poll() is None:
        os.kill(process.pid, signal.SIGTERM)
        try:
            process.wait(15)
        except subprocess.TimeoutExpired:
            os.kill(process.pid, signal.SIGKILL)
            process.wait(10)
    output.close()


def one_start(task, variant, label, world, cold):
    """One start of the client: the title screen's numbers, then a new world's."""
    process, output, log, hdb, started = start(task, label)
    sample = {"variant": variant, "label": label, "cold": cold, "load": [round(value, 2) for value in load()]}
    def phases(text):
        for phase in re.findall(r"^(load [\w ]+): ([\d.]+)s", text, re.M):
            sample.setdefault("phases_s", {})[phase[0]] = float(phase[1])

    try:
        # A declaration the engine refuses ends the client before it answers: its log lines are
        # what there is to keep.
        while True:
            try:
                hdb.request("hello", timeout=1)
                break
            except (ControlError, OSError, ValueError):
                pass
            text = log.read_text(errors="replace") if log.exists() else ""
            found = re.search(r"Horizon: (block \S+: TooManyStates|crash report saved \S+)", text)
            if found or process.poll() is not None or time.monotonic() - started > 420:
                sample["refused"] = found.group(1) if found else f"the client went ({process.poll()}) or never answered"
                sample["title_wall_s"] = round(time.monotonic() - started, 2)
                phases(text)
                sample["log"] = [line for line in text.splitlines() if "Horizon:" in line or line.startswith("load ")]
                return sample
            time.sleep(0.2)
        line = wait_line(log, r"resources loaded in", process, 400, started)
        sample["title_wall_s"] = round(time.monotonic() - started, 2)
        match = re.search(r"resources loaded in ([\d.]+)s; (\d+) block states", line)
        sample["resources_s"] = float(match.group(1))
        sample["block_states"] = int(match.group(2))
        phases(log.read_text(errors="replace"))
        time.sleep(3)
        sample["title_kb"] = memory(process.pid)
        cache = [line for line in log.read_text(errors="replace").splitlines() if "content from" in line]
        if cache:
            folder = Path(cache[0].split(" in ").pop().strip())
            sample["mod_content_bytes"] = int(subprocess.check_output(["du", "-sb", str(folder)], text=True).split()[0])
        sample["cache_bytes"] = int(subprocess.check_output(["du", "-sb", str(game_dir(task) / ".horizon-cache")], text=True).split()[0])
        # A new world: the integrated server loads the same content on its side.
        opened = time.monotonic()
        hdb.request(f"open {world} 0 creative", timeout=120)
        hdb.loaded(400)
        sample["world_open_s"] = round(time.monotonic() - opened, 2)
        time.sleep(3)
        sample["world_kb"] = memory(process.pid)
        sample["memory"] = hdb.request("memory", timeout=60)
        # Back to the title screen, the world saved, then the world is deleted.
        hdb.request("pause", timeout=60)
        hdb.request("click-button Save and Quit to Title", timeout=120)
        for _ in range(60):
            if not (hdb.request("status", timeout=30).get("server") or {}).get("loaded", False):
                break
            time.sleep(1)
        time.sleep(1)
        hdb.request(f"world-delete {world} --confirm", timeout=120)
    finally:
        try:
            hdb.request("quit", timeout=30)
        except (ControlError, OSError, ValueError):
            pass
        stop(process, output)
    return sample


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--task", default="wp08states", help="its own game directory, socket and build")
    parser.add_argument("--rounds", type=int, default=4, help="warm starts a variant gets in each cycle")
    parser.add_argument("--cycles", type=int, default=2, help="how often every variant is built again")
    parser.add_argument("--variants", default=",".join(VARIANTS))
    parser.add_argument("--out", default="occupancy-states.json", help="the evidence file, under evidence/wp08")
    args = parser.parse_args()
    variants = args.variants.split(",")
    unknown = [variant for variant in variants if variant not in VARIANTS]
    if unknown:
        parser.error(f"unknown variant(s) {', '.join(unknown)}; known: {', '.join(VARIANTS)}")
    EVIDENCE.mkdir(parents=True, exist_ok=True)
    original = BLOCK.read_bytes()
    # A terminated run leaves the declaration as it found it: without this a SIGTERM skips `finally`.
    for number in (signal.SIGTERM, signal.SIGINT, signal.SIGHUP):
        signal.signal(number, lambda signum, frame: sys.exit(128 + signum))
    record = {"task": args.task, "rounds": args.rounds, "cycles": args.cycles, "variants": {}, "samples": []}
    try:
        for cycle in range(args.cycles):
            for variant in variants:
                block, _ = declaration(variant)
                content = json_bytes(block)
                check(block)
                try:
                    BLOCK.write_bytes(content)
                    built = {"block_json_bytes": len(content), "hmod_bytes": build(args.task), "states": states_of(block)}
                finally:
                    BLOCK.write_bytes(original)
                for name in ("shapes", "collision_shapes"):
                    built[f"{name}_entries"] = len(block[name]["values"])
                built["shapes_json_bytes"] = len(json.dumps(block["shapes"], separators=(",", ":")))
                built["collision_json_bytes"] = len(json.dumps(block["collision_shapes"], separators=(",", ":")))
                built["widest_shape"] = max(len(value) for value in block["shapes"]["values"].values())
                print(f"cycle {cycle} {variant}: {built}", flush=True)
                record["variants"][variant] = built
                for index in range(args.rounds + 1):
                    label = f"{variant}-{cycle}-{index}"
                    sample = one_start(args.task, variant, label, f"Wp08states-{variant}", cold=index == 0)
                    record["samples"].append(sample)
                    if "refused" in sample:
                        print(f"  {label}: REFUSED, {sample['refused']}, after {sample['title_wall_s']} s, "
                              f"{sample.get('phases_s')}", flush=True)
                    else:
                        print(f"  {label}: resources {sample['resources_s']} s, {sample['block_states']} states, "
                              f"rss {sample['title_kb'].get('VmRSS', 0) // 1024} MiB, world {sample['world_open_s']} s, "
                              f"load {sample['load'][0]}", flush=True)
    finally:
        BLOCK.write_bytes(original)
        # An interrupted run leaves what it measured; a complete one overwrites this with its summary.
        (EVIDENCE / args.out).write_text(json.dumps(record, ensure_ascii=False, indent=2) + "\n")
    summary = {}
    for variant in variants:
        mine = [sample for sample in record["samples"] if sample["variant"] == variant]
        cold = [sample for sample in mine if sample["cold"]]
        warm = [sample for sample in mine if not sample["cold"] and "refused" not in sample]
        rows = lambda key, group: [sample[key] for sample in group]  # noqa: E731
        rss = lambda key, group: [sample["title_kb"][key] / 1024 for sample in group]  # noqa: E731
        refused = [sample for sample in mine if "refused" in sample]
        summary[variant] = {**record["variants"][variant],
                            "block_states_total": sorted(set(sample["block_states"] for sample in mine if "block_states" in sample)),
                            "cold": len(cold), "warm": len(warm)}
        if refused:
            summary[variant]["refused"] = [
                {"why": sample["refused"], "title_wall_s": sample["title_wall_s"], "phases_s": sample.get("phases_s")}
                for sample in refused]
        if not warm:
            continue
        summary[variant].update({
            "title_resources_s": {"cold": [sample["resources_s"] for sample in cold],
                                  "warm_min": min(rows("resources_s", warm)), "warm_median": statistics.median(rows("resources_s", warm)),
                                  "warm_all": rows("resources_s", warm)},
            "title_wall_s": {"warm_min": min(rows("title_wall_s", warm)), "warm_median": statistics.median(rows("title_wall_s", warm))},
            "title_rss_mib": {"warm_min": min(rss("VmRSS", warm)), "warm_median": statistics.median(rss("VmRSS", warm))},
            "title_peak_mib": {"warm_min": min(rss("VmHWM", warm)), "warm_median": statistics.median(rss("VmHWM", warm))},
            "world_open_s": {"warm_min": min(rows("world_open_s", warm)), "warm_median": statistics.median(rows("world_open_s", warm))},
            "world_rss_mib": {"warm_median": statistics.median(rss("VmRSS", [dict(sample, title_kb=sample["world_kb"]) for sample in warm]))},
            "mod_content_mib": statistics.median([sample["mod_content_bytes"] / 2**20 for sample in mine]),
            "cache_mib": statistics.median([sample["cache_bytes"] / 2**20 for sample in mine]),
            "load": [round(statistics.mean(sample["load"][index] for sample in warm), 1) for index in range(3)],
        })
    (EVIDENCE / args.out).write_text(json.dumps({**record, "summary": summary}, ensure_ascii=False, indent=2) + "\n")
    print(json.dumps(summary, ensure_ascii=False, indent=2))
    return 0


if __name__ == "__main__":
    sys.exit(main())
