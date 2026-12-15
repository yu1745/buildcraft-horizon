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


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--task', default='wp32')
    parser.add_argument('--only', default='slots,icon,multi')
    args = parser.parse_args()
    if args.task != 'wp32' or os.environ.get('BC_TASK') != args.task:
        raise SystemExit('仅在 bc103 的 wp32 作业中使用')
    failures = []
    for part in args.only.split(','):
        action = {'slots': slots, 'multi': multi, 'icon': icon}[part]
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
