#!/usr/bin/env python3
"""在 WP17 原始断言之外，核对拆除前、拆除回执和十刻后实体的实物总数。"""
import argparse
import ast
import json
from pathlib import Path

STONE = 'minecraft:stone'


def audit(summary):
    checks = {r['check']: r['detail'] for r in summary['results']}
    slots = ast.literal_eval(checks["heat drop: the start's container slot holds the stone fixture"])
    reply = checks["heat drop: breaking the start drops both sections' four tanks as 500 mB shards"]['reply']
    items = ast.literal_eval(checks["heat drop: the start's container-slot item drops with the block"])
    before = [s['count'] for s in slots if s and s['item'] == STONE]
    ground = [s['count'] for s in reply['on_ground'] if s['item'] == STONE]
    later = [count for item, count in items if item == STONE]
    print(f"拆除前 {before}，回执 {reply['drops']}，落地 {ground}，十刻后 {later}")
    assert before == [1], slots
    assert reply['ok'] and reply['block'] == 'minecraft:air', reply
    assert sum(ground) == sum(later) == reply['drops'].get(STONE) == 1, (ground, later, reply['drops'])


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('summary', type=Path, nargs='?', default=Path('evidence/wp17/summary.json'))
    audit(json.loads(parser.parse_args().summary.read_text()))
