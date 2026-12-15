"""用物化源码的实际 fillTemplate 方法生成逐格预期值，无需启动游戏。"""
from pathlib import Path
import subprocess
import tempfile

root=Path(__file__).resolve().parents[1]
src=Path(subprocess.check_output(['python3','-B',root/'tools/bcce_source.py'],text=True).strip())/'src/main/java/buildcraft/builders'
patterns=src/'snapshot/pattern'
java='''
import java.util.*;
class Reference {
record BlockPos(int getX,int getY,int getZ) {
 BlockPos subtract(BlockPos b){return new BlockPos(getX-b.getX,getY-b.getY,getZ-b.getZ);}
}
static class Snapshot {
 static int getDataSize(BlockPos s){return s.getX()*s.getY()*s.getZ();}
 static int posToIndex(BlockPos s,int x,int y,int z){return (y*s.getZ()+z)*s.getX()+x;}
}
interface IStatementParameter {}
enum Direction { EAST,SOUTH,WEST,NORTH }
enum PatternParameterXZDir implements IStatementParameter {
 EAST,SOUTH,WEST,NORTH;
 final Direction dir=Direction.valueOf(name());
}
enum PatternParameterYDir implements IStatementParameter {UP,DOWN; final boolean up=ordinal()==0;}
enum PatternParameterHollow implements IStatementParameter {FILLED_INNER,FILLED_OUTER,HOLLOW; final boolean outerFilled=ordinal()==1;}
enum PatternParameterCenter implements IStatementParameter {
 CENTER,NORTH_WEST,NORTH,NORTH_EAST,EAST,SOUTH_EAST,SOUTH,SOUTH_WEST,WEST;
 final int offsetX=new int[]{0,-1,0,1,1,1,0,-1,-1}[ordinal()];
 final int offsetZ=new int[]{0,-1,-1,-1,0,1,1,1,0}[ordinal()];
}
static <T> T getParam(int i,IStatementParameter[] p,T fallback){return (T)p[i];}
'''
interface=(src/'internal/filler/legacy/IFilledTemplate.java').read_text()
java+=interface[interface.index('public interface'):]
java+='''
static class Grid implements IFilledTemplate {
 BlockPos size; char[] bits;
 Grid(BlockPos s){size=s;bits=new char[Snapshot.getDataSize(s)];Arrays.fill(bits,'0');}
 public BlockPos getSize(){return size;}
 public boolean get(int x,int y,int z){return bits[Snapshot.posToIndex(size,x,y,z)]=='1';}
 public void set(int x,int y,int z,boolean v){bits[Snapshot.posToIndex(size,x,y,z)]=v?'1':'0';}
}
'''
names='None Fill Clear Box Frame Flatten Horizon Cylinder Sphere Pyramid Stairs'.split()
calls=''
for i,name in enumerate(names):
    body=(patterns/f'Pattern{name}.java').read_text()
    if name=='Pyramid':
        java+=body[body.index('private static final Map'):body.index('public PatternPyramid()')]
    start=body.index('public boolean fillTemplate')
    stop=body.index('\n    }',start)+6
    java+=body[start:stop].replace('public boolean fillTemplate','static boolean '+name)
    if name=='Cylinder':
        java+=body[body.index('private static boolean isInsideEllipse'):body.rindex('}')]
    a,b,p=1,1,'null,null'
    if name in ['Cylinder','Sphere']:
        a,p=3,'PatternParameterHollow.values()[a],null'
    if name in ['Pyramid','Stairs']:
        a,b,p=2,(9 if name=='Pyramid' else 4),'PatternParameterYDir.values()[a],PatternParameter'+('Center' if name=='Pyramid' else 'XZDir')+'.values()[b]'
    calls+=f'''
    for(int a=0;a<{a};a++)for(int b=0;b<{b};b++){{
        Grid g=new Grid(s);
        boolean valid={name}(g,new IStatementParameter[]{{{p}}});
        System.out.println("{i} "+a+" "+b+" "+s.getX()+" "+s.getY()+" "+s.getZ()+" "+(valid?new String(g.bits):"-"));
    }}'''
java+='public static void main(String[] args){for(BlockPos s:List.of(new BlockPos(5,3,4),new BlockPos(4,7,3),new BlockPos(1,3,6),new BlockPos(8,8,8))){'+calls+'}}}'
with tempfile.TemporaryDirectory(dir=root,prefix='.build-wp23-') as tmp:
    f=Path(tmp)/'Reference.java'
    f.write_text(java)
    out=subprocess.check_output(['java',f])
    (root/'tests/wp23-masks.txt').write_bytes(out)
