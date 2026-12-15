"""WP15 实机验收，仅由 bc103 调度。"""
import argparse
import json
from pathlib import Path
import wp17 as api
from wp14 import info

E = api.EVIDENCE = api.ROOT / 'evidence/wp15'
PUMP = 'buildcraftfactory:pump'
TUBE = 'buildcraftfactory:tube'
TANK = 'buildcraftfactory:tank'
WATER = 'minecraft:water'
AIR = 'minecraft:air'


def power(g, p):
    x,y,z = p
    engine = x,y,z+1
    g.set(engine, api.ENGINE+'[type=creative,facing=north]')
    g.command(f'data merge block {x} {y} {z+1} {{CurrentOutputIndex:1}}')
    g.set((x,y-1,z+1),'minecraft:redstone_block')
    return engine


def smoke(g,c):
    g.new_world('wp15')
    p=(4,68,4)
    t=(5,68,4)
    q=(4,64,4)
    g.raw('fill',3,64,3,5,64,5,'minecraft:stone')
    g.set(q,WATER)
    g.set(t,TANK)
    g.set(p,PUMP)
    g.wait(5)
    c.that('断电伸管且保留水源',g.block((4,65,4))==TUBE and g.block(q).startswith(WATER))
    e=power(g,p)
    g.wait(100)
    g.shot('smoke.png')
    tank=info(g,t)
    eng=api.engine(g,e)
    mj=api.mj(g,p)
    c.that('相邻储罐收到一桶水',tank.get('fluid')==WATER and tank.get('amount')==1000,tank)
    c.that('抽完独立源为空气',g.block(q)==AIR)
    c.that('引擎付出等于余电加一桶做功',mj and eng['pushed']==mj[0]+10_000_000,(eng,mj))


RUN={'smoke':smoke}
if __name__=='__main__':
    parser=argparse.ArgumentParser()
    parser.add_argument('--task',default='wp15')
    parser.add_argument('--only',default=','.join(RUN))
    args=parser.parse_args()
    E.mkdir(parents=True,exist_ok=True)
    (E/'client.log').unlink(missing_ok=True)
    with (E/'run.log').open('w') as log:
        g=api.Game(args.task,log)
        c=api.Checks(g)
        try:
            g.start()
            for part in args.only.split(','):
                RUN[part](g,c)
        finally:
            g.quit()
            (E/'client.pid').unlink(missing_ok=True)
            c.that('无停组','stopped its group' not in (E/'client.log').read_text(errors='replace'))
            (E/'results.json').write_text(json.dumps(c.results,ensure_ascii=False,indent=2)+'\n')
        raise SystemExit(bool(c.failed()))
