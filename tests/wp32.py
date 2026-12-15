#!/usr/bin/env python3
"""WP32 集成场景，仅通过 bc103 运行，两个客户端共用同一个槽位。"""
import argparse
import json
import math
import os
from pathlib import Path
import re
import shutil
import statistics
import subprocess
import time
import traceback

import wp21 as base
from wp08 import STONE_PIPE, face_point, plug_face_point

ROOT = base.ROOT
E = ROOT / 'evidence/wp32'
Y = base.TOP
Q = 'buildcraftbuilders:quarry'
GATE = 'buildcraftsilicon:plug/gate'


def check(label, ok, detail):
    print(('通过 ' if ok else '失败 ') + label, str(detail)[:220], flush=True)
    with (base.EVIDENCE / 'checks.jsonl').open('a') as out:
        print(json.dumps(dict(label=label, ok=bool(ok), detail=detail), ensure_ascii=False), file=out)
    if not ok:
        raise AssertionError(label)


def held(g, item):
    lines = g.command('data get entity @s SelectedItem')
    check('服务端手持 ' + item, any(item in line for line in lines), lines)


def point(g, pos, point):
    g.look_at(point)
    g.wait(2)
    hit = (g.status().get('looking_at') or {}).get('block') or {}
    check('准星 ' + str(pos), hit.get('pos') == list(pos), hit)


def slots(g):
    """原始切服与主动同步成对。始终在 WP22 的同一地基放置。"""
    records = []
    for trial in range(6):
        if g.in_world():
            g.raw('select', 8)
            g.wait(3)
            g.say(str(g.command('data get entity @s SelectedItemSlot')))
            g.title()
        name = f'Wp32-slot-{trial}-{os.getpid()}'
        g.raw('open', name, 0, 'creative', timeout=120)
        g.hdb.loaded(300)
        g.command(f'fill -16 {Y-1} -16 40 {Y-1} 40 minecraft:stone')
        g.command(f'fill -16 {Y} -16 40 {Y+12} 40 minecraft:air')
        g.stand(0.5, Y, -3.5)
        g.give(Q)
        hit = g.aim((0, Y - 1, -1), 'up')
        check('采石场地基', hit.get('pos') == [0, Y - 1, -1], hit)
        row = dict(trial=trial, selected=g.raw('select', 1),
                   server_slot=g.command('data get entity @s SelectedItemSlot'),
                   server_item=g.command('data get entity @s SelectedItem'))
        g.click()
        g.wait(5)
        row['block'] = g.block(0, Y, -1)
        g.shot(f'place-{trial}.png')
        records.append(row)
        (base.EVIDENCE / 'slots.json').write_text(json.dumps(records, ensure_ascii=False, indent=2))
        has_item = any(Q in line for line in row['server_item'])
        check('首击结果与服务端手持一致', row['block'].startswith(Q) == has_item, row)
        if not has_item:
            g.raw('select', 9)
            g.wait(3)
            g.raw('select', 1)
            g.wait(3)
            held(g, Q)
            hit = g.aim((0, Y - 1, -1), 'up')
            check('重发选中格后仍瞄准原地基', hit.get('pos') == [0, Y - 1, -1], hit)
            g.click()
            g.wait(5)
        block = g.block(0, Y, -1)
        check('采石场已放置且朝北', block.startswith(Q) and 'facing=north' in block, block)


def icon(g):
    g.new_world('icon')
    for item in (GATE, GATE + '/iron_and_no_modifier', GATE + '/gold_or_quartz'):
        g.give(item)
    g.raw('select', 9)
    g.wait(3)
    g.shot('gate-icons.png')


def multi(g):
    g.new_world('multi')
    port = 25584
    reply = g.command(f'publish true {port}')
    check('局域网端口', str(port) in str(reply), reply)
    other = base.Game(g.task + '-peer', (base.EVIDENCE / 'peer.log').open('w'))
    other.dir.mkdir(exist_ok=True)
    for name in ['horizon-mods/buildcraft.hmod', 'horizon-mods.txt', 'runtime/horizon-wasm-std.wasm', 'options.txt']:
        dest = other.dir / name
        dest.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(g.dir / name, dest)
    other.output = (base.EVIDENCE / 'peer-client.log').open('w')
    try:
        other.process = subprocess.Popen(
            [ROOT / 'scripts/run.sh', other.task, '--server', f'127.0.0.1:{port}', '--name', 'Wp32Guest'],
            env=dict(os.environ, BC_WIDTH='1280', BC_HEIGHT='720'),
            stdout=other.output, stderr=subprocess.STDOUT, start_new_session=True)
        other.hdb.ready(100)
        other.hdb.loaded(100)
        g.command(f'tp Wp32Guest 1.5 {Y} 3.5')
        g.stand(0.5, Y, 2.5)
        g.wait(8)
        check('两名玩家', 'Wp32Guest' in str(g.command('list')), other.player())
        pipe = (0, Y, 0)
        g.set(*pipe, STONE_PIPE)
        g.set(-1, Y, 0, STONE_PIPE)
        g.wait(5)
        def local(client):
            return client.raw('block', *pipe)['state']
        before = local(g)
        check('管道连接在乙端一致', 'stone_item' in before and local(other) == before, [before, local(other)])
        g.give(GATE)
        held(g, GATE)
        point(g, pipe, face_point(pipe, 'south'))
        g.click()
        g.wait(5)
        after = local(g)
        check('加门后状态在乙端一致', before != after and after == local(other), [after, local(other)])
        g.empty_hand()
        point(g, pipe, plug_face_point(pipe, 'south'))
        g.click()
        g.wait(4)
        g.raw('drag-at', 187, 155, 302, 137)
        g.wait(4)
        g.raw('drag-at', 435, 155, 338, 137)
        g.wait(4)
        g.raw('scroll-at', 120, 80, 0)
        g.shot('gate-host.png')
        g.raw('close')
        g.stand(-2.5, Y, 2.5)
        g.command(f'tp Wp32Guest 0.5 {Y} 2.5')
        other.wait(6)
        point(other, pipe, plug_face_point(pipe, 'south'))
        other.click()
        other.wait(4)
        other.raw('scroll-at', 120, 80, 0)
        other.shot('gate-peer.png')
        from PIL import Image, ImageChops
        def row(name):
            return Image.open(base.EVIDENCE / name).convert('RGB').crop((586, 256, 694, 292))
        rule = g.bc('gate', *pipe, 'south')
        check('乙端读回甲端门规则行', 'redstone.output' in rule and
              ImageChops.difference(row('gate-host.png'), row('gate-peer.png')).getbbox() is None, rule)
        other.raw('close')
        machine = (3, Y, 0)
        g.set(*machine, 'buildcraftcore:engine[type=stone,facing=up]')
        g.give('minecraft:coal', 3)
        g.stand(3.5, Y, 2.5)
        g.command(f'tp Wp32Guest 4.5 {Y} 2.5')
        for player in [g, other]:
            player.aim(machine)
            player.raw('interact', *machine, 'south')
            player.wait(5)
            check('打开燃料槽', 'slot-300' in player.ui(), player.task)
        g.raw('click-slot', 0)
        g.wait(2)
        x, y, _, _ = g.ui()['slot-300']['bounds']
        g.raw('click-at', x + 8, y + 8)
        g.wait(6)
        a, b = [client.ui()['slot-300'].get('stack') for client in (g, other)]
        check('双端菜单燃料一致', a == b and a and a['item'] == 'minecraft:coal' and a['count'] == 3, [a,b])
        for player in (g, other):
            player.shot(player.task + '-fuel.png')
            player.raw('close')
        g.command(f'summon minecraft:pig 6 {Y} 0 {{NoAI:1b}}')
        g.wait(10)
        def pigs(player):
            return {e['id']: e['pos'] for e in player.raw('entities', 10, 'minecraft:pig')['entities']}
        a, b = pigs(g), pigs(other)
        check('实体坐标一致', len(a) == 1 and a.keys() == b.keys() and
              all(math.dist(a[i], b[i]) < 0.01 for i in a), [a,b])
    finally:
        if other.running():
            try:
                other.shot('peer-final.png')
            finally:
                other.quit()
        other.stop()
        other.log.close()
        g.command('unpublish')


def count(g, item):
    return g.raw('inventory')['counts'].get(item, 0)


def inventory_slot(g, item):
    inv = g.raw('inventory')
    return next(s['slot'] for k in ('hotbar', 'main') for s in inv[k] if s.get('item') == item)


def slot_click(g, index, *buttons):
    g.raw('click-slot', index, *buttons)
    g.wait(3)


def select(g, item):
    i = inventory_slot(g, item)
    if i >= 9:
        g.raw('open-inventory')
        g.wait(3)
        slot_click(g, i)
        slot_click(g, 0)
        if g.raw('screen').get('carried'):
            slot_click(g, i)
        g.raw('close')
        g.wait(3)
    g.raw('select', item)
    g.wait(3)
    held(g, item)


TABLE = (-8, Y, 4)
STIRLING = 'buildcraftenergy:engine_stone'
WOOD = 'buildcrafttransport:wood_item'
STONE = 'buildcrafttransport:stone_item'


def craft(g, item, amount=1):
    """递归合成，每次只按短缺量提供原版材料。"""
    from collections import Counter
    if count(g, item) >= amount:
        return
    if item.startswith('minecraft:'):
        g.give(item, amount - count(g, item), select=False)
        return
    ns, name = item.split(':')
    name = {'engine_stone': 'stirling_engine', 'engine_iron': 'combustion_engine'}.get(name, name)
    doc = json.loads((ROOT / 'data' / ns / 'recipe' / (name + '.json')).read_text())
    assert doc['result']['id'] == item
    items = {i * 3 + j: doc['key'][key] for i, row in enumerate(doc['pattern'])
             for j, key in enumerate(row) if key != ' '}
    for i, value in items.items():
        value = value[0] if isinstance(value, list) else value
        items[i] = {'#minecraft:planks': 'minecraft:oak_planks',
                    '#minecraft:stone_tool_materials': 'minecraft:cobblestone',
                    '#minecraft:stone_crafting_materials': 'minecraft:cobblestone'}.get(value, value)
    while count(g, item) < amount:
        for ingredient, number in Counter(items.values()).items():
            craft(g, ingredient, number)
        g.stand(TABLE[0] + .5, Y, TABLE[2] + 2.5)
        point(g, TABLE, [x + .5 for x in TABLE])
        g.click()
        g.wait(4)
        assert g.raw('screen').get('craft_size') == 3
        before = count(g, item)
        for i, ingredient in items.items():
            src = inventory_slot(g, ingredient)
            slot_click(g, src)
            slot_click(g, 100 + i, 'right')
            if g.raw('screen').get('carried'):
                slot_click(g, src)
        output = next((s for s in g.raw('screen')['slots'] if s['slot'] == 200), {})
        n = doc['result'].get('count', 1)
        check('工作台产物 ' + item, output.get('item') == item and output.get('count', 1) == n, output)
        slot_click(g, 200)
        result = g.raw('screen')['carried']
        check('真实取出 ' + item, result and result['item'] == item and result['count'] == n, result)
        slot_click(g, 100)
        slot_click(g, 100, 'shift')
        g.raw('close')
        g.wait(3)
        after = count(g, item)
        check('背包净增 ' + item, after - before == n, [before, after])


def place(g, pos, item, expected, direction=1):
    x, y, z = pos
    g.stand(x + .5, y, z + .5 + direction * 2)
    select(g, item)
    before = count(g, item)
    hit = g.aim((x, y - 1, z), 'up')
    check('放置地基', hit.get('pos') == [x, y - 1, z], hit)
    g.click()
    g.wait(4)
    state = g.block(*pos)
    check('生存放置 ' + item, expected in state and count(g, item) == before - 1, state)


def coal(g, pos, n=4):
    craft(g, 'minecraft:coal', n)
    g.stand(pos[0] + .5, Y, pos[2] - 2.5)
    g.aim(pos, 'north')
    g.raw('interact', *pos, 'north')
    g.wait(4)
    slot_click(g, inventory_slot(g, 'minecraft:coal'))
    x, y, _, _ = g.ui()['slot-300']['bounds']
    g.raw('click-at', x + 8, y + 8)
    g.wait(4)
    stack = g.ui()['slot-300'].get('stack')
    check('燃料槽入煤', stack and stack['item'] == 'minecraft:coal' and stack['count'] == n, stack)
    g.raw('close')
    g.wait(3)


def chain(g):
    import wp22
    base.EVIDENCE = E / 'chain'
    g.raw('open', 'Wp32-chain-' + str(os.getpid()), 0, 'survival', timeout=120)
    g.hdb.loaded(300)
    check('新世界为生存模式', g.status()['gamemode'] == 'survival', g.status()['gamemode'])
    g.raw('select', 9)
    g.command('gamerule minecraft:spawn_mobs false')
    g.command('time set noon')
    g.raw('fill', -16, Y - 1, -16, 40, Y - 1, 40, 'minecraft:stone')
    g.raw('fill', -16, Y, -16, 40, Y + 8, 40, 'minecraft:air')
    g.raw('select', 1)
    g.set(*TABLE, 'minecraft:crafting_table')
    for item in (STIRLING, WOOD, STONE):
        craft(g, item)
    source, sink, motor = (-10, Y, 10), (-7, Y, 10), (-9, Y, 9)
    for box in (source, sink):
        g.set(*box, 'minecraft:chest')
    place(g, (-9, Y, 10), WOOD, 'kind=wood_item')
    place(g, (-8, Y, 10), STONE, 'kind=stone_item')
    place(g, motor, STIRLING, 'facing=south', -1)
    coal(g, motor)
    g.raw('container', *source, 'minecraft:cobblestone', 8)
    g.set(-10, Y, 9, 'minecraft:redstone_block')
    item = 'minecraft:cobblestone'
    check('源箱装入八件', wp22.counts(g, source) == {item: 8}, wp22.counts(g, source))
    for _ in range(90):
        if wp22.counts(g, sink).get(item) == 8:
            break
        g.wait(10)
    end = [wp22.counts(g, source), wp22.counts(g, sink)]
    check('木管抽取并经石管交付', end == [{}, {item: 8}], end)
    g.shot('pipes.png')
    craft(g, Q)
    craft(g, STIRLING)
    craft(g, 'buildcraftcore:marker_volume', 3)
    for x, z in [(0, 0), (6, 0), (6, 4)]:
        place(g, (x, Y, z), 'buildcraftcore:marker_volume', 'marker_volume')
    for pos in [(0, Y, 0), (6, Y, 4)]:
        g.stand(pos[0] + .5, Y, pos[2] + 2.5)
        g.raw('select', 9)
        g.wait(3)
        point(g, pos, [x + .5 for x in pos])
        g.click()
    g.command(f'fill 1 {Y-3} 1 5 {Y-1} 3 minecraft:bedrock')
    g.set(1, Y-1, 2, 'minecraft:diamond_ore')
    place(g, wp22.AT, Q, 'facing=north', -1)
    g.set(*wp22.BOX, 'minecraft:chest')
    place(g, wp22.ENGINE, STIRLING, 'facing=west', -1)
    coal(g, wp22.ENGINE, 8)
    g.set(1, Y, -2, 'minecraft:redstone_block')
    state = wp22.wait_state(g, lambda v: v.get('mined', 0) >= 1, limit=1800)
    check('采石场入箱一颗钻石', state['mined'] == 1 and wp22.counts(g) == {'minecraft:diamond': 1},
          [state, wp22.counts(g)])
    g.shot('quarry.png')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--task', default='wp32')
    parser.add_argument('--only', default='chain,slots,icon,multi')
    args = parser.parse_args()
    if args.task != 'wp32' or os.environ.get('BC_TASK') != args.task:
        raise SystemExit('仅在 bc103 的 wp32 作业中使用')
    failures = []
    for part in args.only.split(','):
        action = {'chain': chain, 'slots': slots, 'multi': multi, 'icon': icon}[part]
        target = base.EVIDENCE = E / part
        target.mkdir(parents=True, exist_ok=True)
        for f in ('client.log', 'checks.jsonl'):
            (target / f).unlink(missing_ok=True)
        with (target / 'commands.log').open('w') as log:
            g = base.Game(args.task, log)
            try:
                g.start()
                action(g)
            except (Exception, SystemExit):
                failures.append(part)
                g.say(traceback.format_exc())
                if g.running():
                    try:
                        g.shot('failure.png')
                    except (Exception, SystemExit):
                        g.say(traceback.format_exc())
            finally:
                g.quit()
                g.stop()
            for f in target.glob('*client.log'):
                bad = [line for line in f.read_text(errors='replace').splitlines()
                       if 'stopped its group' in line or re.search(r'\bERROR\b', line)]
                if bad:
                    failures.append(part)
                    g.say(str(bad[:5]))
    if failures:
        raise SystemExit('未通过 ' + ','.join(failures))


if __name__ == '__main__':
    main()
