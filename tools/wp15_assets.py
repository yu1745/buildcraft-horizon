"""WP15 机器的声明、方块状态和共享列表。"""
import json
from pathlib import Path


def save(path, doc):
    p=Path(path)
    p.parent.mkdir(parents=True,exist_ok=True)
    p.write_text(json.dumps(doc,ensure_ascii=False,indent=2)+'\n')


a=Path('assets/buildcraftfactory')
data=Path('data/buildcraftfactory/horizon')
src=Path('.build-bcce-src/src/main/resources')/a
machines=['mining_well','pump','flood_gate']
for name in machines+['tube']:
    tube=name=='tube'
    key='buildcraftfactory:'+name
    machine=dict(template='minecraft:iron_block',item=False,properties=dict(
        hardness=-1 if tube else 5,explosion_resistance=3600000 if tube else 10,
        occludes=False,requires_tool=True))
    if tube:
        machine['shapes']=machine['collision_shapes']={'default':[[.25,0,.25,.75,1,.75]]}
    if name in ('pump','mining_well'):
        machine.update(state_properties={'redstone_module':{'type':'boolean'}},
                       default_state={'redstone_module':'false'})
    if name=='mining_well':
        machine['state_properties']['facing']={'type':'enum','values':['north','east','south','west']}
        machine['default_state']['facing']='north'
        states=json.loads((src/'blockstates/mining_well.json').read_text())
    elif name=='pump':
        states={'variants':{k.split(',')[1]:v for k,v in json.loads(
            (src/'blockstates/pump.json').read_text())['variants'].items() if k.startswith('waterlogged=false,')}}
    else:
        states={'variants':{'':{'model':'buildcraftfactory:block/'+name}}}
    save(a/f'blockstates/{name}.json',states)
    save(data/f'block/{name}.json',machine)
    if tube:
        continue
    save(data/f'item/{name}.json',dict(template='minecraft:iron_block',block=key,
         components={'minecraft:item_name':{'translate':'block.buildcraftfactory.'+name}}))
    save(a/f'items/{name}.json',{'model':{'type':'minecraft:model','model':'buildcraftfactory:item/'+name}})
# 原模型的六面给了独立槽名，cube_all 的 all 槽无法使用这些槽。
gate=a/'models/block/flood_gate.json'
model=json.loads((src/'models/block/flood_gate.json').read_text())
model['parent']='minecraft:block/cube'
save(gate,model)
for filename,k in [('data/buildcraftcore/horizon/creative_tab/main.json','items'),
                   ('data/minecraft/tags/block/mineable/pickaxe.json','values')]:
    doc=json.loads(Path(filename).read_text())
    for name in machines:
        key='buildcraftfactory:'+name
        if key not in doc[k]:
            doc[k].append(key)
    save(filename,doc)
# 放置顺序任意。方块形状阶段只能读标签，下一刻能力复查才有事务上下文。
for kind,names in [('fluids',['pump','flood_gate']),('items',['mining_well'])]:
    path=Path(f'data/buildcrafttransport/tags/block/pipe_connects/{kind}.json')
    doc=json.loads(path.read_text())
    for name in names:
        key='buildcraftfactory:'+name
        if key not in doc['values']:
            doc['values'].append(key)
    save(path,doc)
