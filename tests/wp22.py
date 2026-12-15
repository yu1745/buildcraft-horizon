#!/usr/bin/env python3
"""WP22 采石场实机验收。只通过 bc103 执行。"""
import argparse,json,re,math,statistics
from pathlib import Path
import wp21 as base
E=base.EVIDENCE=base.ROOT/'evidence/wp22'
Y=base.TOP
Q='buildcraftbuilders:quarry'
F='buildcraftbuilders:frame'
AT=(0,Y,-1)
BOX=(-1,Y,-1)
ENGINE=(1,Y,-1)

def world(g,tag):
    name=g.new_world('wp22-'+tag)
    g.command('time set noon')
    g.command('gamerule minecraft:advance_time false')
    return name

def mark(g,c,width=8,depth=8):
    a,b,d=(0,Y,0),(width-1,Y,0),(width-1,Y,depth-1)
    for p in (a,b,d):
        g.set(*p,base.VOLUME)
    g.empty_hand()
    for p in (a,d):
        g.stand(p[0]+.5,Y,p[2]+2.5)
        g.look_at([x+.5 for x in p])
        g.wait(2)
        hit=(g.status().get('looking_at') or {}).get('block') or {}
        c.that(f'标记准星 {p}',hit.get('pos')==list(p),hit)
        g.click()
        g.wait(5)
    line=g.bc('marker',*b)
    c.that('体积标记连接',str(list(d)).replace(' ','') in line.replace(' ','') and '0,'+str(Y)+',0' in line.replace(' ',''),line)

def machine(g,c,enchant=None):
    g.stand(.5,Y,-3.5)
    if enchant:
        g.command('give @p '+Q+'[minecraft:enchantments='+json.dumps(enchant,separators=(',',':'))+']')
        g.wait(3)
        g.raw('select',Q)
        g.wait(2)
    else:
        g.give(Q)
    hit=g.aim((0,Y-1,-1),'up')
    c.that('看准机器地基',hit.get('pos')==[0,Y-1,-1],hit)
    g.click()
    g.wait(5)
    block=g.block(*AT)
    c.that('放置采石场朝北',block.startswith(Q) and 'facing=north' in block,block)
    g.empty_hand()

def power(g,index=8):
    g.set(*ENGINE,'buildcraftcore:engine[type=creative,facing=west]')
    g.command(f'data merge block 1 {Y} -1 {{CurrentOutputIndex:{index}}}')
    g.set(1,Y,-2,'minecraft:redstone_block')

def data(g):
    return ' '.join(g.command(f'data get block 0 {Y} -1'))

def probe(g,c):
    world(g,'probe')
    mark(g,c)
    g.set(3,Y-1,4,'minecraft:diamond_ore')
    machine(g,c)
    n=data(g)
    c.that('采石场接管 8×8，标记已收回',f'0,{Y},0,7,{Y+4},7,' in n.replace(' ','') and g.block(0,Y,0)=='minecraft:air',n)
    g.set(*BOX,'minecraft:chest')
    power(g)
    for _ in range(50):
        g.wait(10)
        slots=g.slots(BOX)
        if 'minecraft:diamond' in str(slots):break
    g.shot('probe.png')
    n=data(g)
    c.that('完成远角框架',g.block(7,Y+4,7).startswith(F),n)
    c.that('钻头挖掉第一层钻石矿',g.block(3,Y-1,4)=='minecraft:air',n)
    c.that('相邻箱子收到钻石','minecraft:diamond' in str(slots),slots)


def state(g,pos=AT):
    text=g.bc('quarry',*pos)
    return {k:json.loads(v) for k,v in re.findall(r'(\w+)=(\[[^]]*\]|-?\d+)',text)}

def counts(g,pos=BOX):
    out={}
    for slot in g.slots(pos):
        if slot: out[slot['item']]=out.get(slot['item'],0)+slot['count']
    return out

def air(g,p):
    return g.block(*p).split('[')[0] in ('minecraft:air','buildcraftbuilders:quarry_drill_collision')

def wait_state(g,pred,limit=400):
    for _ in range(limit):
        v=state(g)
        if pred(v): return v
        g.wait(3)
    raise AssertionError(f'机器状态未达到预期 {v}')

def view(g,tag,eye=(-7,Y+8,-10),target=(3,Y+1,3)):
    base.camera_pose(g,eye,target)
    g.wait(4)
    g.shot(tag+'.png')
    g.raw('camera','off')

def bounds(g,c):
    world(g,'bounds')
    machine(g,c)
    v=state(g)
    c.that('无标记时背后 11×11，矿区下限取世界底',v.get('lo')==[-5,Y,0] and v.get('hi')==[5,Y+4,10] and v.get('floor')==-64,v)
    view(g,'default')
    g.set(*AT,'minecraft:air')
    mark(g,c,2,6)
    machine(g,c)
    v=state(g)
    g.stand(.5,Y,2.5)
    g.look_at([.5,Y+.5,.5]);g.wait(2)
    hit=(g.status().get('looking_at') or {}).get('block') or {}
    c.that('非法窄区域未被接管，标记还在且使用默认框',hit.get('pos')==[0,Y,0] and g.block(0,Y,0).startswith(base.VOLUME) and v.get('lo')==[-5,Y,0] and v.get('hi')==[5,Y+4,10],(hit,v))

def order_for(w,d):
    # 按 Java Random 的 48 位线性同余生成器独立计算，逐步走 BoxIterator。
    x,y,z=AT
    seed=(((x&0x3ffffff)<<38)|((z&0x3ffffff)<<12)|(y&4095))^0x5deece66d
    def coin():
        nonlocal seed
        seed=(seed*25214903917+11)&((1<<48)-1)
        return bool(seed>>47)
    a,b=(0,2) if coin() else (2,0)
    steps={a:1 if coin() else -1,b:1 if coin() else -1}
    high=[w-2,0,d-2]
    p=[1,Y-1,1]
    # 框内自顶到底跳过四层空气，折返方向恢复初值。
    for i in [a,b]:
        if steps[i]<0:p[i]=high[i]
    for _ in range(2):
        for row in range(high[b]):
            for col in range(high[a]):
                yield tuple(p)
                if col+1<high[a]:p[a]+=steps[a]
            steps[a]*=-1
            if row+1<high[b]:p[b]+=steps[b]
        steps[b]*=-1
        p[1]-=1

def order(g,c):
    world(g,'order')
    mark(g,c,7,5)
    g.command(f'fill 1 {Y-3} 1 5 {Y-1} 3 minecraft:bedrock')
    # 每格的产物、硬度彼此独立于机器报告。
    cells={(1,Y-1,2):('stone','cobblestone',80),(4,Y-1,1):('diamond_ore','diamond',128),
           (5,Y-1,3):('dirt','dirt',48),(2,Y-1,3):('gold_block','gold_block',128),
           (4,Y-2,1):('iron_block','iron_block',192),(1,Y-2,2):('cobblestone','cobblestone',96)}
    for p,(block,_,_) in cells.items():g.set(*p,'minecraft:'+block)
    machine(g,c)
    g.set(*BOX,'minecraft:chest')
    power(g,4)
    order=[p for p in order_for(7,5) if p in cells]
    expected={}
    for i,p in enumerate(order):
        _,item,mj=cells[p]
        v=wait_state(g,lambda a:a.get('phase')==2 and a['kind']==1)
        c.that(f'第 {i+1} 格坐标和能耗',v['dest']==list(p) and v['target']==mj*1000000,v)
        if i==0:view(g,'drill-first')
        if i==3:view(g,'drill-later')
        v=wait_state(g,lambda a:a.get('mined',0)>i)
        expected['minecraft:'+item]=expected.get('minecraft:'+item,0)+1
        actual=counts(g)
        c.that(f'第 {i+1} 格原方块和箱内产物',air(g,p) and actual==expected and v['mined']==i+1,(actual,v))
    end=wait_state(g,lambda v:v.get('phase')==3)
    paid=base.engine_pushed(g,ENGINE)
    c.that('引擎输出等于机器收下，电池与实扣守恒',paid==end['received']==end['battery']+end['spent'] and end['reserved']==0 and end['refund']==0,(paid,end))
    c.that('完工释放区块','chunks=[]' in g.bc('chunk','list'))
    view(g,'complete')

def hold(g,c):
    name=world(g,'hold')
    mark(g,c,19,6)
    machine(g,c)
    g.set(*BOX,'minecraft:chest')
    power(g,5)
    wait_state(g,lambda v:v.get('mined',0)>=1)
    g.set(1,Y,-2,'minecraft:air')
    wait_state(g,lambda v:v.get('battery')==0 and v['kind']!=0)
    frozen=state(g)
    g.wait(12)
    c.that('断电后预扣和游标不变',frozen==state(g) and frozen['mined']>0,frozen)
    query=' '.join(g.command('forceload query'))
    c.that('两块矿区均强制且有所有者','0, 0' in query and '1, 0' in query and 'owners=1' in g.bc('chunk','list'),query)
    g.raw('tp',4000,Y+30,4000)
    gone=base.wait_for(g,lambda:base.chunk_unloaded(g,AT),limit=60,step=5)
    c.that('框外主机区块真实卸载',gone and g.bc('quarry',*AT)=='unloaded')
    g.stand(8.5,Y,12.5)
    base.wait_for(g,lambda:not base.chunk_unloaded(g,AT),limit=60)
    c.that('回到矿区游标任务与能量一致',state(g)==frozen and g.block(18,Y+4,5).startswith(F),state(g))
    g.bc('chunk','orphan',7,7)
    g.wait(5)
    c.that('孤儿强制已经建立','7, 7' in ' '.join(g.command('forceload query')))
    g.quit();g.stop();g.start();g.open_world(name);g.wait(50)
    query=' '.join(g.command('forceload query'))
    c.that('新进程读回相同进度，孤儿强制已回收',state(g)==frozen and '7, 7' not in query and '1, 0' in query,(state(g),query))
    g.set(1,Y,-2,'minecraft:redstone_block')
    v=wait_state(g,lambda a:a.get('mined',0)>frozen['mined'])
    c.that('续挖原目标',air(g,frozen['dest']) and v['cursor']>=frozen['cursor'],v)
    g.set(18,Y+4,2,'minecraft:air')
    rebuilt=base.wait_for(g,lambda:g.block(18,Y+4,2).startswith(F),limit=100)
    c.that('缺失框架自动补建',rebuilt)
    g.set(*AT,'minecraft:air')
    g.wait(20)
    c.that('移除后完整清理框架与强制',g.block(18,Y+4,2)=='minecraft:air' and g.block(0,Y,0)=='minecraft:air' and 'chunks=[]' in g.bc('chunk','list'))

PARTS={'probe':probe,'bounds':bounds,'order':order,'hold':hold}
def main():
    parser=argparse.ArgumentParser()
    parser.add_argument('--task',default='wp22')
    parser.add_argument('--only',default=','.join(PARTS))
    args=parser.parse_args()
    E.mkdir(exist_ok=True,parents=True)
    (E/'client.log').unlink(missing_ok=True)
    with (E/'run.log').open('w') as log:
        game=base.Game(args.task,log)
        checks=base.Checks(game)
        try:
            game.start()
            for part in args.only.split(','):
                PARTS[part](game,checks)
                if game.stopped_groups(): raise RuntimeError('模组停组')
        finally:
            game.quit()
            game.stop()
            (E/'client.pid').unlink(missing_ok=True)
            checks.that('无停组',game.stopped_groups()==0)
            (E/'summary.json').write_text(json.dumps(checks.results,ensure_ascii=False,indent=2)+'\n')
        if checks.failed(): raise SystemExit(1)
if __name__=='__main__':main()
