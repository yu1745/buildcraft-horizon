#!/usr/bin/env python3
"""BCCE 的注册表对账：列出它 1.21.1-neoforge 目标的全部方块、物品、创造栏、配方、战利品表和标签，
标出每个归哪个工作包、本移植现在有没有，写成 docs/wp01-registry.md（和同名的 .json）。

  python3 -B tools/registry_audit.py            # 重新生成两份文件
  python3 -B tools/registry_audit.py --check    # 只核对：生成结果与已提交的不同时退出码为 1

来源只有三处，都可以重新读一遍：
 - BCCE 的有效源码树（tools/bcce_source.py 物化的 1.21.1-neoforge，.build-bcce-src/）。注册项用正则从
   Java 里取：`BCDeferredRegister.create(注册表, 命名空间)` 说一个登记簿是什么，`X.register("名字"` 是一项。
   循环生成的几组（按枚举的画刷和管线、油的三种温度、按定义取名的管道）照各自的源码展开。
 - 同一棵树的 `data/`：配方、战利品表、标签都是数据文件。
 - 本移植的 `data/`、`assets/`：现在有什么。

创造栏不是逐条抄的：`lib/CreativeTabManager` 的算法在这里重跑一遍（各模块提供者的条目和顺序取自它们的
 `getCreativeTabItems` 一类方法，按 `createItemOrders` 的下标做稳定排序，再把 volume_box 挪到 filler_planner
 之后），得到 BCCE 实际显示的顺序。条目多的变体物品（门、透镜、伪装、机器人、板）只列物品和变体数。

归哪个工作包：下面的 `OWNER` 规则，依据是 docs/work-packages.md 各行的「上游边界」。
"""
import argparse
from collections import OrderedDict, defaultdict
import json
import os
from pathlib import Path
import re
import sys

sys.dont_write_bytecode = True
ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
import bcce_source  # noqa: E402
from import_resources import TAG_ALIASES  # noqa: E402

DOC = Path("docs/wp01-registry.md")
DATA = Path("docs/wp01-registry.json")
# 原版物品表（Horizon 自带资源的导出），只用来判断配方里的原版原料在不在；没有它时原版物品一律当作在。
VANILLA_ITEMS = Path(os.environ.get("BC_HORIZON_HOME", Path.home() / "Desktop/mc/horizon")) / "resources/items.json"
VANILLA_TAGS = Path(os.environ.get("BC_HORIZON_HOME", Path.home() / "Desktop/mc/horizon")) / "resources/data"

DYES = ("white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray", "light_gray", "cyan",
        "purple", "blue", "brown", "green", "red", "black")
HEATS = ("cool", "hot", "searing")
OILS = ("oil", "oil_residue", "oil_heavy", "oil_dense", "oil_distilled", "fuel_dense", "fuel_mixed_heavy",
        "fuel_light", "fuel_mixed_light", "fuel_gaseous")

MODID = re.compile(r'(?:public\s+)?static\s+final\s+String\s+MODID\s*=\s*"([^"]+)"')
CREATE = re.compile(r'(?:BC)?DeferredRegister<[^;=]*?>\s+(\w+)\s*=\s*(?:BC)?DeferredRegister\.create\(\s*([^,]+?)\s*,\s*("[^"]*"|[\w.]+)\s*\)', re.S)
ENTRY = re.compile(r'([\w.]+)\.register\(\s*"([^"]+)"', re.S)
# 登记簿的注册表不是字面量的，只有流体类型这一个（NeoForge 自己的注册表）。
REGISTRY_EXPRESSIONS = {"NeoForgeRegistries.Keys.FLUID_TYPES": "neoforge:fluid_type"}


def strip_comments(text):
    text = re.sub(r"/\*.*?\*/", "", text, flags=re.S)
    return re.sub(r"//[^\n]*", "", text)


class Source:
    """BCCE 的有效源码树：Java 文件去掉注释后的正文，按包路径索引。"""

    def __init__(self):
        self.root = Path(bcce_source.ensure())
        self.java_root = self.root / "src/main/java/buildcraft"
        self.text = {path.relative_to(self.java_root).with_suffix("").as_posix(): strip_comments(path.read_text())
                     for path in sorted(self.java_root.rglob("*.java"))}
        self.res = self.root / "src/main/resources"

    def body(self, relative, signature):
        """`relative` 里 `signature` 起头的方法体（到配对的右花括号）。"""
        text = self.text[relative]
        start = text.index(signature)
        return text[start:text.index("\n    }\n", start)]


def parse_registries(source):
    """每个登记簿的每一项：`registries[注册表][命名空间] = [路径, …]`，按源码里出现的先后。"""
    modids, registers, unknown = {}, {}, []
    for name, text in source.text.items():
        if found := MODID.search(text):
            modids[name.rsplit("/", 1)[-1]] = found.group(1)
        for match in CREATE.finditer(text):
            registers[(name.rsplit("/", 1)[-1], match.group(1))] = (match.group(2), match.group(3))

    registries = defaultdict(lambda: defaultdict(list))
    for name, text in source.text.items():
        for match in ENTRY.finditer(text):
            parts = match.group(1).split(".")
            key = (name.rsplit("/", 1)[-1], parts[0]) if len(parts) == 1 else tuple(parts[-2:])
            if key not in registers:
                unknown.append(f"{name}: {match.group(0)}")
                continue
            registry, expression = registers[key]
            registry = (registry.strip('"') if registry.startswith('"') else
                        REGISTRY_EXPRESSIONS.get(registry, "neoforge:" + registry.rsplit(".", 1)[-1].lower()))
            registries[registry][namespace_of(key[0], expression, modids)].append(match.group(2))
    return registries, unknown


def namespace_of(owner, expression, modids):
    """登记簿的命名空间：字面量，或 `类名.MODID`（同文件的类可以省略）。"""
    if expression.startswith('"'):
        return expression.strip('"')
    parts = expression.split(".")
    return modids[owner if len(parts) == 1 else parts[-2]]


def enum_constants(source, relative):
    """一个枚举的常量名（小写）：枚举头一段（到第一个分号）。"""
    text = source.text[relative]
    head = text[text.index("public enum"):]
    head = head[:head.index(";")]
    return [name.lower() for name in re.findall(r"^\s*([A-Z_0-9]+)\s*(?:\(|,|$)", head, re.M)]


def expand(source):
    """循环注册的几组，照源码展开；返回 {注册表: {命名空间: [路径, …]}}，顺序与注册顺序一致。"""
    extra = defaultdict(lambda: defaultdict(list))
    chipsets = enum_constants(source, "lib/internal/enums/EnumRedstoneChipset")
    assert chipsets == ["red", "iron", "gold", "quartz", "diamond"], chipsets
    # `ItemByEnum.creatItems(…, 前缀, ITEMS)`：按枚举的顺序登记 `前缀/常量名`。
    by_enum = {"core/BCCoreItems": "paintbrush", "transport/BCTransportItems": "wire",
               "silicon/BCSiliconItems": "redstone_chipset"}
    for file, prefix in by_enum.items():
        calls = re.findall(r'ItemByEnum\.creatItems\([^;]*?"(\w+)"\s*,\s*ITEMS\)', source.text[file])
        assert calls == [prefix], (file, calls)
    for dye in DYES:
        extra["minecraft:item"]["buildcraftcore"].append(f"paintbrush/{dye}")
        extra["minecraft:item"]["buildcrafttransport"].append(f"wire/{dye}")
    for chipset in chipsets:
        extra["minecraft:item"]["buildcraftsilicon"].append(f"redstone_chipset/{chipset}")
    # 管道：`BCTransportItems` 的静态块按 `makePipeItem(字段)` 的顺序登记，名字是定义的路径。
    pipes = source.body("transport/BCTransportItems", "static {")
    definition = dict(pipe_fields(source))
    for field in re.findall(r"makePipeItem\(BCTransportPipes\.(\w+)\)", pipes):
        extra["minecraft:item"]["buildcrafttransport"].append(definition[field])
    # 油与燃料：`BCEnergyFluids.defineFluid`，十种 × 三种温度，每种一个液体方块、一个桶、两份流体。
    fluids = source.text["energy/BCEnergyFluids"]
    names = re.search(r'String\[\] NAME = \{(.*?)\}', fluids, re.S).group(1)
    oils = re.findall(r'"(\w+)"', names)
    heats = re.findall(r'"(\w+)"', re.search(r'String\[\] HEAT_NAMES = \{(.*?)\}', fluids, re.S).group(1))
    assert (oils, heats) == (list(OILS), list(HEATS)), (oils, heats)
    for oil in oils:
        for heat in heats:
            full = oil if heat == "cool" else f"{oil}_heat_{HEATS.index(heat)}"
            extra["minecraft:fluid_type"]["buildcraftenergy"].append(full)
            extra["minecraft:item"]["buildcraftenergy"].append(f"{oil}/{heat}_bucket")
            extra["minecraft:block"]["buildcraftenergy"].append(full)
            extra["minecraft:fluid"]["buildcraftenergy"] += [full, full + "_flowing"]
    extra["minecraft:block"]["buildcraftenergy"].append("spout_oil")
    extra["minecraft:fluid"]["buildcraftenergy"] += ["spout_oil", "spout_oil_flowing"]
    return extra


def pipe_fields(source):
    """`BCTransportPipes.preInit` 登记的管型：(字段名, 路径)，按 `define()` 的先后。"""
    return re.findall(r'(\w+) = builder\.idTex(?:Prefix)?\("(\w+)"\)', source.text["transport/BCTransportPipes"])


# 归属：(注册表, 下匹配的 id) → (工作包, 说明)。自上而下，第一条命中的算数。
OWNER = [
    (("item", "buildcraftlib:guide"), "29", "指南书"),
    (("item", "buildcraftcore:wrench"), "01", "扳手"),
    (("item", "buildcraftcore:gears/*"), "01", "齿轮"),
    (("item", "buildcraftcore:paintbrush/*"), "01", "画刷"),
    (("item", "buildcraftcore:map_location"), "01", "地图位置（区域的读写归 28，路径/区域提供者归 19）"),
    (("item", "buildcraftcore:fragile_fluid_shard"), "01", "易碎流体容器（流体内容归 05）"),
    (("item", "buildcraftcore:redstone_control_module"), "01/04", "物品归 01，装卸行为归 04"),
    (("item", "buildcraftcore:marker_connector"), "19", ""),
    (("item", "buildcraftcore:volume_box"), "19", ""),
    (("item", "buildcraftcore:marker_path"), "19", ""),
    (("item", "buildcraftcore:marker_volume"), "19", ""),
    (("item", "buildcraftcore:list"), "28", "列表"),
    (("item", "buildcraftcore:spring_*"), "18", "油泉/水泉"),
    (("item", "buildcraftcore:engine_*"), "R0/07", "物品与方块已在 R0，行为归 07"),
    (("item", "buildcraftenergy:engine_*"), "R0/07", "物品与方块已在 R0，行为归 07"),
    (("item", "buildcraftenergy:mj_dynamo"), "06", ""),
    (("item", "buildcraftenergy:*_bucket"), "05/18", "`declare_world_fluid` 的桶；油归 18"),
    (("item", "buildcraftfactory:water_gel"), "18", "`BlockWaterGel` 归 18"),
    (("item", "buildcraftfactory:gel"), "18", "水凝胶的产物"),
    (("item", "buildcraftfactory:pump"), "15", ""),
    (("item", "buildcraftfactory:tank"), "14", ""),
    (("item", "buildcraftfactory:chute"), "16", ""),
    (("item", "buildcraftfactory:flood_gate"), "15", ""),
    (("item", "buildcraftfactory:mining_well"), "15", ""),
    (("item", "buildcraftfactory:distiller"), "17", ""),
    (("item", "buildcraftfactory:heat_exchange"), "17", ""),
    (("item", "buildcraftfactory:autoworkbench_item"), "16", ""),
    (("item", "buildcrafttransport:waterproof"), "10", "流体管的防水剂"),
    (("item", "buildcrafttransport:*_fluid"), "10", ""),
    (("item", "buildcrafttransport:*_power"), "11", ""),
    (("item", "buildcrafttransport:*_fe"), "11", "FE 管"),
    (("item", "buildcrafttransport:structure"), "09", ""),
    (("item", "buildcrafttransport:*_item"), "09", ""),
    (("item", "buildcrafttransport:filtered_buffer"), "09", ""),
    (("item", "buildcrafttransport:plug_blocker"), "08", ""),
    (("item", "buildcrafttransport:plug_power_adaptor"), "13", ""),
    (("item", "buildcrafttransport:wire/*"), "08", ""),
    (("item", "buildcraftcompat:pipe_item_propolis"), "31", ""),
    (("item", "buildcraftbuilders:marker_construction"), "22", ""),
    (("item", "buildcraftbuilders:blueprint"), "20", ""),
    (("item", "buildcraftbuilders:template"), "20", ""),
    (("item", "buildcraftbuilders:schematic_single"), "20", ""),
    (("item", "buildcraftbuilders:architect"), "20", ""),
    (("item", "buildcraftbuilders:library"), "20", ""),
    (("item", "buildcraftbuilders:builder"), "21", ""),
    (("item", "buildcraftbuilders:filler_planner"), "23", ""),
    (("item", "buildcraftbuilders:filler"), "23", ""),
    (("item", "buildcraftbuilders:replacer"), "23", ""),
    (("item", "buildcraftbuilders:frame"), "22", ""),
    (("item", "buildcraftbuilders:quarry"), "22", ""),
    (("item", "buildcraftsilicon:laser"), "24", ""),
    (("item", "buildcraftsilicon:assembly_table"), "24", ""),
    (("item", "buildcraftsilicon:charging_table"), "25", ""),
    (("item", "buildcraftsilicon:integration_table"), "25", ""),
    (("item", "buildcraftsilicon:advanced_crafting_table"), "25", ""),
    (("item", "buildcraftsilicon:programming_table"), "25", ""),
    (("item", "buildcraftsilicon:redstone_chipset/*"), "12/24", "物品归 12，组装配方归 24"),
    (("item", "buildcraftsilicon:redstone_crystal"), "24", ""),
    (("item", "buildcraftsilicon:gate_copier"), "12", ""),
    (("item", "buildcraftsilicon:plug/gate"), "12", ""),
    (("item", "buildcraftsilicon:plug/*"), "13", ""),
    (("item", "buildcraftrobotics:robot"), "26", ""),
    (("item", "buildcraftrobotics:robot_station"), "26", ""),
    (("item", "buildcraftrobotics:redstone_board"), "27", ""),
    (("item", "buildcraftrobotics:zone_planner"), "28", ""),
    (("item", "buildcraftrobotics:requester"), "28", ""),
    (("item", "buildcraftrobotics:controller"), "27", ""),
    (("item", "buildcraftrobotics:robot_processor"), "27", ""),
    (("item", "buildcraftrobotics:hard_disk"), "27", ""),
    (("block", "buildcraftcore:engine"), "R0/07", "方块已在 R0，行为归 07"),
    (("block", "buildcraftcore:spring"), "18", ""),
    (("block", "buildcraftcore:marker_*"), "19", ""),
    (("block", "buildcraftenergy:mj_dynamo"), "06", ""),
    (("block", "buildcraftenergy:*"), "05/18", "液体方块"),
    (("block", "buildcraftfactory:water_gel"), "18", ""),
    (("block", "buildcraftfactory:pump"), "15", ""),
    (("block", "buildcraftfactory:tank"), "14", ""),
    (("block", "buildcraftfactory:chute"), "16", ""),
    (("block", "buildcraftfactory:flood_gate"), "15", ""),
    (("block", "buildcraftfactory:tube"), "15", ""),
    (("block", "buildcraftfactory:mining_well"), "15", ""),
    (("block", "buildcraftfactory:distiller"), "17", ""),
    (("block", "buildcraftfactory:heat_exchange"), "17", ""),
    (("block", "buildcraftfactory:autoworkbench_item"), "16", ""),
    (("block", "buildcrafttransport:pipe_holder"), "R0", ""),
    (("block", "buildcrafttransport:filtered_buffer"), "09", ""),
    (("block", "buildcraftbuilders:marker_construction"), "22", ""),
    (("block", "buildcraftbuilders:architect"), "20", ""),
    (("block", "buildcraftbuilders:library"), "20", ""),
    (("block", "buildcraftbuilders:builder"), "21", ""),
    (("block", "buildcraftbuilders:filler"), "23", ""),
    (("block", "buildcraftbuilders:replacer"), "23", ""),
    (("block", "buildcraftbuilders:frame"), "22", ""),
    (("block", "buildcraftbuilders:quarry*"), "22", ""),
    (("block", "buildcraftsilicon:laser"), "24", ""),
    (("block", "buildcraftsilicon:assembly_table"), "24", ""),
    (("block", "buildcraftsilicon:charging_table"), "25", ""),
    (("block", "buildcraftsilicon:integration_table"), "25", ""),
    (("block", "buildcraftsilicon:advanced_crafting_table"), "25", ""),
    (("block", "buildcraftsilicon:programming_table"), "25", ""),
    (("block", "buildcraftrobotics:zone_planner"), "28", ""),
    (("block", "buildcraftrobotics:requester"), "28", ""),
    (("block", "buildcraftrobotics:robot_processor"), "27", ""),
]
# 方块实体类型和菜单：按名字里所属模块的机器归包。
DERIVED = {
    "buildcraftcore": {"engine": "R0/07", "spring": "18", "marker": "19", "list": "28"},
    "buildcraftenergy": {"engine": "R0/07", "mj_dynamo": "06", "spring": "18"},
    "buildcraftfactory": {"autoworkbench": "16", "chute": "16", "tank": "14", "pump": "15", "flood_gate": "15",
                          "mining_well": "15", "distiller": "17", "heat_exchange": "17"},
    "buildcrafttransport": {"filtered_buffer": "09", "pipe": "R0/09"},
    "buildcraftbuilders": {"marker_construction": "22", "filler_planner": "23", "architect": "20", "library": "20",
                           "builder": "21", "filler": "23", "replacer": "23", "quarry": "22"},
    "buildcraftsilicon": {"assembly_table": "24", "charging_table": "25", "integration_table": "25",
                          "advanced_crafting_table": "25", "programming_table": "25", "laser": "24", "gate": "12"},
    "buildcraftrobotics": {"zone_planner": "28", "requester": "28", "robot_processor": "27", "robot": "26"},
    "buildcraftcompat": {"propolis": "31"},
}
# 结果是原版物品的配方，归属按机器定。
RECIPE_OWNER = {"buildcraftfactory:water_gel_to_bucket": "18"}


def owner_of(registry, ident):
    for (kind, pattern), package, note in OWNER:
        if kind == registry and re.fullmatch(re.escape(pattern).replace(r"\*", ".*"), ident):
            return package, note
    if registry in ("block_entity_type", "menu"):
        namespace, name = ident.split(":")
        name = name.replace("entity_", "").replace("menu.", "").removesuffix("_menu")
        for part, package in DERIVED.get(namespace, {}).items():
            if part in name:
                return package, ""
    namespace, _, name = ident.partition(":")
    if registry == "creative_mode_tab":
        return {"main": "R0+各包", "fluid": "05/18", "pipes": "09/10/11", "plugs": "08/12/13", "boards": "26/27",
                "facades": "13"}[name], "内容随各包"
    if registry in ("fluid", "fluid_type"):
        return "05/18", ""
    if registry == "entity_type":
        return "26", ""
    if registry in ("recipe_serializer", "recipe_type"):
        return MACHINE_SERIALIZERS.get(ident, "?"), ""
    if registry.startswith(("worldgen", "neoforge:biome")):
        return "18", ""
    return "?", ""


def creative_tabs(source):
    """BCCE 的六个创造栏：图标和最终的条目顺序（`CreativeTabManager.accept` 的算法）。"""
    orders = {}
    text = source.text["lib/CreativeTabManager"]
    for match in re.finditer(r'addOrder\(orders, "([\w.]+)",(.*?)\);', text, re.S):
        orders[match.group(1)] = re.findall(r'"([^"]+)"', match.group(2))
    assert set(orders) == {"buildcraft.main", "buildcraft.pipes", "buildcraft.plugs", "buildcraft.facades"}, set(orders)
    c = "buildcraftcore"
    # 各模块的提供者，按它们在构造函数里登记的先后；每个都对着源码里的方法核对了条目。
    core = source.body("core/BCCoreItems", "public static List<ItemStack> getCreativeTabItems")
    core_items = ["buildcraftlib:guide"] + [f"{c}:{name}" for name in (
        "marker_volume", "marker_path", "volume_box", "engine_redstone", "engine_creative", "wrench",
        "redstone_control_module", "gears/gear_wood", "gears/gear_stone", "gears/gear_iron", "gears/gear_gold",
        "gears/gear_diamond", "paintbrush/clean")]
    for item in ("MARKER_VOLUME", "VOLUME_BOX", "WRENCH", "GEAR_DIAMOND", "MAP_LOCATION", "MARKER_CONNECTOR"):
        assert f"add(items, {item})" in core, item
    assert "BCLibItems.GUIDE" in core and "PAINT_BRUSHS.values().forEach" in core
    # 顺序表里画刷的先后（`EnumMap<DyeColor>` 自己按枚举下标给，显示时再按它排）。
    paint_order = [entry.split("/")[1] for entry in orders["buildcraft.main"] if ":paintbrush/" in entry][1:]
    assert paint_order == ["black", "red", "green", "brown", "blue", "purple", "cyan", "light_gray", "gray", "pink",
                           "lime", "yellow", "light_blue", "magenta", "orange", "white"], paint_order
    core_items += [f"{c}:paintbrush/{dye}" for dye in DYES] + [f"{c}:list", f"{c}:map_location", f"{c}:marker_connector"]
    silicon = source.body("silicon/BCSiliconItems", "public static List<ItemStack> getMainTabItems")
    s = "buildcraftsilicon"
    silicon_items = [f"{s}:{name}" for name in (
        "laser", "assembly_table", "advanced_crafting_table", "integration_table", "charging_table", "programming_table")]
    for item in ("LASER_BLOCK_ITEM", "REDSTONE_CRYSTAL", "GATE_COPIER_ITEM"):
        assert f"items.add({item}" in silicon, item
    assert "REDSTONE_CHIPSET_ITEMS.get(type)" in silicon
    silicon_items += [f"{s}:redstone_chipset/{chip}" for chip in ("red", "iron", "gold", "quartz", "diamond")]
    silicon_items += [f"{s}:redstone_crystal", f"{s}:gate_copier"]
    energy = ["buildcraftenergy:" + name for name in ("engine_stone", "engine_iron", "engine_fe", "mj_dynamo")]
    factory = ["buildcraftfactory:" + name for name in (
        "pump", "tank", "chute", "flood_gate", "mining_well", "distiller", "heat_exchange", "autoworkbench_item",
        "water_gel", "gel")]
    for item in ("PUMP_BLOCK_ITEM", "WATER_GEL_SPAWN", "GEL"):
        assert f"add(items, {item})" in source.body("factory/BCFactoryItems", "getCreativeTabItems"), item
    builders = ["buildcraftbuilders:" + name for name in (
        "marker_construction", "blueprint", "template", "schematic_single", "filler_planner", "filler", "builder",
        "architect", "library", "replacer", "frame", "quarry")]
    for item in ("CONSTRUCTION_MARKER", "FILLER_PLANNER", "QUARRY_BLOCK_ITEM"):
        assert f"add(items, {item})" in source.body("builders/BCBuildersItems", "getCreativeTabItems"), item
    transport = ["buildcrafttransport:filtered_buffer"]
    robotics = ["buildcraftrobotics:zone_planner", "buildcraftrobotics:requester"]
    providers = [core_items, transport, energy, factory, builders, silicon_items, robotics]
    base = [item for provider in providers for item in provider]
    assert len(set(base)) == len(base), "重复的条目"

    def assemble(tab, items):
        order = {ident: index for index, ident in enumerate(orders.get(tab, []))}
        missing = [item for item in order if item not in items and item != "buildcraftcompat:pipe_item_propolis"]
        assert not missing, (tab, missing)
        # `Comparator.comparingInt`：不在顺序表里的排到后面，保持原来的先后（稳定排序）。
        return sorted(items, key=lambda item: order.get(item, len(order)))

    main = assemble("buildcraft.main", base)
    # `CreativeTabOrdering.moveAfter`: volume_box 挪到最后一个 filler_planner 之后。
    main.remove(f"{c}:volume_box")
    main.insert(main.index("buildcraftbuilders:filler_planner") + 1, f"{c}:volume_box")
    pipe_items = [f"buildcrafttransport:{dict(pipe_fields(source))[field]}" for field in
                  re.findall(r"makePipeItem\(BCTransportPipes\.(\w+)\)", source.body("transport/BCTransportItems", "static {"))]
    pipes = assemble("buildcraft.pipes", ["buildcrafttransport:waterproof", *pipe_items,
                                          "buildcraftcompat:pipe_item_propolis"])
    wire_meta = orders["buildcraft.plugs"][2:18]
    assert [w.split("/")[1] for w in wire_meta] == [
        "black", "red", "green", "brown", "blue", "purple", "cyan", "light_gray", "gray", "pink", "lime", "yellow",
        "light_blue", "magenta", "orange", "white"], wire_meta
    # 提供者的先后：`BCTransportItems.getPlugTabItems`，然后 `BCSiliconItems.getPlugTabItems`（门、透镜带变体）。
    plug = assemble("buildcraft.plugs", [
        "buildcrafttransport:plug_blocker", "buildcrafttransport:plug_power_adaptor",
        *(f"buildcrafttransport:wire/{dye}" for dye in DYES),
        f"{s}:plug/gate", f"{s}:plug/lens", f"{s}:plug/pulsar", f"{s}:plug/light_sensor", f"{s}:plug/timer"])
    boards = ["buildcraftrobotics:robot", "buildcraftrobotics:redstone_board", "buildcraftrobotics:robot_station",
              "buildcraftrobotics:robot_processor", "buildcraftrobotics:controller", "buildcraftrobotics:hard_disk"]
    # `BCRoboticsBoards` 的静态块里 `board("buildcraft:…")` 一行一块板（空板的写法不同，不在其中）。
    robot_boards = len(re.findall(r'^\s*board\("', source.text["robotics/BCRoboticsBoards"], re.M))
    assert robot_boards == 20, robot_boards
    fluid = [f"buildcraftenergy:{oil}/{heat}_bucket" for oil in OILS for heat in HEATS]
    assert "for (int i = 0; i < 34; i++)" in source.text["silicon/item/ItemPluggableLens"]
    modifiable = [name for name, line in zip(enum_constants(source, "silicon/gate/EnumGateMaterial"), re.findall(
        r"^\s*[A-Z_0-9]+\(.*?,\s*(true|false)\)", source.text["silicon/gate/EnumGateMaterial"], re.M)) if line == "true"]
    logics = enum_constants(source, "silicon/gate/EnumGateLogic")
    modifiers = enum_constants(source, "silicon/gate/EnumGateModifier")
    # `addCreativeTabItems`: 一个不带变体的，加上可改造材质 × 逻辑 × 修饰。
    gate_variants = 1 + len(modifiable) * len(logics) * len(modifiers)
    assert (len(modifiable), len(logics), len(modifiers)) == (3, 2, 4)
    return {
        "buildcraft:main": {"title": "itemGroup.buildcraft.main", "icon": f"{c}:wrench", "entries": main,
                            "variants": {}},
        "buildcraft:pipes": {"title": "itemGroup.buildcraft.pipes", "icon": "buildcrafttransport:diamond_item",
                             "entries": pipes, "variants": {}},
        "buildcraft:plugs": {"title": "itemGroup.buildcraft.plugs", "icon": "buildcrafttransport:plug_blocker",
                             "entries": plug, "variants": {f"{s}:plug/gate": gate_variants, f"{s}:plug/lens": 34}},
        "buildcraft:fluid": {"title": "itemGroup.buildcraft.fluid", "icon": "buildcraftenergy:oil/cool_bucket",
                             "entries": fluid, "variants": {}},
        "buildcraft:boards": {"title": "itemGroup.buildcraft.boards", "icon": "buildcraftrobotics:robot", "entries": boards,
                              "variants": {"buildcraftrobotics:robot": robot_boards * 2 + 1,
                                           "buildcraftrobotics:redstone_board": robot_boards + 1}},
        "buildcraft:facades": {"title": "itemGroup.buildcraft.facades", "icon": f"{s}:plug/facade",
                               "entries": [f"{s}:plug/facade"], "variants": {}},
    }


def port_state():
    """本移植现在有的：物品、方块、创造栏、配方、战利品表、标签、语言键；每个物品的模型、贴图和名字。"""
    def ids(group, folder):
        found = []
        for path in (ROOT / group).glob(f"*/{folder}/**/*.json"):
            parts = path.with_suffix("").relative_to(ROOT / group).parts
            found.append(f"{parts[0]}:{'/'.join(parts[3:])}")
        return sorted(found)

    items = ids("data", "horizon/item")
    blocks = ids("data", "horizon/block")
    tabs = {}
    for path in sorted((ROOT / "data").glob("*/horizon/creative_tab/*.json")):
        tab = json.loads(path.read_text())
        tabs[f"{path.relative_to(ROOT / 'data').parts[0]}:{path.stem}"] = tab
    lang = {}
    for language in ("en_us", "zh_cn"):
        path = ROOT / "assets/buildcraft/lang" / f"{language}.json"
        lang[language] = json.loads(path.read_text()) if path.is_file() else {}
    item_decls = {}
    for ident in items:
        namespace, name = ident.split(":")
        decl = json.loads((ROOT / "data" / namespace / "horizon/item" / f"{name}.json").read_text())
        item_decls[ident] = decl
        model_entry = ROOT / "assets" / namespace / "items" / f"{name}.json"
        model = json.loads(model_entry.read_text()) if model_entry.is_file() else {}
        key = decl.get("components", {}).get("minecraft:item_name", {}).get("translate")
        textures = set()
        # A range-dispatched item definition (the map locations, the blueprints, the robot item)
        # names its models inside entries/fallback rather than at the top; robot models nest a
        # second dispatch for charge.
        model_ids = []

        def collect_models(node):
            if not isinstance(node, dict):
                return
            kind = node.get("type")
            if kind == "minecraft:model":
                inner = node.get("model")
                if isinstance(inner, str):
                    model_ids.append(inner)
            elif kind == "minecraft:range_dispatch":
                for entry in node.get("entries", []):
                    collect_models(entry.get("model"))
                collect_models(node.get("fallback"))

        collect_models(model.get("model"))
        model_id = model_ids[0] if model_ids else None
        seen = set()

        def follow(model_id):
            if not model_id or model_id in seen:
                return
            seen.add(model_id)
            namespace_, _, path_ = model_id.partition(":")
            file = ROOT / "assets" / (namespace_ or "minecraft") / "models" / f"{path_}.json"
            if not file.is_file():
                textures.add(f"<缺模型 {model_id}>")
                return
            doc = json.loads(file.read_text())
            for sprite in doc.get("textures", {}).values():
                if isinstance(sprite, str) and sprite and not sprite.startswith("#"):
                    textures.add(sprite)
            follow(doc.get("parent"))

        for known in model_ids:
            follow(known)
        missing = [sprite for sprite in textures if not sprite.startswith("<") and not (
            ROOT / "assets" / sprite.split(":")[0] / "textures" / f"{sprite.split(':')[1]}.png").is_file()]
        item_decls[ident] = {
            "model": model_id, "textures": len([t for t in textures if not t.startswith("<")]),
            "missing_textures": missing, "broken_models": sorted(t for t in textures if t.startswith("<")),
            "name_key": key, "en_us": lang["en_us"].get(key), "zh_cn": lang["zh_cn"].get(key)}
    return {
        "items": items, "blocks": blocks, "tabs": tabs, "item_decls": item_decls,
        "recipes": ids("data", "recipe"), "loot": ids("data", "loot_table"),
        "tags": ids("data", "tags"),
    }


def ingredients(value):
    """配方里引用的物品和标签，`#` 开头的是标签。"""
    found = set()
    if isinstance(value, dict):
        if "item" in value and isinstance(value["item"], str) and "type" not in value:
            found.add(value["item"])
        elif "tag" in value and isinstance(value["tag"], str):
            found.add("#" + value["tag"])
        else:
            for part in value.values():
                found |= ingredients(part)
    elif isinstance(value, list):
        for part in value:
            found |= ingredients(part)
    return found


# BCCE 的创造栏在 `buildcraft` 命名空间；R0 与 08 的生成器把三个栏写在了别的命名空间（见 `docs/wp01.md`）。
PORT_TAB = {"buildcraft:main": "buildcraftcore:main", "buildcraft:pipes": "buildcraftcore:pipes",
            "buildcraft:plugs": "buildcrafttransport:plugs", "buildcraft:boards": "buildcraftrobotics:boards"}
# 26 的机器人栏条目带 board/energy 的 custom_data，数据文件只能列纯物品 id，由客户端
# `build_creative_mode_tab_contents` 补入；对账时按这个列表把它们算进栏内。
PORT_HOOK_TABS = {"buildcraft:boards": ["buildcraftrobotics:robot", "buildcraftrobotics:robot_station"]}


def data_audit(source, port, vanilla_items, vanilla_tags):
    recipes, loot, tags, serializers = [], [], [], defaultdict(list)
    known_items = set(port["items"]) | vanilla_items
    known_tags = set(port["tags"]) | vanilla_tags

    def resolvable(needed):
        missing = []
        for ident in sorted(needed):
            if ident.lstrip("#") in TAG_ALIASES:
                continue
            if ident.startswith("#"):
                if ident[1:] not in known_tags:
                    missing.append(ident)
            elif ident not in known_items:
                missing.append(ident)
        return missing

    for path in sorted((source.res / "data").glob("*/recipe*/**/*.json")):
        doc = json.loads(path.read_text())
        namespace = path.relative_to(source.res / "data").parts[0]
        name = "/".join(path.relative_to(source.res / "data").parts[2:]).removesuffix(".json")
        ident = f"{namespace}:{name}"
        result = doc.get("result") if isinstance(doc.get("result"), dict) else {}
        result_id = result.get("id") or result.get("item") or (
            doc["results"][0].get("id") if isinstance(doc.get("results"), list) and doc["results"] else None)
        kind = doc.get("type", "")
        serializers[kind].append(ident)
        package = (MACHINE_SERIALIZERS.get(kind) or RECIPE_OWNER.get(ident)
                   or (owner_of("item", result_id)[0] if result_id else "?"))
        needed = ingredients({key: value for key, value in doc.items() if key != "result"})
        missing = resolvable(needed - {result_id})
        if ident == "buildcraftcompat:pipe_item_propolis" and "buildcraftcompat:propolis" in known_items:
            missing = [key for key in missing if key != "forestry:propolis"]
        port_file = ROOT / "data" / namespace / "recipe" / f"{name}.json"
        simple = kind in SIMPLE_SERIALIZERS
        if kind == "buildcrafttransport:pipe" and doc.get("mode") != "base":
            # 管道配方的 `upgrade` / `downgrade` 模式（动力/流体管与物品管互转）导入器还不转。
            simple = False
        if port_file.is_file():
            state = "已有"
        elif not simple:
            state = f"自定义（{kind}{' ' + doc['mode'] if 'mode' in doc else ''}）"
        elif missing or result_id not in known_items:
            state = "等"
        else:
            state = "可导入"
        recipes.append({
            "id": ident, "type": kind, "result": result_id, "count": result.get("count", 1) if isinstance(result, dict) else 1,
            "owner": package, "ingredients": sorted(needed), "missing": missing,
            "now": state, "simple": simple,
        })
    for path in sorted((source.res / "data").glob("*/loot_table*/**/*.json")):
        relative = path.relative_to(source.res / "data")
        namespace, tail = relative.parts[0], "/".join(relative.parts[2:]).removesuffix(".json")
        block = f"{namespace}:{tail.split('/')[-1]}" if tail.startswith("blocks/") else None
        package, _ = owner_of("block", block) if block else ("?", "")
        loot.append({"id": f"{namespace}:{tail}", "owner": package,
                     "now": "已有" if (ROOT / "data" / namespace / "loot_table" / f"{tail}.json").is_file() else "无"})
    tag_members = {}
    for path in sorted((source.res / "data").glob("*/tags/**/*/*.json")):
        relative = path.relative_to(source.res / "data")
        if relative.parts[0] in ("c", "minecraft", "randomium") and relative.parts[2] in ("item", "block"):
            tag_members[f"#{relative.parts[0]}:{relative.parts[2]}/{'/'.join(relative.parts[3:]).removesuffix('.json')}"] = [
                value if isinstance(value, str) else value.get("id")
                for value in json.loads(path.read_text()).get("values", [])]

    def leaves(tag, registry):
        """标签的全部成员，子标签（BCCE 的数据里省略了 `item/` 一段）展开到底。"""
        if tag not in tag_members:
            namespace, _, rest = tag[1:].partition(":")
            tag = f"#{namespace}:{registry}/{rest}"
            if tag not in tag_members:
                return [tag]
        return [leaf for member in tag_members[tag]
                for leaf in (leaves(member, registry) if member.startswith("#") else [member])]

    for path in sorted((source.res / "data").glob("*/tags/**/*/*.json")):
        relative = path.relative_to(source.res / "data")
        namespace, registry, name = relative.parts[0], relative.parts[2], "/".join(relative.parts[3:]).removesuffix(".json")
        if namespace in ("c", "minecraft", "randomium") and registry in ("item", "block"):
            members = leaves(f"#{namespace}:{registry}/{name}", registry)
            packages = sorted({owner_of(registry, member)[0] for member in members})
            tags.append({"id": f"{namespace}:{registry}/{name}", "members": len(members), "owners": packages,
                         "now": "已有" if (ROOT / "data" / namespace / "tags" / registry / f"{name}.json").is_file() else "无"})
    return recipes, loot, tags, serializers


# Horizon 只认原版的序列化器；`buildcrafttransport:pipe` 的基础模式由导入器转成有序合成。
SIMPLE_SERIALIZERS = {
    "minecraft:crafting_shaped", "minecraft:crafting_shapeless", "minecraft:smelting", "minecraft:blasting",
    "minecraft:smoking", "minecraft:campfire_cooking", "minecraft:stonecutting",
}
SIMPLE_SERIALIZERS.add("buildcrafttransport:pipe")

# 机器的配方类型：序列化器 → 登记它的包。
MACHINE_SERIALIZERS = {
    "buildcraftfactory:distillation": "17", "buildcraftfactory:heat_exchange": "17", "buildcraftsilicon:assembly": "24",
    "buildcraftsilicon:facade": "13", "buildcraftsilicon:facade_swap": "13", "buildcraftsilicon:gate_logic_change": "12",
    "buildcraftsilicon:programming": "25", "buildcraftsilicon:robot_board_integration": "27",
}


def pipe_kind_audit(source):
    """BCCE 的管型定义（`preInit` 的顺序）对照本移植 `pipe_holder` 的 `kind` 值表。"""
    holder = json.loads((ROOT / "data/buildcrafttransport/horizon/block/pipe_holder.json").read_text())
    bcce = [f"buildcrafttransport:{path}" for _, path in pipe_fields(source)]
    # ForestryPipes 在运输模块之后登记，运行时共享同一个方块。
    forestry = source.text["compat/forestry/pipe/ForestryPipes"]
    bcce += ["buildcraftcompat:" + key for key in re.findall(
        r'identifier = ResourceLocation.fromNamespaceAndPath\(BuildCraftCompat.MODID, "(\w+)"\)', forestry)]
    port = [("buildcraftcompat:" if kind == "forestry_propolis" else "buildcrafttransport:") + kind
            for kind in holder["state_properties"]["kind"]["values"]]
    return {"bcce": bcce, "port": port, "missing": [kind for kind in bcce if kind not in port],
            "extra": [kind for kind in port if kind not in bcce], "same_order": [k for k in port if k in bcce] == [k for k in bcce if k in port]}


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--check", action="store_true", help="与已提交的清单比较，不同则失败")
    args = parser.parse_args()
    source = Source()
    registries, unknown = parse_registries(source)
    assert not unknown, "这些 register 调用找不到登记簿：\n" + "\n".join(unknown)
    extra = expand(source)
    for registry, namespaces in extra.items():
        for namespace, paths in namespaces.items():
            registries[registry].setdefault(namespace, [])
            for path in paths:
                if path not in registries[registry][namespace]:
                    registries[registry][namespace].append(path)
    vanilla_items = set(json.loads(VANILLA_ITEMS.read_text())) if VANILLA_ITEMS.is_file() else set()
    vanilla_tags = {f"minecraft:{path.with_suffix('').relative_to(VANILLA_TAGS / 'minecraft/tags' / registry).as_posix()}"
                    for registry in ("item", "block")
                    for path in (VANILLA_TAGS / "minecraft/tags" / registry).rglob("*.json")} if VANILLA_TAGS.is_dir() else set()
    port = port_state()
    tabs = creative_tabs(source)
    recipes, loot, tags, serializers = data_audit(source, port, vanilla_items, vanilla_tags)

    rows = {"items": [], "blocks": []}
    for registry, group in (("minecraft:item", "items"), ("minecraft:block", "blocks")):
        for namespace, paths in sorted(registries[registry].items()):
            for path in paths:
                ident = f"{namespace}:{path}"
                package, note = owner_of("item" if group == "items" else "block", ident)
                present = ident in port[group]
                if group == "items" and present:
                    state = port["item_decls"][ident]
                    problems = [label for label, bad in (
                        ("无模型", state["model"] is None), ("缺贴图", state["missing_textures"]),
                        ("模型断链", state["broken_models"]), ("无中文名", not state["zh_cn"]),
                        ("无英文名", not state["en_us"])) if bad]
                    status = "已有" + ("" if not problems else "（" + "、".join(problems) + "）")
                else:
                    status = "已有" if present else "无"
                rows[group].append({"id": ident, "owner": package, "note": note, "now": status})
    others = {}
    for registry in sorted(registries):
        if registry in ("minecraft:item", "minecraft:block"):
            continue
        entries = []
        for namespace, paths in sorted(registries[registry].items()):
            for path in paths:
                ident = f"{namespace}:{path}"
                package, _ = owner_of(registry.replace("minecraft:", ""), ident)
                entries.append({"id": ident, "owner": package})
        others[registry.replace("minecraft:", "")] = entries
    tab_rows = []
    for ident, tab in tabs.items():
        mine = port["tabs"].get(PORT_TAB.get(ident, ident))
        if mine is not None and ident in PORT_HOOK_TABS:
            items = list(mine.get("items", []))
            for extra in PORT_HOOK_TABS[ident]:
                if extra not in items:
                    items.append(extra)
            mine = {**mine, "items": items}
        present = [entry for entry in tab["entries"] if entry in port["items"]]
        same = mine is not None and mine.get("icon") == tab["icon"] and mine.get("items") == present
        tab_rows.append({"id": ident, "title": tab["title"], "icon": tab["icon"], "entries": tab["entries"],
                         "variants": tab["variants"], "port_id": PORT_TAB.get(ident), "now": "无" if mine is None else (
                             "一致" if same else f"不一致（图标 {mine.get('icon')}，条目 {len(mine.get('items', []))}）"),
                         "expected": present})
    bcce_items = {row["id"] for row in rows["items"]}
    bcce_blocks = {row["id"] for row in rows["blocks"]}
    result = {"items": rows["items"], "blocks": rows["blocks"], "others": others, "creative_tabs": tab_rows,
              "recipes": recipes, "loot_tables": loot, "tags": tags,
              "extras": {"items": sorted(set(port["items"]) - bcce_items), "blocks": sorted(set(port["blocks"]) - bcce_blocks)},
              "pipe_kinds": pipe_kind_audit(source),
              "recipe_serializers": {kind: len(ids) for kind, ids in sorted(serializers.items())},
              "port": {key: value for key, value in port.items() if key != "item_decls"}}
    doc = render(result)
    if args.check:
        if not DOC.is_file() or DOC.read_text() != doc:
            raise SystemExit("docs/wp01-registry.md 与脚本的结果不同：重新运行 tools/registry_audit.py")
        print("一致")
        return
    (ROOT / DOC).write_text(doc)
    (ROOT / DATA).write_text(json.dumps(result, ensure_ascii=False, indent=1) + "\n")
    print(json.dumps({"items": len(result["items"]), "blocks": len(result["blocks"]), "recipes": len(recipes),
                      "loot_tables": len(loot), "tags": len(tags)}, ensure_ascii=False))


def render(result):
    counts = defaultdict(lambda: defaultdict(lambda: [0, 0]))
    for group in ("items", "blocks"):
        for row in result[group]:
            package = row["owner"].split("/")[0]
            counts[group][package][0] += 1
            counts[group][package][1] += row["now"].startswith("已有")
    out = ["# WP01 注册表对账", "",
           "由 `python3 -B tools/registry_audit.py` 生成，**不要手改**；`--check` 用来核对已提交的这份与脚本的结果一致。",
           "机器可读的一份在 `docs/wp01-registry.json`。基线是 BCCE `00392f77` 的 1.21.1-neoforge 目标"
           "（`tools/bcce_source.py` 物化）；「现在」一列取自本移植当次运行时的 `data/` 与 `assets/`。", "",
           "已有的 id 不得改名或重排；新内容只追加。", ""]
    out += ["## 数字", "", "| 注册表 | BCCE 的项数 | 本移植已有 |", "|---|---|---|"]
    for group, title in (("items", "物品"), ("blocks", "方块")):
        total = len(result[group])
        have = sum(row["now"].startswith("已有") for row in result[group])
        out.append(f"| {title} | {total} | {have} |")
    out += [f"| 创造栏 | {len(result['creative_tabs'])} | {sum(tab['now'] != '无' for tab in result['creative_tabs'])} |",
            f"| 配方 | {len(result['recipes'])} | {sum(r['now'] == '已有' for r in result['recipes'])} |",
            f"| 战利品表 | {len(result['loot_tables'])} | {sum(r['now'] == '已有' for r in result['loot_tables'])} |",
            f"| 方块/物品标签 | {len(result['tags'])} | {sum(r['now'] == '已有' for r in result['tags'])} |", ""]
    for registry, entries in result["others"].items():
        out.append(f"- `{registry}`：BCCE {len(entries)} 项（方块实体类型、菜单等，见文末）。")
    kinds = result["pipe_kinds"]
    out += ["", "## 管型（`pipe_holder` 的 `kind`）", "",
            f"BCCE 登记 {len(kinds['bcce'])} 种管型（`BCTransportPipes.preInit` 的顺序），本移植的 `kind` 值表有 {len(kinds['port'])} 种。",
            "值表已在 R0 定死；缺的只能追加在末尾（已有的值不改名、不重排）。", "",
            "- 缺：" + ("、".join(f"`{kind}`" for kind in kinds["missing"]) or "无") + "。",
            "- 多出（BCCE 没有）：" + ("、".join(f"`{kind}`" for kind in kinds["extra"]) or "无") + "。",
            "- 共有的部分顺序" + ("与 BCCE 相同。" if kinds["same_order"] else
                                 "**与 BCCE 不同**（BCCE 每种材质依次是物品、流体、动力、FE 管）。")]
    extras = sorted(set(result["extras"]["items"] + result["extras"]["blocks"]))
    out += ["", "本移植自己的、BCCE 没有的 id（含调试物品和替代原料，创造栏见上表）："
            + ("、".join(f"`{ident}`" for ident in extras) or "无") + "。"]
    out += ["", "## 按工作包", "", "| 工作包 | 物品（已有/总数） | 方块（已有/总数） |", "|---|---|---|"]
    packages = sorted({package for group in counts.values() for package in group} | set(counts["blocks"]),
                      key=lambda name: (name != "R0", name))
    for package in packages:
        cells = []
        for group in ("items", "blocks"):
            have, total = counts[group].get(package, [0, 0])
            cells.append(f"{have}/{total}" if total else "—")
        out.append(f"| {package} | {cells[0]} | {cells[1]} |")
    for group, title, key in (("items", "物品", "id"), ("blocks", "方块", "id")):
        out += ["", f"## {title}清单", "", "| id | 归属 | 现在 | 备注 |", "|---|---|---|---|"]
        for row in result[group]:
            out.append(f"| `{row['id']}` | {row['owner']} | {row['now']} | {row['note']} |")
    out += ["", "## 创造栏", "",
            "顺序是 BCCE 实际显示的顺序（`CreativeTabManager`：按 `createItemOrders` 稳定排序，`volume_box` 挪到 `filler_planner` 之后）。",
            "「变体」是该物品在栏里的不同物品栈个数（NBT 不同的）；带变体的条目只列物品。", ""]
    for tab in result["creative_tabs"]:
        out += [f"### `{tab['id']}`（{tab['title']}）", "",
                f"- 图标：`{tab['icon']}`；条目 {len(tab['entries'])} 个物品；现在：{tab['now']}"
                + (f"（本移植的栏是 `{tab['port_id']}`）" if tab.get("port_id") and tab["now"] != "无" else ""), ""]
        if tab["now"] == "不一致":
            out += ["    - 应有的条目（BCCE 的顺序，只留本移植已有的物品）："
                    + ("、".join(f"`{entry}`" for entry in tab["expected"]) or "无")]
        numbered = [f"{index}. `{entry}`" + (f"（{tab['variants'][entry]} 个变体）" if tab["variants"].get(entry) else "")
                    for index, entry in enumerate(tab["entries"], 1)]
        for line in range(0, len(numbered), 6):
            out.append("- " + "，".join(numbered[line:line + 6]))
        out.append("")
    out += ["", "## 配方", "",
            "`类型` 是序列化器。Horizon 遇到没登记的序列化器会拒绝整次配方加载，所以只导入原版序列化器的"
            "（`buildcrafttransport:pipe` 由导入器转成有序合成）。", "",
            "- **已有**：本移植的 `data/<命名空间>/recipe/` 里有它。",
            "- **可导入**：原料都在（本移植的物品、原版物品和标签、`c:` 公共标签换成它们在原版里的成员），结果物品已登记，还没导入。",
            "- **等 N**：原料或结果里有还没移植的东西，N 是该等的包，缺的见最后一列。",
            "- **自定义（…）**：机器配方或管道配方的升级/降级模式，要等登记那个序列化器的包。", "",
            "| 配方 | 类型 | 结果 | 归属 | 现在 | 缺的原料 |", "|---|---|---|---|---|---|"]
    for recipe in sorted(result["recipes"], key=lambda r: (r["owner"], r["id"])):
        state = recipe["now"] if recipe["now"] != "等" else "等 " + (recipe["owner"].split("/")[0] or "?")
        missing = "、".join(f"`{ident}`" for ident in recipe["missing"]) or "—"
        out.append(f"| `{recipe['id']}` | `{recipe['type']}` | `{recipe['result']}` | {recipe['owner']} | {state} | {missing} |")
    out += ["", "### 序列化器", "", "| 序列化器 | 配方数 |", "|---|---|"]
    for kind, count in result["recipe_serializers"].items():
        out.append(f"| `{kind}` | {count} |")
    out += ["", "## 战利品表", "", "| 表 | 归属 | 现在 |", "|---|---|---|"]
    for row in result["loot_tables"]:
        out.append(f"| `{row['id']}` | {row['owner']} | {row['now']} |")
    out += ["", "## 标签", "", "| 标签 | 成员数 | 成员归属 | 现在 |", "|---|---|---|---|"]
    for row in result["tags"]:
        out.append(f"| `{row['id']}` | {row['members']} | {'、'.join(row['owners'])} | {row['now']} |")
    out += ["", "## 其它注册表", "",
            "方块实体类型和菜单随各自的机器走；创造栏、实体类型列出备查。", ""]
    for registry, entries in result["others"].items():
        out.append(f"- **{registry}**（{len(entries)}）：" + "、".join(f"`{entry['id']}`（{entry['owner']}）" for entry in entries))
    out.append("")
    return "\n".join(out)


if __name__ == "__main__":
    main()
