"""只读 Anvil 区块，独立从磁盘取结构起点、噪声群系及方块，不依赖模组统计。"""

import gzip
import hashlib
import itertools
import struct
import zlib
from functools import lru_cache
from pathlib import Path


class Nbt:
    def __init__(self, data):
        self.data = memoryview(data)
        self.at = 0

    def take(self, n):
        i = self.at
        self.at += n
        return self.data[i : self.at]

    def read(self, tag):
        if tag in (1, 2, 3, 4, 5, 6):
            return struct.unpack_from("> " + "bhiqfd"[tag - 1], self.take((1, 2, 4, 8, 4, 8)[tag - 1]))[0]
        if tag == 8:
            return bytes(self.take(int.from_bytes(self.take(2), "big"))).decode(errors="replace")
        if tag == 9:
            kind = self.read(1)
            return [self.read(kind) for _ in range(self.read(3))]
        if tag == 10:
            fields = {}
            while kind := self.read(1):
                name = self.read(8)
                fields[name] = self.read(kind)
            return fields
        if tag in (7, 11, 12):
            n = self.read(3)
            if tag == 7:
                return bytes(self.take(n))
            return struct.unpack(f">{n}{'i' if tag == 11 else 'Q'}", self.take(n * (4 if tag == 11 else 8)))
        raise ValueError(tag)

    def root(self):
        assert self.read(1) == 10
        self.read(8)
        return self.read(10)


class Save:
    def __init__(self, g, name, seed=25890):
        self.zoom = int.from_bytes(hashlib.sha256(struct.pack("<q", seed)).digest()[:8], "little")
        self.region = g.dir / "saves" / name / "dimensions/minecraft/overworld/region"
        self.chunk = lru_cache(maxsize=80)(self._chunk)

    def _chunk(self, x, z):
        path = self.region / f"r.{x >> 5}.{z >> 5}.mca"
        if not path.exists():
            return None
        with path.open("rb") as f:
            f.seek(((z & 31) * 32 + (x & 31)) * 4)
            offset = int.from_bytes(f.read(3), "big") * 4096
            if not offset:
                return None
            f.seek(offset)
            length = int.from_bytes(f.read(4), "big")
            decode = {1: gzip.decompress, 2: zlib.decompress, 3: bytes}[f.read(1)[0]]
            return Nbt(decode(f.read(length - 1))).root()

    def biome(self, x, z):
        # a397cae saves the zoomed 16³ block palette, not the Java 1.21.1
        # 4³ noise palette. Find a voxel whose winning corner is our quart.
        q = (x >> 2, 63 >> 2, z >> 2)
        bx, by, bz = voxel_for_quart(self.zoom, q)
        chunk = self.chunk(bx >> 4, bz >> 4)
        section = next(s for s in chunk["sections"] if s["Y"] == by >> 4)
        data = section["biomes"]
        palette = data["palette"]
        if len(palette) == 1:
            return palette[0]
        index = (by & 15) * 256 + (bz & 15) * 16 + (bx & 15)
        bits = (len(palette) - 1).bit_length()
        width = 64 // bits
        assert len(data["data"]) == (4096 + width - 1) // width
        return palette[(data["data"][index // width] >> (index % width * bits)) & ((1 << bits) - 1)]


@lru_cache(maxsize=1024)
def jitter(seed, q):
    # horizon-world/src/worldgen/biome_chunk.rs, prepare_fiddle_seed
    mixed = seed
    values = []
    for add in (*q, *q, seed, seed):
        mixed = (mixed * (mixed * 6364136223846793005 + 1442695040888963407) + add) % (1 << 64)
        values.append((((mixed >> 24) & 1023) / 1024 - 0.5) * 0.9)
    return values[-3:]


def voxel_for_quart(seed, q):
    centre = [4 * a + 2 - 4 * offset for a, offset in zip(q, jitter(seed, q))]
    for delta in itertools.product((0, -1, 1), repeat=3):
        pos = tuple(round(v) + d for v, d in zip(centre, delta))
        corners = [((a - 2) >> 2, ((a - 2) >> 2) + 1) for a in pos]

        def distance(corner):
            return sum(((v - 2) / 4 - c + j) ** 2 for v, c, j in zip(pos, corner, jitter(seed, corner)))

        if min(itertools.product(*corners), key=distance) == q:
            return pos
    raise AssertionError(("no biome voxel for quart", q))


def census(save, lakes=False):
    expected, actual, counts = {}, {}, {}
    distribution = [0.0, 0.0, 0.0]
    special = ["minecraft:desert", "minecraft:deep_cold_ocean", "minecraft:deep_ocean"]
    with gzip.open(Path(__file__).with_name("wp18_oracle.gz"), "rt") as oracle:
        for line in oracle:
            i, j, x, z, *variants = line.split()
            i, j, x, z = map(int, (i, j, x, z))
            biome = save.biome(x, z)
            group = special.index(biome) + 1 if biome in special else 0
            surface = lakes and group != 0
            variant = variants[group * 2 + int(surface)]
            b = 0.3 * int(variant[1:]) * (3 if surface else 1)
            counts[biome, str(b)] = counts.get((biome, str(b)), 0) + 1
            large, medium, lake = 0.0004 * b, 0.001 * b, 0.02 * b * surface
            distribution[0] += large
            distribution[1] += (1 - large) * medium
            distribution[2] += (1 - large) * (1 - medium) * lake
            if variant[0] != "-":
                expected[i, j] = (variant[0], x, z, biome)
            starts = save.chunk(i, j)["structures"]["starts"]
            for key, start in starts.items():
                if not key.startswith("buildcraftenergy:oil_v1_") or start.get("id") == "INVALID":
                    continue
                pieces = start["Children"]
                kinds = [p["Kind"] for p in pieces]
                pattern = pieces[0]
                a, _, c = pattern["Start"]
                r = pattern["Size"] // 2
                assert (i, j) not in actual
                actual[i, j] = (
                    "L" if "spring" in kinds else "M" if "sphere" in kinds else "P",
                    a + r,
                    c + r,
                    biome,
                )
    observed = [sum(v[0] == kind for v in actual.values()) for kind in "LMP"]
    print("实际起点", actual, "期望起点", expected, flush=True)
    assert actual == expected and sum(counts.values()) == 4096
    return {
        "实际": observed,
        "理论": distribution,
        "偏差": [a - b for a, b in zip(observed, distribution)],
        "分组": {str(k): v for k, v in counts.items()},
        "起点": {str(k): v for k, v in actual.items()},
    }
