#!/usr/bin/env python3
"""按实机套件的面板位置和 BCCE 的控件、槽位，重算 36 项截图差异。"""
import argparse
import json
from pathlib import Path
import shutil
import subprocess

ROOT = Path(__file__).resolve().parents[1]
BASE = ROOT.parent / 'ui-baseline/bcce'
# 按 manifest 顺序映射至各套件的度量文件。仅复用几何参数，不复用旧评分。
SOURCES = """
03/engine-stone-empty 07/ui-iron-empty 07/ui-fe-empty 06/ui-panel
28/list-metrics 29/cover 30/functional/configuration 30/functional/update_settings
30/functional/update_warning 30/functional/configuration 14/gui-empty 16/chute
16/auto_workbench 17/heat-gui-empty 24/assembly-active 25/charging_table
25/integration_table 25/programming_table 25/advanced_crafting_table 12/empty
09/filtered_buffer 09/pipe_diamond 09/pipe_diamond_wood 09/pipe_emzuli
20/electronic_library 20/electronic_library_legacy 20/architect 21/gui-empty
23/filler 23/filler_planner 23/replacer 28/zone_planner-metrics
28/zone_planner_legacy-metrics 28/requester-metrics 27/processor-metrics 31/pipe_propolis
""".split()


def measure(root, dest, name, source):
    rel = Path('wp' + source + '.json')
    metric = root / rel
    if not metric.exists():
        metric = ROOT / 'evidence' / rel
    geometry = json.loads(metric.read_text())
    redirect = name == 'logging_settings'
    folder = BASE / ('configuration' if redirect else name)
    capture = root / rel.parent / ('logging_settings.png' if redirect else geometry['horizon'])
    if not capture.is_file():
        return f'|{name}|未采集|—|—|—|'
    baseline = folder / geometry['baseline']
    screen = json.loads((folder / 'screen.json').read_text())
    x, y, w, h = geometry['baseline_panel']
    controls = [(a['x']-x, a['y']-y, a['width'], a['height'])
                for a in screen.get('widgets', []) if a.get('visible')]
    slots = [(a['guiX']-x, a['guiY']-y, 16, 16) for a in screen.get('slots', [])]
    def visible(rect):
        i, j, width, height = rect
        return i >= 0 and j >= 0 and width > 0 and height > 0 and i+width <= w and j+height <= h
    rects = list(dict.fromkeys(filter(visible, controls + slots)))
    kind = '控件和槽位' if controls and slots else '控件' if controls else '槽位'
    if not rects:
        kind = '面板'
    if redirect:
        kind += '（重定向）'
    out = dest / name
    out.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(capture, out / 'capture.png')
    args = [ROOT / 'tools/ui-compare', baseline, out / 'capture.png', out / 'compare.png',
            '--body', x, y, w, h, '--current-body', *geometry['horizon_panel'],
            '--extents', *geometry['extents'], '--metrics', out / 'metrics.json', '--diff', out / 'diff.png']
    for row in [(0, 0, w, h), *rects]:
        args.extend(['--rect', *row])
    subprocess.run(list(map(str, args)), check=True, stdout=subprocess.DEVNULL)
    panel, *parts = json.loads((out / 'metrics.json').read_text())['rects']
    parts = parts or [panel]
    def score(key):
        return sum(a[key]*a['pixels'] for a in parts) / sum(a['pixels'] for a in parts)
    return (f'|[{name}](../evidence/wp32/ui/{name}/diff.png)|{kind}|{score("pixel_match"):.3%}'
            f'|{score("within_8"):.3%}|{panel["pixel_match"]:.3%}|')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('captures', type=Path, help='本轮证据根，含 wp03 等子目录')
    parser.add_argument('dest', type=Path)
    args = parser.parse_args()
    screens = json.loads((BASE / 'manifest.json').read_text())['screens']
    for entry, source in zip(screens, SOURCES, strict=True):
        print(measure(args.captures, args.dest, entry['id'], source))
