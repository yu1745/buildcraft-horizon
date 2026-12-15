#!/usr/bin/env python3
"""独立从各场景已结束的 bc perf 文本复算三对窗口。"""
import argparse
import json
from pathlib import Path
import re
from statistics import median
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'tests'))
from wp21 import CLIENT_HOOKS, summarize_profile

SCENES = {
    'engines': '100 台引擎', 'item500': '500 物品管', 'item2000': '2000 物品管',
    'fluid500': '500 流体管', 'fluid2000': '2000 流体管', 'power500': '500 动力管',
    'power2000': '2000 动力管', 'robots': '20 台机器人', 'quarry': '采石场',
    'builder': '建造者', 'mixed': '混合场',
}


def measure(row):
    raw = row['raw']
    ticks = int(re.match(r'ticks=(\d+) running=false', raw)[1])
    hook = re.search(r'level_tick_post calls=(\d+) total_ms=([\d.]+)', raw)
    value = float(hook[2]) / ticks
    assert (ticks, int(hook[1]), value) == (row['ticks'], row['calls'], row['ms'])
    return value


def line(path, label):
    data = json.loads(path.read_text())
    empty, load = ([measure(row) for row in data[name]] for name in ('empty', 'load'))
    assert len(empty) == len(load) == 3
    assert len({row['ticks'] for row in data['empty'] + data['load']}) == 1
    diffs = [a-b for a, b in zip(load, empty)]
    assert median(diffs) == data['delta']
    peak = server = '—'
    if data['peaks']:
        assert len(data['peaks']) == 3
        name, result = max(data['peaks'], key=lambda p: p[1]['peak_ms'])
        peak = f"{name} {result['peak_ms']:.4f}"
        files = sorted(path.parent.glob(path.stem + '-*.json'))
        assert len(files) == (9 if path.stem == 'mixed' else 3), files
        summaries = [summarize_profile(f) for f in files]
        assert all(not s['dropped'] for s in summaries)
        hooks = [(row['peak_ms'], hook) for profile in summaries for hook, row in profile['hooks'].items()]
        assert max(hooks)[0] == result['peak_ms']
        ms, hook = max((ms, h) for ms, h in hooks if h not in CLIENT_HOOKS)
        server = f'{hook} {ms:.4f}'
    cells = [f"[{label}](../evidence/wp32/{path.parent.name}/{path.name})",
             str(data['empty'][0]['ticks']), f'{median(empty):.5f}', f'{median(load):.5f}',
             ' / '.join(f'{v:.5f}' for v in diffs), f'{median(diffs):.5f}', server, peak]
    return '|' + '|'.join(cells) + '|'


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('root', nargs='?', type=Path,
                        default=Path(__file__).resolve().parents[1] / 'evidence/wp32')
    root = parser.parse_args().root
    print('|场景与窗口原文|刻数|空场中位|工作中位|逐对增量|增量中位|服务端峰值|全钩子峰值|')
    print('|---|---:|---:|---:|---|---:|---|---|')
    for key, label in SCENES.items():
        # 仅完整完成该场景的计时、活动断言和末端检查后才会写入对应 JSON。
        paths = sorted(root.glob(f'perf-*/{key}.json'))
        if not paths:
            raise SystemExit(f'缺少完整场景 {key}')
        print(line(paths[-1], label))
