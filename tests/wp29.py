#!/usr/bin/env python3
"""WP29 指南书实机验收。"""
import argparse
import wp03
from PIL import Image, ImageChops

args = argparse.ArgumentParser()
args.add_argument('--task',default='wp29')
args.add_argument('--only',default='smoke')
opt=args.parse_args()
out=wp03.EVIDENCE=wp03.ROOT/'evidence/wp29'
out.mkdir(parents=True,exist_ok=True)
log=out/'client.log'
log.write_text('')
with (out/'run.log').open('w') as stream:
    g=wp03.Game(opt.task,stream)
    try:
        g.start()
        g.new_world('wp29')
        g.command('gamerule minecraft:spawn_mobs false')
        g.raw('give buildcraftlib:guide')
        g.raw('look 0 -60')
        g.wait(2)
        g.raw('mouse right click')
        g.wait(3)
        g.status()
        def shot(name):
            return Image.open(g.shot(name+'.png')).convert('RGB').crop((300,162,634,540))
        a=shot('contents')
        g.raw('click-at 203 89')
        b=shot('gate')
        g.raw('click-at 483 276')
        c=shot('turn')
        for p,q in [(a,b),(b,c)]:
            delta=sum(1 for v in ImageChops.difference(p,q).getdata() if max(v)>20)
            print(delta)
            assert delta>3000
    finally:
        g.quit()
        assert 'stopped its group' not in log.read_text()
