#!/usr/bin/env python3
"""WP32 静态对账。在工作树运行 python3 -B tools/coverage_audit.py [--check]。"""
import argparse
import json
import re

from registry_audit import ROOT, DYES, HEATS, Source, expand, parse_registries


def entries(root, folder):
    result = set()
    for path in root.glob(f"*/{folder}/**/*.json"):
        ns = path.relative_to(root).parts[0]
        result.add(f"{ns}:{path.relative_to(root / ns / folder).with_suffix('')}")
    return result


def rust(name):
    return (ROOT / 'src' / (name + '.rs')).read_text()


def statements(source):
    # Java 字段与上游构造器的注册名。新字段必须显式处理，不能从移植版的测试反推。
    aliases = {
        'TRIGGER_TRUE': 'buildcraftcore:trigger.true',
        'TRIGGER_MACHINE_ACTIVE': 'work.scheduled', 'TRIGGER_MACHINE_INACTIVE': 'work.done',
        'TRIGGER_REDSTONE_ACTIVE': 'redstone.input.active', 'TRIGGER_REDSTONE_INACTIVE': 'redstone.input.inactive',
        'ACTION_REDSTONE': 'redstone.output',
        'TRIGGER_POWER_HIGH': 'energyStoredhigh', 'TRIGGER_POWER_LOW': 'energyStoredlow',
        'TRIGGER_LIGHT_LOW': 'light_dark', 'TRIGGER_LIGHT_HIGH': 'light_bright',
        'TRIGGER_ROBOT_IN_STATION': 'robot.in.station', 'TRIGGER_ROBOT_SLEEP': 'robot.sleep',
        'TRIGGER_ROBOT_LINKED': 'robot.linked', 'TRIGGER_ROBOT_RESERVED': 'robot.reserved',
        'ACTION_ROBOT_FILTER': 'robot.work_filter', 'ACTION_ROBOT_FILTER_TOOL': 'robot.work_filter_tool',
        'ACTION_ROBOT_GOTO_STATION': 'robot.goto_station', 'ACTION_ROBOT_WAKEUP': 'robot.wakeup',
        'ACTION_ROBOT_WORK_IN_AREA': 'robot.work_in_area', 'ACTION_ROBOT_LOAD_UNLOAD_AREA': 'robot.load_unload_area',
        'ACTION_STATION_MACHINE_REQUEST': 'station.provide_machine_request',
    }
    for prefix, root, values in [
        ('ACTION_MACHINE_CONTROL_', 'machine.', 'off on loop'),
        ('TRIGGER_POWER_', 'engine.stage.', 'blue green yellow red overheat'),
        ('TRIGGER_TIMER_', 'timer_', 'short medium long'),
        ('ACTION_PULSAR_', 'pulsar.', 'constant single'),
        ('ACTION_STATION_', 'station.', 'accept_fluids accept_items forbid_robot force_robot provide_fluids provide_items request_items'),
    ]:
        for value in values.split():
            aliases[prefix + value.upper()] = root + value
    for group in ('inventory', 'fluid'):
        for value in ('empty', 'contains', 'space', 'full'):
            aliases[f'TRIGGER_{group.upper()}_{value.upper()}'] = f'{group}.{value}'
        for level in (25, 50, 75):
            root = 'inventorylevel' if group == 'inventory' else 'fluid'
            aliases[f'TRIGGER_{group.upper()}_BELOW_{level}'] = f'{root}.below{level}'
    ids = {}
    for module in ('core', 'silicon', 'robotics'):
        table = 'BC' + module.title() + 'Statements'
        java = source.text[module + '/' + table]
        for field in re.findall(r'\b([A-Z_\d]+)\s*=\s*new (?:Action|Trigger)\w+\(', java):
            key = aliases.pop(field)
            ids[key if ':' in key else 'buildcraft:' + key] = table + '.' + field
    assert not aliases, aliases
    java = source.text['transport/BCTransportStatements']
    assert 'new ActionPipeDirection(face)' in java
    for direction in ('down', 'up', 'north', 'south', 'west', 'east'):
        ids['buildcraft:pipe.dir.' + direction] = 'BCTransportStatements.ACTION_PIPE_DIRECTION'
    files = ['statement/core', 'silicon/plug/devices', 'transport/stripes/direction', 'robotics/statements', 'robotics/logistics']
    literals = '\n'.join(rust(f) for f in files)
    rows = {key: ids[key] + '，见 WP04 registry' if f'"{key}"' in literals else '' for key in ids}
    java = source.text['transport/BCTransportStatements']
    signals = rust('silicon/gate/signals')
    pipes = rust('silicon/gate/transport')
    def gate(key, condition):
        rows['buildcraft:' + key] = '门首次使用时注册，见 silicon/gate' if condition else ''
    for dye in DYES:
        for state in ('active', 'inactive'):
            gate(f'pipe.wire.input.{dye}.{state}', 'pipe.wire.input.{colour}.{state}' in signals and
                 f'"{dye}"' in signals and f'"{state}"' in signals)
        gate(f'pipe.wire.output.{dye}', 'pipe.wire.output.{colour}' in signals and f'"{dye}"' in signals)
        gate(f'pipe.color.{dye}', 'pipe.color.' in pipes)
    assert 'ACTION_EXTRACTION_PRESET' in java and 'ACTION_PIPE_COLOUR' in java
    emzuli = source.text['transport/pipe/behaviour/PipeBehaviourEmzuli'].split('enum SlotIndex')[1].split(';')[0]
    for dye in re.findall(r'DyeColor\.(\w+)', emzuli):
        gate(f'extraction.preset.{dye.lower()}', 'extraction.preset.' in pipes)
    for field, name in [('TRIGGER_ITEMS_TRAVERSING', 'pipe_contains_items'),
                        ('TRIGGER_FLUIDS_TRAVERSING', 'pipe_contains_fluids'),
                        ('TRIGGER_POWER_REQUESTED', 'powerRequested')]:
        assert field in java
        gate(name, f'"{name}"' in pipes)
    limiter = source.text['transport/pipe/behaviour/PipeBehaviourLimiter']
    maximum = int(re.search(r'MAX_SHIFT = (\d+)', limiter)[1])
    for kind in ('iron', 'diamond', 'iron_fe', 'diamond_fe'):
        for shift in range(maximum + 1):
            gate(f'pipe.power_limit.{kind}_s{shift}', f'"{kind}"' in pipes and
                 'pipe.power_limit.{suffix}_s{shift}' in pipes and shift < 7)
    for name in re.findall(r'\bPATTERN_(\w+)\s*=\s*new ', source.text['builders/BCBuildersStatements']):
        names = {'HEMI_SPHERE': 'sphere_half', 'QUARTER_SPHERE': 'sphere_quarter',
                 'EIGHTH_SPHERE': 'sphere_eighth'}
        pattern = names.get(name, name.lower())
        if name in ('TRIANGLE', 'SQUARE', 'PENTAGON', 'HEXAGON', 'OCTAGON', 'ARC', 'SEMI_CIRCLE', 'CIRCLE'):
            pattern = '2d_' + pattern
        rows['BCBuildersStatements.PATTERN_' + name] = ('填充器图案表' if
            f'"{pattern}"' in rust('builders/filler/pattern').split('];')[0] else '')
    return rows


def audit():
    source = Source()
    regs, unknown = parse_registries(source)
    assert not unknown, unknown
    for table, namespaces in expand(source).items():
        for ns, paths in namespaces.items():
            regs[table][ns].extend(paths)
    data = ROOT / 'data'
    out = {}
    labels = dict(block='方块', item='物品', block_entity_type='方块实体类型', menu='菜单',
                  recipe='配方', advancement='进度', statement='语句与图案', entity_type='实体')
    blocks = entries(data, 'horizon/block')
    fluids = entries(data, 'horizon/fluid')
    be = set()
    for path in (ROOT / 'src').rglob('*.rs'):
        be.update(re.findall(r'\.block_entity_type\("([^"]+)"\)', path.read_text()))
    for module in ('silicon/mod', 'transport/filtered'):
        code = rust(module)
        for const in re.findall(r'\.block_entity_type\((\w+)\)', code):
            be.add(re.search(rf'const {const}: &str = "([^"]+)"', code)[1])
    if '.block_entity_type(id.split_once' in rust('silicon/tables/mod'):
        be.update(x.split(':')[1] for x in blocks if x.startswith('buildcraftsilicon:') and x.endswith('_table'))
    if '.block_entity_type(spring::ENTITY)' in rust('worldgen/mod'):
        be.add('spring')
    for key, label in labels.items():
        if key == 'statement':
            out[label] = statements(source)
            continue
        if key in ('recipe', 'advancement'):
            expected = entries(source.res / 'data', key)
            found = entries(data, key)
        else:
            expected = {ns + ':' + p for ns, paths in regs['minecraft:' + key].items() for p in paths}
            found = entries(data, 'horizon/' + key)
        refinery = {row['id'] for p in data.glob('*/refinery/recipe/*.json')
                    for row in json.loads(p.read_text())['recipes']}
        rows = out[label] = {}
        for ident in sorted(expected):
            ns, name = ident.split(':')
            note = '同名声明' if ident in found else ''
            if key == 'block' and ident in fluids:
                note = '由 horizon/fluid 生成'
            if key == 'item' and ident in blocks:
                block = json.loads((data / ns / 'horizon/block' / (name + '.json')).read_text())
                if block.get('item', True):
                    note = '随方块生成'
            if key == 'item' and name.endswith('_bucket') and '/' in name:
                oil, heat = name[:-7].split('/')
                i = HEATS.index(heat)
                fluid = ns + ':' + oil + (f'_heat_{i}' if i else '')
                if fluid in fluids:
                    note = '流体生成 ' + fluid + '_bucket'
            if key == 'menu':
                tag = name.removesuffix('_menu').removeprefix('menu.')
                tag = dict(elibrary='library', dynamo_mj='mj_dynamo', pipe_diawood='pipe_diamond_wood',
                           pipe_filtered_buffer='filtered_buffer', engine_fe='engine_stone',
                           engine_iron='engine_stone').get(tag, tag)
                if ns + ':' + tag in found:
                    note = ns + ':' + tag + ('，按引擎类型分屏' if tag == 'engine_stone' else '')
            if key == 'block_entity_type':
                tag = name.removeprefix('entity_')
                if tag.startswith('engine_') or tag.endswith('_engine'):
                    tag = 'engine'
                if tag == 'pipe_holder':
                    tag = 'pipe'
                if tag in be:
                    note = 'Registrar.block_entity_type → ' + tag
                elif tag == 'quarry_drill_collision' and 'Collision' in rust('builders/quarry/collision'):
                    note = '采石场主机持有碰撞格归属，省去独立子实体（WP22）'
            if key == 'recipe':
                if ident in refinery:
                    note = 'refinery/recipe 内的机器配方'
                if name == 'residue_to_pipe_sealant' and 'buildcrafttransport:residue_to_waterproof' in found:
                    note = 'buildcrafttransport:residue_to_waterproof'
                if name == 'special/facade' and 'fn dynamic_facade_recipes' in rust('silicon/mod'):
                    note = '组装台按材料动态生成'
            rows[ident] = note
    return out


def render(tables):
    lines = ['# WP32 注册覆盖审计', '', '运行 `python3 -B tools/coverage_audit.py --check` 复核。'
             '上游为 00392f77 的物化 1.21.1-neoforge，复用 WP01 的 Java 注册与循环展开。'
             '逐项对照 data 声明和 Rust 注册点。方块实体按本地注册名归并，引擎同类型共用菜单。'
             '语句从 BCCE 各模块构造字段、门和填充器循环展开，核对 Rust 字面量与构造模板。'
             '这是静态清单，不能证明触发条件、资源、客户端同步或存档行为。', '',
             '|类别|上游|已移植|有意不移植|缺失|', '|---|---:|---:|---:|---:|']
    missing = []
    for label, rows in tables.items():
        absent = [x for x, note in rows.items() if not note]
        missing.extend(f'- {label} `{x}`' for x in sorted(absent))
        lines.append(f'|{label}|{len(rows)}|{len(rows)-len(absent)}|0|{len(absent)}|')
    lines += ['', '## 缺失清单', '', *missing]
    for label, rows in tables.items():
        lines += ['', '## ' + label, '', '|BCCE|结论|本地对应|', '|---|---|---|']
        for key, note in sorted(rows.items()):
            lines.append(f'|`{key}`|{"已移植" if note else "缺失"}|{note or "未找到对应注册"}|')
    return '\n'.join(lines) + '\n'


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--check', action='store_true')
    doc = ROOT / 'docs/wp32-coverage.md'
    result = render(audit())
    if parser.parse_args().check:
        if doc.read_text() != result:
            raise SystemExit('覆盖清单需要重新生成')
    else:
        doc.write_text(result)
