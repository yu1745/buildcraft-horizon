#!/usr/bin/env python3
"""WP32 集成场景，为双客户端使用独立任务及其 -peer 目录。"""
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


def dock(g):
    """原样走 WP26 place → persist 首击，复用同一站位验证纠正选中格的因果。"""
    import wp26 as r
    r.EVIDENCE = base.EVIDENCE
    r.place(g, Strict())
    station = (4, r.TOP, 4)
    for trial in range(8):
        if trial:
            # 后续强制把前一世界留在非首格，首轮保留 place 最后的实际选中格。
            g.select(8)
        prior = g.command('data get entity @s SelectedItemSlot')
        g.new_world('dock-probe-' + str(trial), sync_hand=False)
        r.setup_station(g, station, 'up')
        r.make_robot_item(g, 'miner', 60000)
        g.command('gamemode survival')
        g.wait(2)
        local = g.raw('select', r.ROBOT)
        g.wait(4)
        attempt = dict(trial=trial, prior=prior, local=local,
                       slot=g.command('data get entity @s SelectedItemSlot'),
                       server=g.command('data get entity @s SelectedItem'),
                       held=r.held_item(g), station=r.station_info(g, station))
        check('首击前本地机器人和可用站', local['held']['item'] == r.ROBOT and
              attempt['station']['state'] == 'available', attempt)
        r.aim_and_click_station(g, station, 'up', Strict(), 'dock-probe', verify_hand=False)
        g.wait(8)
        attempt.update(robots=r.robot_list(g), left=g.inventory().get(r.ROBOT, 0),
                       after=r.station_info(g, station), entities=g.entities(12, r.ROBOT_KIND))
        with (base.EVIDENCE / 'dock.jsonl').open('a') as log:
            print(json.dumps(attempt, ensure_ascii=False), file=log)
        synced = attempt['held'].get('board') == 'miner' and attempt['held'].get('energy') == '60000'
        check('手持与放置结果一致', len(attempt['robots']) == int(synced)
              and attempt['left'] == int(not synced) and
              attempt['after']['state'] == ('linked' if synced else 'available'), attempt)
        if not synced:
            g.shot(f'empty-{trial}.png')
            g.select(9)
            g.select(1)
            hand = r.held_item(g)
            check('重发选中格后同一物品', hand.get('board') == 'miner' and hand.get('energy') == '60000', hand)
            r.aim_and_click_station(g, station, 'up', Strict(), 'dock-repair')
            g.wait(8)
            robots_after = r.robot_list(g)
            check('原站放置并且只消耗一个机器人', len(robots_after) == 1 and
                  robots_after[0]['energy'] == 60000 and not g.inventory().get(r.ROBOT)
                  and r.station_info(g, station)['state'] == 'linked', robots_after)
            g.shot(f'linked-{trial}.png')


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
    reply = g.command(f'publish false {port}')
    check('本机回环端口', str(port) in str(reply), reply)
    other = base.Game(g.task + '-peer', (base.EVIDENCE / 'peer.log').open('w'))
    other.dir.mkdir(exist_ok=True)
    for name in ['horizon-mods/buildcraft.hmod', 'horizon-mods.txt', 'runtime/horizon-wasm-std.wasm', 'options.txt']:
        dest = other.dir / name
        dest.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(g.dir / name, dest)
    other.output = (base.EVIDENCE / 'peer-client.log').open('w')
    try:
        other.process = subprocess.Popen(
            [ROOT / 'scripts/run.sh', other.task, '--no-pause', '--server', f'127.0.0.1:{port}', '--name', 'Wp32Guest'],
            env=dict(os.environ, BC_WIDTH='1280', BC_HEIGHT='720'),
            stdout=other.output, stderr=subprocess.STDOUT, start_new_session=True)
        other.hdb.ready(100)
        other.hdb.loaded(100)
        g.command(f'tp Wp32Guest 1.5 {Y} 3.5')
        g.stand(0.5, Y, 2.5)
        g.wait(8)
        check('两名玩家', 'Wp32Guest' in str(g.command('list')), other.player())
        # The guest receives no operator privileges. Compare the actual
        # switch before/after a click, then repeat with the world owner.
        from PIL import Image, ImageChops
        for client, editable in [(other, False), (g, True)]:
            client.raw('command', 'bc config')
            time.sleep(12 / 20)
            client.raw('click-at', 100, 56)
            client.raw('type', 'buildcrafttransport:general/pipes/energyLossEnabled')
            time.sleep(6 / 20)
            def switch(stage):
                client.raw('scroll-at', 120, 80, 0)
                time.sleep(3 / 20)
                shot = f'{client.task}-{stage}.png'
                client.shot(shot)
                with Image.open(base.EVIDENCE / shot) as image:
                    return image.convert('RGB').crop((1000, 199, 1150, 224))
            before = switch('before')
            client.raw('click-at', 530, 106)
            after = switch('after')
            changed = ImageChops.difference(before, after).getbbox() is not None
            check('设置菜单已打开', client.raw('scroll-at', 120, 80, 0)['screen'] == 'mod', client.task)
            check('仅主机能切换服务端管道损耗', changed == editable, [client.task, changed])
            if changed:
                client.raw('click-at', 530, 106)
                time.sleep(3 / 20)
            client.raw('key escape tap')
            time.sleep(5 / 20)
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


def craft(g, item, amount=1, recipe_name=None):
    """递归合成，每次只按短缺量提供原版材料。"""
    from collections import Counter
    if count(g, item) >= amount:
        return
    if item.startswith('minecraft:'):
        g.give(item, amount - count(g, item), select=False)
        return
    ns, name = item.split(':')
    name = {'engine_stone': 'stirling_engine', 'engine_iron': 'combustion_engine'}.get(name, name)
    if item == GATE:
        name = 'plug_gate_create/clay_brick_no_modifier'
    doc = json.loads((ROOT / 'data' / ns / 'recipe' / ((recipe_name or name) + '.json')).read_text())
    assert doc['result']['id'] == item
    items = {i * 3 + j: doc['key'][key] for i, row in enumerate(doc['pattern'])
             for j, key in enumerate(row) if key != ' '} if 'pattern' in doc else dict(enumerate(doc['ingredients']))
    for i, value in items.items():
        value = value[0] if isinstance(value, list) else value
        items[i] = {'#minecraft:planks': 'minecraft:oak_planks',
                    '#minecraft:stone_tool_materials': 'minecraft:cobblestone',
                    '#minecraft:stone_crafting_materials': 'minecraft:cobblestone'}.get(value, value)
    while count(g, item) < amount:
        # 高阶齿轮会消耗本配方也要用的低阶齿轮，按实际库存重新补齐。
        required = Counter(items.values())
        for _ in range(len(required) + 1):
            missing = [(key, n) for key, n in required.items() if count(g, key) < n]
            if not missing:
                break
            for ingredient, number in reversed(missing):
                craft(g, ingredient, number)
        assert all(count(g, key) >= n for key, n in required.items()), required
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


def coal(g, pos, n=4, fuel='minecraft:coal'):
    craft(g, fuel, n)
    g.stand(pos[0] + .5, Y, pos[2] - 2.5)
    g.aim(pos, 'north')
    g.raw('interact', *pos, 'north')
    g.wait(4)
    slot_click(g, inventory_slot(g, fuel))
    x, y, _, _ = g.ui()['slot-300']['bounds']
    g.raw('click-at', x + 8, y + 8)
    g.wait(4)
    stack = g.ui()['slot-300'].get('stack')
    check('燃料槽入料', stack and stack['item'] == fuel and stack['count'] == n, stack)
    g.raw('close')
    g.wait(3)


class SurvivalGame(base.Game):
    def stand(self, x, y, z):
        # 客户端瞬移穿过刚放的管道会被服务端以 moved wrongly 回滚。
        self.command(f'tp @s {x} {y} {z}')
        self.wait(3)
        actual = self.player()['position']
        assert math.dist(actual, [x, y, z]) < .6, actual


def residue(g):
    """Supply two runtime-registered residue buckets and craft both uses in survival."""
    g.raw('open', 'Wp32-residue-' + str(os.getpid()), 0, 'survival', timeout=120)
    g.hdb.loaded(300)
    check('生存工作台', g.status()['gamemode'] == 'survival', g.status()['gamemode'])
    g.raw('fill', -12, Y - 1, 0, -4, Y - 1, 9, 'minecraft:stone')
    g.set(*TABLE, 'minecraft:crafting_table')
    g.raw('select', 9)
    g.raw('select', 1)
    for result, recipe in [('buildcraftfactory:water_gel', None),
                           ('buildcrafttransport:waterproof', 'residue_to_waterproof')]:
        g.give('buildcraftenergy:oil_residue_bucket', 1, select=False)
        craft(g, result, recipe_name=recipe)
    g.raw('open-inventory')
    g.wait(5)
    g.shot('residue-products.png')
    g.raw('close')


def chain(g, start_at_oil=False, start_at_board=False, start_at_chips=False):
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
    if start_at_chips:
        return chipset_batch(g, fixture=True)
    if start_at_board:
        return board_job(g, fixture=True)
    if start_at_oil:
        return refinery(g)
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
    area = wp22.area_of(g.bc('marker', 6, Y, 0))
    check('三标记连接', area and area[:2] == ([0, Y, 0], [6, Y, 4]) and len(area[2]) == 3, area)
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
    refinery(g)
    chipset_batch(g)
    board_job(g)


def use_face(g, pos, item, side):
    z_offset = 2 if side == 'south' else -2
    g.stand(pos[0] + .5, pos[1], pos[2] + .5 + z_offset)
    select(g, item)
    if side == 'south' and g.block(*pos) in (PROGRAM, INTEGRATE):
        # 编程台、集成台不到一格高。直接瞄准南侧面，仍核对实际面和方块。
        g.look_at((pos[0] + .5, pos[1] + .25, pos[2] + 1))
        g.wait(2)
        hit = (g.status().get('looking_at') or {}).get('block') or {}
    else:
        hit = g.aim(pos, side)
    check('交互准星', hit.get('pos') == list(pos) and hit['face'] == side, hit)
    g.click()
    g.wait(4)


def refinery(g):
    import wp07
    import wp17
    import wp22
    base.EVIDENCE = E / 'chain'
    pump, dist = (12, Y, 8), (13, Y, 8)
    oil = 'buildcraftenergy:oil'
    gas = 'buildcraftenergy:fuel_gaseous'
    heavy = 'buildcraftenergy:oil_heavy'
    for pos, name in [(dist, 'distiller'), (pump, 'pump')]:
        item = 'buildcraftfactory:' + name
        craft(g, item)
        place(g, pos, item, item)
    # 单格封闭油穴。玩家合成的泵和相邻蒸馏器之间没有调试搬运。
    g.raw('fill', 11, Y-3, 7, 13, Y-2, 9, 'minecraft:stone')
    g.set(12, Y-2, 8, oil)
    g.set(12, Y-1, 8, 'minecraft:air')
    for x in (12, 13):
        craft(g, STIRLING)
        p = x, Y, 7
        place(g, p, STIRLING, 'facing=south', -1)
        coal(g, p, 4)
    g.set(12, Y, 6, 'minecraft:redstone_block')
    for _ in range(120):
        tanks = wp17.contents(g, dist)[0]
        if tanks.get('in', (None, 0))[1] == 1000:
            break
        g.wait(5)
    check('油穴排空，蒸馏器收到一桶原油', tanks.get('in') == (oil, 1000, 4000)
          and g.block(12, Y-2, 8) == 'minecraft:air', [tanks, g.block(12, Y-2, 8)])
    g.set(12, Y, 6, 'minecraft:air')
    g.set(13, Y, 6, 'minecraft:redstone_block')
    iron = 'buildcraftenergy:engine_iron'
    laser = 'buildcraftsilicon:laser'
    assembly = 'buildcraftsilicon:assembly_table'
    for item in (iron, laser, assembly):
        craft(g, item)
    ray, motor, table, box = (18, Y, 7), (18, Y, 6), (18, Y, 10), (19, Y, 10)
    place(g, ray, laser, 'facing=south')
    place(g, motor, iron, 'facing=south', -1)
    place(g, table, assembly, assembly)
    g.set(*box, 'minecraft:chest')
    for _ in range(600):
        tanks = wp17.contents(g, dist)[0]
        if tanks.get('gasOut', (None, 0))[1] == 2000:
            break
        g.wait(10)
    check('蒸馏 125 批的三罐物料平衡', tanks['in'][1] == 0 and
          tanks['gasOut'] == (gas, 2000, 4000) and tanks['liquidOut'] == (heavy, 375, 4000), tanks)
    g.shot('refinery.png')
    bucket = 'minecraft:bucket'
    craft(g, bucket)
    use_face(g, dist, bucket, 'south')
    check('取一桶气态燃料', count(g, gas+'_bucket') == 1 and
          wp17.contents(g, dist)[0]['gasOut'][1] == 1000, g.raw('inventory')['counts'])
    use_face(g, motor, gas+'_bucket', 'north')
    ice = wp07.engine(g, motor)
    check('内燃机实收一桶燃料', ice['fuel_id'] == gas and ice['fuel_amount'] == 1000
          and count(g, bucket) == 1, ice)
    craft(g, 'minecraft:water_bucket')
    use_face(g, motor, 'minecraft:water_bucket', 'north')
    check('内燃机实收一桶冷却水', wp07.engine(g, motor)['coolant_amount'] == 1000, wp07.engine(g, motor))
    craft(g, 'minecraft:redstone')
    use_face(g, table, 'minecraft:redstone', 'south')
    slot, _ = base.slot_with_item(g, 'minecraft:redstone')
    base.click_widget(g, slot, 'slot-300')
    x, y, _, _ = g.ui()['slot-300']['bounds']
    g.raw('click-at', x + 116, y + 8)
    g.wait(5)
    state = g.bc('silicon', 'state', *table)
    check('组装台选择红石芯片', 'assembly/redstone_chipset:3' in state and 'target=10000000000' in state, state)
    g.shot('assembly.png')
    base.close_menu(g)
    g.set(18, Y, 5, 'minecraft:redstone_block')
    for _ in range(480):
        result = wp22.counts(g, box)
        if result:
            break
        g.wait(10)
    ice = wp07.engine(g, motor)
    check('燃料消耗并向激光器输出至少一万 MJ', ice['fuel_amount'] < 1000 and
          ice['gen'] >= ice['pushed'] >= 10_000_000_000, ice)
    check('激光组装入箱一个芯片', result == {'buildcraftsilicon:redstone_chipset/red': 1}, result)
    craft(g, GATE)
    p = (15, Y, 14)
    craft(g, STONE)
    place(g, p, STONE, 'kind=stone_item')
    g.stand(15.5, Y, 16.5)
    select(g, GATE)
    point(g, p, face_point(p, 'south'))
    g.click()
    g.wait(4)
    rule = g.bc('gate', *p, 'south')
    check('安装一扇砖门', count(g, GATE) == 0 and 'plug=true' in g.block(*p) and rule.startswith('clay_brick_and_no_modifier '), rule)
    g.shot('gate.png')


BOARD = 'buildcraftrobotics:redstone_board'
ROBOT = 'buildcraftrobotics:robot'
PROGRAM = 'buildcraftsilicon:programming_table'
INTEGRATE = 'buildcraftsilicon:integration_table'
LASER = 'buildcraftsilicon:laser'
POWER = 'buildcrafttransport:wood_power'


def machine_input(g, item, dst, n=1):
    import wp28
    source = wp28.find(g, item)
    check('入槽数量 ' + item, source['stack']['count'] == n, source)
    wp28.click(g, source)
    base.click_widget(g, 'slot-' + str(dst))
    stack = g.ui()['slot-' + str(dst)].get('stack') or {}
    check('机器收到 ' + item, stack.get('item') == item and stack['count'] == n, stack)


def machine_output(g, src, item):
    widget = 'slot-' + str(src)
    stack = g.ui()[widget].get('stack') or {}
    check('机器产出 ' + item, stack.get('item') == item and stack['count'] == 1, stack)
    g.raw('key', 'shift', 'down')
    base.click_widget(g, widget)
    g.raw('key', 'shift', 'up')
    check('实际取出 ' + item, not g.ui()[widget].get('stack'), g.ui()[widget])
    base.close_menu(g)
    check('背包收到 ' + item, count(g, item) == 1, g.raw('inventory')['counts'])


def gametime(g):
    for line in g.command('time query gametime'):
        match = re.search(r'The game time is (\d+)', line)
        if match:
            return int(match[1])
    return None


def run_machines(g, ticks, ready):
    # 长时间无上限 sprint 会让集成端掉线。限速运行并用游戏刻校验，
    # 只改变每秒刻数，原料、燃料、配方、能耗和各机每刻上限均不改动。
    before = gametime(g)
    assert before is not None, '无法读取加速前游戏时间'
    reply = g.command('tick rate 200')
    try:
        assert reply and '200' in reply[0], reply
        deadline = time.monotonic() + 1200
        while time.monotonic() < deadline:
            time.sleep(2 if ticks < 10000 else 10)
            now = gametime(g)
            if g.stopped_groups():
                raise AssertionError('加速时停组')
            if now is not None and (ready() or now - before >= ticks):
                return
        raise AssertionError('未能读取到结束刻')
    finally:
        g.command('tick rate 20')


def wait_output(g, pos, slot, item, ticks):
    def ready():
        # 原版 container 对模组菜单仅返回非空栈。按服务端能力的真实槽号取出。
        data = g.bc('inv', 'dump', *pos)
        raw = data.split(f' {slot}:', 1)[1]
        if not raw.startswith('{'):
            return False
        stack, _ = json.JSONDecoder().raw_decode(raw)
        return stack.get('id') == item and stack.get('count') == 1
    run_machines(g, ticks, ready)
    check('加工完成 ' + item, ready(), [g.slots(pos), g.bc('silicon', 'state', *pos)])


def chipset_batch(g, fixture=False):
    """保存四个配方，一次投料，核对从组装台进入相邻箱子的全部产物。"""
    import wp22
    table, chest = (18, Y, 10), (19, Y, 10)
    if fixture:
        g.set(*table, 'buildcraftsilicon:assembly_table')
        g.set(*chest, 'minecraft:chest')
        g.raw('container', *chest, 'buildcraftsilicon:redstone_chipset/red', 1)
    else:
        for x, z in [(-10, 9), (1, -2), (13, 6), (18, 5)]:
            g.set(x, Y, z, 'minecraft:air')
    for x in (16, 17, 19, 20):
        if fixture:
            g.give(LASER, select=False)
            g.give(STIRLING, select=False)
        else:
            craft(g, LASER)
            craft(g, STIRLING)
        place(g, (x, Y, 7), LASER, 'facing=south')
        place(g, (x, Y, 6), STIRLING, 'facing=south', -1)
        coal(g, (x, Y, 6), 8, 'minecraft:coal_block')
    ingredients = {'redstone': 4, 'diamond': 2, 'iron_ingot': 1, 'gold_ingot': 1, 'redstone_block': 1}
    for key, n in ingredients.items():
        craft(g, 'minecraft:' + key, n)
    use_face(g, table, 'minecraft:redstone', 'south')

    def toggle(recipe):
        state = g.bc('silicon', 'state', *table)
        entries = re.findall(r'assembly/([^:]+):[0-3]', state)
        assert recipe in entries, state
        index = entries.index(recipe)
        x, y, _, _ = g.ui()['slot-300']['bounds']
        base.click_at(g, x + 116 + 18*(index % 3), y + 8 + 18*(index // 3))
        return g.bc('silicon', 'state', *table)

    if not fixture:
        state = toggle('redstone_chipset')
        check('取消已完成的单红石配方', 'redstone_chipset:1' not in state, state)
    for i, (key, n) in enumerate(ingredients.items()):
        machine_input(g, 'minecraft:' + key, 300+i, n)
    for recipe in ('diamond_chipset', 'iron_chipset', 'gold_chipset', 'redstone_crystal'):
        state = toggle(recipe)
        check('选中组装配方 ' + recipe, re.search('assembly/' + recipe + ':[23]', state), state)
    g.shot('batch.png')
    base.close_menu(g)
    for x in (16, 17, 19, 20):
        g.set(x, Y, 5, 'minecraft:redstone_block')
    expected = {'buildcraftsilicon:redstone_chipset/'+k: n for k,n in
                [('red', 1), ('diamond', 2), ('iron', 1), ('gold', 1)]}
    expected['buildcraftsilicon:redstone_crystal'] = 1
    def ready():
        actual = wp22.counts(g, chest)
        g.say(f"组装进度 {actual} {g.bc('silicon', 'state', *table)}")
        return actual == expected
    run_machines(g, 140000, ready)
    actual = wp22.counts(g, chest)
    check('六件组装产物数量精确', actual == expected, actual)
    check('组装台原料耗尽', not wp22.counts(g, table), g.slots(table))
    g.stand(19.5, Y, 12.5)
    point(g, chest, (19.5, Y+.5, 10.5))
    g.click()
    g.wait(4)
    for s in g.raw('screen')['slots']:
        if s['slot'] >= 300 and s.get('item') in expected:
            slot_click(g, s['slot'], 'shift')
    base.close_menu(g)
    got = {k: count(g, k) for k in expected}
    check('从箱中实收六件组装产物', not wp22.counts(g, chest) and got == expected, got)


def board_job(g, fixture=False):
    import wp26 as r
    import wp28 as z
    import wp22
    base.EVIDENCE = E / 'chain'
    programmer, integration = (16, Y, 10), (17, Y, 10)
    planner, station = (4, Y, 19), (1, Y, 18)
    ray, engine = (17, Y, 7), (17, Y, 6)
    if fixture:
        # 专项只检查装板后的流程，正式 chain 必须逐件合成。
        for item in (PROGRAM, INTEGRATE, ROBOT, r.STATION_ITEM, z.PLAN, LASER, POWER, BOARD, z.MAP):
            g.give(item, select=False)
        g.give(STIRLING, 2, select=False)
        place(g, ray, LASER, 'facing=south')
        place(g, engine, STIRLING, 'facing=south', -1)
        coal(g, engine, 8)
    else:
        for item in (PROGRAM, INTEGRATE, ROBOT, r.STATION_ITEM, z.PLAN, POWER, BOARD, z.MAP, STIRLING):
            craft(g, item)
    for pos, item in [(programmer, PROGRAM), (integration, INTEGRATE), (planner, z.PLAN)]:
        place(g, pos, item, item)
    use_face(g, programmer, BOARD, 'south')
    machine_input(g, BOARD, 300)
    # 按能耗、键名排序的编程台第十个选项是伐木板。
    x, y, _, _ = g.ui()['slot-300']['bounds']
    base.click_at(g, x + 43 + 3*18, y + 18 + 8)
    state = g.bc('silicon', 'state', *programmer)
    check('伐木板编程需求 3200 MJ', 'recipe=lumberjack' in state and 'target=3200000000' in state, state)
    g.shot('program.png')
    base.close_menu(g)
    g.set(17, Y, 5, 'minecraft:redstone_block')
    wait_output(g, programmer, 1, BOARD, 5000)
    use_face(g, programmer, ROBOT, 'south')
    machine_output(g, 301, BOARD)
    use_face(g, integration, ROBOT, 'south')
    machine_input(g, ROBOT, 300)
    machine_input(g, BOARD, 304)
    state = g.bc('silicon', 'state', *integration)
    check('机器人装板需求 5000 MJ', 'target=5000000000' in state, state)
    base.close_menu(g)
    wait_output(g, integration, 9, ROBOT, 7000)
    # 空白地图会优先记录方块坐标并消费右击，开菜单时手持引擎。
    use_face(g, integration, STIRLING, 'south')
    g.shot('integrated.png')
    machine_output(g, 309, ROBOT)
    select(g, ROBOT)
    hand = r.held_item(g)
    check('伐木机器人初始电量', hand.get('board') == 'lumberjack' and hand.get('energy') == '20000', hand)

    use_face(g, planner, STIRLING, 'south')
    z.drag(g, (5, 4), (9, 6))
    zones = z.zones(g, 1, planner)
    check('规划器选中十五格', zones == {0: {(x, zz) for x in range(5, 10) for zz in range(20, 23)}}, str(zones))
    machine_input(g, z.MAP, 300)
    g.wait(122)
    g.shot('zone.png')
    machine_output(g, 301, z.MAP)
    select(g, z.MAP)
    result = g.bc('map')
    check('制成区域地图', 'zone' in result, result)
    place(g, station, POWER, 'kind=wood_power')
    motor = (1, Y, 17)
    place(g, motor, STIRLING, 'facing=south', -1)
    # 北侧引擎比西侧箱子先收到卸货请求。留一块煤占住槽，避免把原木当燃料。
    coal(g, motor, 2)
    chest = (0, Y, 18)
    g.set(*chest, 'minecraft:chest')
    g.raw('container', *chest, 'minecraft:iron_axe', 1)
    for item in (r.STATION_ITEM, ROBOT, z.MAP):
        g.stand(3.5, Y, 18.5)
        select(g, item)
        point(g, station, r.station_click_point(station) if item != z.MAP else (1.5, Y+.5, 18.5))
        g.click()
        g.wait(5)
        if item == r.STATION_ITEM:
            status = r.station_info(g, station)
            check('安装停靠站', not count(g, item) and status['state'] == 'available', status)
        if item == ROBOT:
            robots_here = r.robot_list(g)
            check('停靠一台伐木机器人', not count(g, item) and len(robots_here) == 1 and
                  robots_here[0]['board'] == 'lumberjack' and robots_here[0]['dock'] != 'none', robots_here)
            rid = int(robots_here[0]['id'])
    job = z.ai(g, rid)
    check('站点写入工作范围', job.get('area') == f'5,{Y-7},20:9,{Y+9},22', job)
    g.set(1, Y, 16, 'minecraft:redstone_block')
    for _ in range(130):
        g.wait(10)
        unit = r.robot_by_id(g, rid)
        if unit['energy'] > 25000:
            break
    check('动力管和站点充电', unit['energy'] > 25000, unit)
    outside, inside = (3, Y+1, 19), (8, Y+1, 21)
    log = 'minecraft:oak_log'
    for pos in (outside, inside):
        g.set(*pos, log)
    for _ in range(100):
        g.wait(4)
        contents = wp22.counts(g, chest)
        if contents.get(log):
            break
    diagnostics = [contents, z.ai(g, rid), r.cargo_of(g, rid), r.robot_by_id(g, rid),
                   g.bc('inv', 'dump', *motor), g.slots(motor)]
    g.say('卸货后箱子、任务、货舱、机器人、北侧燃料槽 ' + str(diagnostics))
    check('北侧燃料槽保留一块煤，货舱无原木', wp22.counts(g, motor) == {'minecraft:coal': 1}
          and 'oak_log' not in diagnostics[2], diagnostics)
    check('区外原木保留，区内砍伐并交货一件', g.block(*outside).startswith(log) and
          g.block(*inside) == 'minecraft:air' and contents.get(log) == 1, diagnostics)
    g.shot('job.png')


class Strict:
    def that(self, label, ok, detail=None):
        check(label, ok, detail)


def window(g, ticks):
    assert g.bc('perf', ticks) == f'profiling {ticks} ticks'
    g.wait(ticks + 4)
    # 只读同一份已结束的报告。空 chat 时保留原始回复，不重开或挑选窗口。
    for _ in range(3):
        reply = g.raw('command', 'bc perf')['chat']
        if reply or g.stopped_groups():
            break
    assert reply, '计时报告没有返回'
    line = reply[0]
    match = re.search(r'level_tick_post calls=(\d+) total_ms=([\d.]+)', line)
    assert match and line.startswith(f'ticks={ticks} running=false'), line
    return dict(raw=line, ticks=ticks, calls=int(match[1]), ms=float(match[2]) / ticks)


def engines(g, y):
    import wp11
    for z in range(10):
        g.raw('fill', 0, y, z, 18, y, z, 'minecraft:redstone_block')
        for x in range(0, 20, 2):
            g.raw('setblock', x, y+1, z, 'buildcraftcore:engine[type=wood,facing=up]')
            g.raw('setblock', x, y+2, z, 'buildcraftcompat:mj_converter')
    g.wait(30)
    amounts = [wp11.converter(g, (x, y+2, 0))['fe'] for x in range(0, 20, 2)]
    check('100 台引擎供能，抽查首行十台', all(x > 0 for x in amounts), amounts)


def network(g, kind, n, floor, defer=False):
    import wp10
    import wp11
    tier = n // 500
    ys = range(floor, floor + tier * 3, 3)
    if kind == 'item':
        rings = [(8*x, y, 6*z) for y in ys for x in range(5) for z in range(5)]
        for x, y, z in rings:
            for z0 in (z, z+4):
                g.raw('fill', x, y, z0, x+6, y, z0, STONE_PIPE)
            for x0 in (x, x+6):
                g.raw('fill', x0, y, z+1, x0, y, z+3, STONE_PIPE)
        g.wait(40)
        for x, y, z in rings:
            assert 'injected' in g.bc('inject', x, y, z, 'up', 40, 'minecraft:gold_ingot', 10)
        g.wait(10)
        def verify():
            stats = g.bc('stats')
            check('物品环总量及掉落', f'pipes={n} items={2*n} ' in stats and ' dropped=0 ' in stats, stats)
        verify()
        return verify
    fluid = kind == 'fluid'
    rows = [(y, z) for y in ys for z in range(0, 50, 2)]
    for index, (y, z) in enumerate(rows):
        g.raw('fill', 0, y, z, 19, y, z, wp11.pipe('cobblestone_fluid' if fluid else 'cobblestone_power'))
        g.raw('setblock', 20, y, z, wp10.TANK if fluid else wp11.CONVERTER)
        # getblock 是服务端读数，block 读取本地。防止客户端尚未收到前批方块就开始注水。
        if fluid and (index + 1) % 5 == 0:
            end = (20, y, z)
            server = g.block(*end)
            for _ in range(60):
                local = g.raw('block', *end)['state']
                if local == server or g.stopped_groups():
                    break
                g.wait(1)
            check('流体排末端同步 ' + str(end), local == server and wp10.TANK in local, [local, server])
    g.wait(40)
    stats = g.bc('fpipe' if fluid else 'ppipe', 'stats')
    check('管数 ' + kind, f'pipes={n} ' in stats, stats)
    if fluid:
        # tick freeze 期间 level_tick_post 仍会执行。逐排注水，在相邻管
        # 首次转移前完成同排七处装填，末排的供水也会持续到最后一个窗口。
        for y, z in rows:
            for x in (0, 4, 8, 12, 16, 18, 19):
                answer = g.bc('fpipe', 'seed', x, y, z, 'water', 1000)
                assert 'seeded 1000 mB' in answer, (x, y, z, answer)
        def verify():
            stats = g.bc('fpipe', 'stats')
            amounts = [wp10.tank(g, (20, y, z))['amount'] for y, z in rows]
            check('各排末端储罐收到水', all(x > 0 for x in amounts), [stats, amounts])
    elif defer:
        return
    else:
        load = g.bc('ppipe', 'load', 0, floor, 0, 0, ys[-1], 48, 'west', 100, 249)
        check('每排独立动力源', f'count={len(rows)} ' in load, load)
        g.wait(32)
        def verify():
            amounts = [wp11.converter(g, (20, y, z))['fe'] for y, z in rows]
            check('各排末端收到动力', all(x > 0 for x in amounts), amounts)
    return verify


def robots(g):
    import wp26
    for x in range(-9, 11):
        p = x, 201, 1
        g.raw('setblock', x, 200, 1, 'minecraft:barrel')
        g.raw('setblock', *p, wp26.PIPE)
        g.bc('plug', *p, 'up', wp26.STATION)
        rid = wp26.spawn(g, (x, 202, 1), 'lumberjack', 100000)
        g.bc('robot', 'dock', rid, *p, 'up')
        g.bc('robot', 'area', rid, x, 202, 1, x, 202, 20)
    g.wait(20)


def start_robots(g):
    import wp26
    g.raw('fill', -9, 202, 19, 10, 202, 20, 'minecraft:oak_log')
    for x in range(-9, 11):
        g.raw('container', x, 200, 1, 'minecraft:iron_axe', 1)
    for _ in range(30):
        g.wait(3)
        active = wp26.robot_list(g)
        if len(active) == 20 and all(r['dock'] == 'none' for r in active):
            break
    check('20 台机器人同时离站耗能', len(active) == 20 and all(
        r['dock'] == 'none' and r['energy'] < 100000 for r in active), active)


def builder(g, mixed):
    at = (-14, Y, 0) if mixed else (0, Y, 2)
    table = (10, Y, 18)
    g.command(f'fill 10 {Y} 0 25 {Y+15} 15 minecraft:stone')
    base.make_architect(g, table)
    g.command(f'data merge block 10 {Y} 18 {{Min:[I;10,{Y},0],Max:[I;25,{Y+15},15],Valid:1b,MarkerBox:0b}}')
    g.wait(4)
    g.empty_hand()
    assert base.scan_one(g, table, timeout=120) is not None
    base.click_widget(g, 'slot-301', 'slot-0')
    base.close_menu(g)
    g.command(f'fill 10 {Y} 0 25 {Y+15} 15 minecraft:air')
    g.set(*table, 'minecraft:air')
    face = base.place_builder(g, at, 'south')
    base.open_builder(g, at, face)
    slot, _ = base.slot_with_item(g, base.BLUEPRINT)
    base.click_widget(g, slot, 'slot-300')
    base.close_menu(g)
    g.wait(8)
    base.charge_full(g, at)
    for _ in range(120):
        g.wait(2)
        state = base.builder_state(g, at)
        if state.get('unknown') == '0':
            break
    check('建造者已扫描蓝图', state.get('cells') == '4096' and state.get('unknown') == '0', state)
    return at


def perf(g, only=None):
    import wp22
    base.EVIDENCE = E / 'perf'
    base.EVIDENCE.mkdir(exist_ok=True)
    scenes = ['engines', 'item500', 'item2000', 'fluid500', 'fluid2000',
              'power500', 'power2000', 'robots', 'quarry', 'builder', 'mixed']
    errors = []
    for name in only or scenes:
        try:
            g.new_world('wp32-' + name)
            g.command('gamerule minecraft:random_tick_speed 0')
            g.command('gamerule minecraft:mob_drops false')
            g.command('kill @e[type=!minecraft:player]')
            g.raw('options-set', 'maxFps', 60)
            g.stand(12.5, Y, 13.5)
            g.raw('camera', 'pose', 12, Y+15, 13, 0, -60)
            g.wait(40)
            ticks = 30 if name.startswith('fluid') or name in ('robots', 'builder', 'mixed') else 60
            record = dict(empty=[window(g, ticks) for _ in range(3)], load=[], peaks=[])
            verify = None
            if name in ('builder', 'mixed'):
                # 先扫描再清除蓝图样板，避免覆盖采石场的框架。
                g.raw('camera', 'off')
                at = builder(g, name == 'mixed')
                g.raw('camera', 'pose', 12, Y+15, 13, 0, -60)
            if name in ('quarry', 'mixed'):
                g.raw('camera', 'off')
                g.command(f'fill 0 {Y-5} 0 31 {Y-2} 31 minecraft:stone')
                wp22.mark(g, Strict(), 32, 32)
                wp22.machine(g, Strict())
                g.set(*wp22.BOX, 'minecraft:chest')
                g.raw('camera', 'pose', 12, Y+15, 13, 0, -60)
            if name == 'mixed':
                network(g, 'item', 500, Y+30)
                network(g, 'power', 500, Y+36, defer=True)
            if name in ('engines', 'mixed'):
                engines(g, Y+24)
            if name.startswith(('item', 'fluid', 'power')):
                kind, n = re.fullmatch(r'(item|fluid|power)(\d+)', name).groups()
                verify = network(g, kind, int(n), Y+1)
            if name in ('robots', 'mixed'):
                robots(g)
            if name in ('quarry', 'mixed'):
                wp22.power(g)
                wp22.wait_state(g, lambda v: v.get('phase') == 2 and v.get('mined', 0) > 0, 900)
            if name == 'mixed':
                verify = network(g, 'fluid', 500, Y+33)
                feed = g.bc('ppipe', 'load', 0, Y+36, 0, 0, Y+36, 48, 'west', 100, 249)
                check('混合场动力源', 'count=25 ' in feed, feed)
            if name in ('robots', 'mixed'):
                start_robots(g)
            if name in ('builder', 'mixed'):
                base.supply(g, at, 'minecraft:stone', 1728)
            for index in range(3):
                if name == 'mixed' and index > 0:
                    # 混合场两窗之间另有原生峰值采样。给每排末端管补半桶，
                    # 在计时开始前完成，按刷新计数验证每窗确有流动。
                    for z in range(0, 50, 2):
                        answer = g.bc('fpipe', 'seed', 19, Y+33, z, 'water', 500)
                        assert 'seeded 500 mB' in answer, (z, answer)
                if name in ('builder', 'mixed'):
                    base.charge_full(g, at)
                    before = int(base.builder_state(g, at)['placed'])
                if name in ('quarry', 'mixed'):
                    mined = wp22.state(g)['mined']
                def fluid_activity():
                    stats = g.bc('fpipe', 'stats')
                    return int(re.search(r'flushes=(\d+)', stats)[1])
                fluid = name.startswith('fluid') or name == 'mixed'
                if fluid:
                    start_writes = fluid_activity()
                record['load'].append(window(g, ticks))
                if fluid:
                    writes = fluid_activity() - start_writes
                    check('本窗管内流体有实际变化', writes > 0, writes)
                if name in ('quarry', 'builder', 'mixed'):
                    # 混合场单帧上千次方块绘制，4096 条线程缓冲拆为三段，各测一刻。
                    peaks = []
                    for segment in range(3 if name == 'mixed' else 1):
                        start = base.profile_start(g)
                        g.wait(1 if name == 'mixed' else 3)
                        profile = base.profile_stop(g, f'{name}-{index}-{segment}.json', start)
                        peak = base.slowest_hook(profile)
                        check('峰值采样完整', profile['dropped'] == 0 and peak[1]['peak_ms'] < 100,
                              [peak, profile['dropped']])
                        peaks.append(peak)
                    record['peaks'].append(max(peaks, key=lambda p: p[1]['peak_ms']))
                if name in ('builder', 'mixed'):
                    after = int(base.builder_state(g, at)['placed'])
                    check('建造者采样期间放置', after > before, [before, after])
                if name in ('quarry', 'mixed'):
                    after = wp22.state(g)['mined']
                    check('采石场采样期间挖掘', after > mined, [mined, after])
            if verify:
                verify()
            if name == 'mixed':
                import wp11
                fe = [wp11.converter(g, (20, Y+36, z))['fe'] for z in range(0, 50, 2)]
                check('混合场各排末端收到动力', all(value > 0 for value in fe), fe)
            record['delta'] = statistics.median(a['ms'] - b['ms'] for a, b in zip(record['load'], record['empty']))
            (base.EVIDENCE / (name + '.json')).write_text(json.dumps(record, indent=2))
            g.say(f"{name} 三窗增量 {record['delta']:.6f} ms/tick")
        except (Exception, SystemExit):
            errors.append(name)
            g.say(traceback.format_exc())
            if g.stopped_groups():
                raise
            g.shot(name + '-failure.png')
    if errors:
        raise AssertionError(errors)


def awards(g):
    import wp08
    g.new_world('wp32-awards')
    g.command('gamemode survival')
    g.wait(5)
    prefix = 'buildcrafttransport:'
    oil = 'buildcraftenergy:oil'
    results = {}

    def expect(ident, expected=True):
        text = '\n'.join(g.command('bc advancement'))
        found = '"' + ident + '"' in text
        results[ident] = found
        check(('已触发 ' if expected else '尚未触发 ') + ident, found == expected, text)

    # 先看水平边界外一格，再进到 12 格内。最后本人进入油中。
    g.stand(0.5, Y, 0.5)
    g.raw('fill', 12, Y, -1, 14, Y, 1, 'minecraft:stone')
    g.set(13, Y, 0, oil)
    g.set(13, Y+1, 0, 'minecraft:stone')
    g.wait(210)
    expect('buildcraftenergy:fine_riches', False)
    g.stand(1.5, Y, .5)
    g.wait(210)
    expect('buildcraftenergy:fine_riches')
    expect('buildcraftenergy:sticky_dipping', False)
    g.set(13, Y+1, 0, 'minecraft:air')
    g.stand(13.5, Y, .5)
    g.wait(5)
    expect('buildcraftenergy:sticky_dipping')

    for item, name in [('buildcraftcore:list', 'list'), ('buildcraftlib:guide', 'guide')]:
        g.give(item)
        held(g, item)
        g.raw('look', 0, -60)
        g.click()
        g.wait(5)
        expect('buildcraftcore:' + name)
        g.raw('key', 'escape', 'tap')
        g.wait(4)
    g.command('clear')
    g.wait(4)
    diamond = prefix + 'diamond_item'
    g.give(diamond)
    pos = (5, Y, 6)
    place(g, pos, diamond, 'kind=diamond_item')
    g.give('minecraft:iron_ingot')
    g.stand(5.5, Y, 8.5)
    point(g, pos, (5.5, Y+.5, 6.5))
    g.click()
    g.wait(5)
    src, _ = base.slot_with_item(g, 'minecraft:iron_ingot')
    base.click_widget(g, src)
    for i in range(7):
        base.click_at(g, 232+16+i*18, 67+26)
        if i == 5:
            expect(prefix + 'too_many_pipe_filters', False)
    g.shot('filters.png')
    expect(prefix + 'too_many_pipe_filters')
    base.click_widget(g, src)
    base.close_menu(g)
    g.command('clear')
    g.wait(4)
    pos = (12, Y, 4)
    g.set(*pos, STONE_PIPE)
    g.give(wp08.RED_WIRE, 3)
    for i, z in enumerate((.7, .3)):
        g.stand(12.9, Y, 7.5 if i == 0 else 1.5)
        held(g, wp08.RED_WIRE)
        point(g, pos, wp08.top_point(pos, .7, z))
        g.click()
        g.wait(6)
        expect(prefix + 'logic_transportation', i == 1)
    definition = ROOT/'data/buildcrafttransport/advancement/colorful_electricial.json'
    items = json.loads(definition.read_text())['criteria']['has_all_wire_colors']['conditions']['items']
    for row in items:
        if row['items'] != wp08.RED_WIRE:
            g.give(row['items'], select=False)
    expect(prefix + 'colorful_electricial')
    check('七项新增进度全部完成', len(results) == 7 and all(results.values()), results)


def filler_profile(g):
    import wp23
    wp23.OUT = base.EVIDENCE
    wp23.perf(g, Strict(), diagnose=True)


def quarry_profile(g):
    import wp22
    target = E / 'quarry_profile'
    wp22.E = base.EVIDENCE = target
    try:
        wp22.perf(g, Strict(), diagnose=True)
    finally:
        rows = {}
        for path in sorted(target.glob('*.txt')):
            report = path.read_text().strip()
            cost = base.server_tick_cost(report)
            hooks = cost['all_hooks']
            hud = hooks.get('gui_render_post', {}).get('total_ms', 0) / cost['ticks']
            rows[path.stem] = dict(raw=report, server=cost['ms_per_tick'], hud=hud,
                                   old=cost['ms_per_tick'] + hud, hooks=hooks)
        (target / 'windows.json').write_text(json.dumps(rows, indent=2))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--task', default='wp32')
    parser.add_argument('--only', default='chain,perf,slots,icon,multi')
    parser.add_argument('--scenes', help='仅测指定的性能场景，逗号分隔')
    args = parser.parse_args()
    if os.environ.get('BC_TASK') != args.task:
        raise SystemExit('须以 BC_TASK 明确指定同名独立测试目录')
    os.environ['HORIZON_TEST_LOOPBACK'] = '1'
    failures = []
    for part in args.only.split(','):
        action = {'residue': residue, 'filler_profile': filler_profile, 'awards': awards, 'quarry_profile': quarry_profile, 'chips': chain, 'board': chain, 'dock': dock, 'perf': perf, 'chain': chain, 'refinery': chain, 'slots': slots, 'multi': multi, 'icon': icon}[part]
        target = base.EVIDENCE = E / ('chain' if part in ('refinery', 'board', 'chips') else part)
        target.mkdir(parents=True, exist_ok=True)
        for f in ('client.log', 'checks.jsonl'):
            (target / f).unlink(missing_ok=True)
        with (target / 'commands.log').open('w') as log:
            if action == quarry_profile:
                import wp22
                base.EVIDENCE = wp22.E = target
                g = wp22.Game(args.task, log)
            elif action == dock:
                import wp26
                wp26.EVIDENCE = target
                g = wp26.Game(args.task, log)
            else:
                g = (SurvivalGame if action in (chain, awards, residue) else base.Game)(args.task, log)
            try:
                g.start()
                if part == 'chips':
                    chain(g, start_at_chips=True)
                elif part == 'board':
                    chain(g, start_at_board=True)
                elif part == 'refinery':
                    chain(g, start_at_oil=True)
                elif action == perf and args.scenes:
                    perf(g, args.scenes.split(','))
                else:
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
