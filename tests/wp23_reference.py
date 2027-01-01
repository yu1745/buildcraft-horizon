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
# Shape classes are copied from the exact materialized target. Only their rendering
# interfaces and Minecraft value types are stubbed.
java += """
static class Pattern {
    Pattern(String name) {}
    public int minParameters() {return 0;}
    public int maxParameters() {return 0;}
    public IStatementParameter createParameter(int i) {return null;}
    public ISprite getSprite() {return null;}
    public boolean fillTemplate(IFilledTemplate t, IStatementParameter[] p) {return false;}
}
interface IFillerPatternShape {}
interface ISprite {}
static class BCBuildersSprites {
    static ISprite FILLER_2D_TRIANGLE, FILLER_2D_SQUARE, FILLER_2D_PENTAGON,
        FILLER_2D_HEXAGON, FILLER_2D_OCTAGON, FILLER_2D_ARC, FILLER_2D_SEMI_CIRCLE, FILLER_2D_CIRCLE;
    static Map<Object, ISprite> FILLER_SPHERE_PART = Map.of();
}
enum PatternParameterAxis implements IStatementParameter { Y, X, Z }
enum PatternParameterRotation implements IStatementParameter {
    NONE, CW, HALF, CCW; final int rotationCount=ordinal();
}
enum PatternParameterFacing implements IStatementParameter {
    DOWN, UP, NORTH, SOUTH, WEST, EAST;
    final Direction face=Direction.valueOf(name());
}
record Vec3(double x,double y,double z) {
    static final Vec3 ZERO=new Vec3(0,0,0);
    Vec3 add(double x,double y,double z) { return add(new Vec3(x,y,z)); }
    Vec3 add(Vec3 v) { return new Vec3(x+v.x,y+v.y,z+v.z); }
}
static class VecUtil {
    static Vec3 scale(Vec3 v,double s) {return new Vec3(v.x*s,v.y*s,v.z*s);}
    static double getValue(Vec3 v,Axis a) {return switch(a){case X->v.x;case Y->v.y;case Z->v.z;};}
    static Vec3 replaceValue(Vec3 v,Axis a,double d) {
        return new Vec3(a==Axis.X?d:v.x,a==Axis.Y?d:v.y,a==Axis.Z?d:v.z);
    }
    static Vec3 offset(Vec3 v,Direction d,double delta) {
        Axis a=d.getAxis();
        return replaceValue(v,a,getValue(v,a)+((d.ordinal()&1)==0?-delta:delta));
    }
    static Direction getFacing(Axis a,boolean positive) {
        return Direction.values()[switch(a){case X->4;case Y->0;case Z->2;}+(positive?1:0)];
    }
}
"""
java=java.replace(
    'enum Direction { EAST,SOUTH,WEST,NORTH }',
    'enum Axis {X,Y,Z} enum Direction {DOWN,UP,NORTH,SOUTH,WEST,EAST;'
    ' Axis getAxis(){return new Axis[]{Axis.Y,Axis.Z,Axis.X}[ordinal()/2];}}')
java=java.replace('return (T)p[i];', 'return p[i]==null?fallback:(T)p[i];')
java=java.replace('final boolean outerFilled=ordinal()==1;',
                  'final boolean outerFilled=ordinal()==1, filled=ordinal()!=2;')
pos=(src.parent/'lib/misc/PositionUtil.java').read_text()
start=pos.index('public static void forAllOnPath2d')
stop=pos.index('\n    }',start)+6
java+='interface PathIterator2d {void iterate(int a,int b);} static class PositionUtil {'+pos[start:stop]+'}'
flat=['Triangle','Square','Pentagon','Hexagon','Octagon','Arc','SemiCircle','Circle']
for name in ['',*flat]:
    body=(patterns/f'PatternShape2d{name}.java').read_text()
    start=body.index('public abstract class' if not name else 'public class')
    java+=body[start:].replace('public abstract class','static abstract class').replace('public class','static class',1)
body=(patterns/'PatternSpherePart.java').read_text()
java+=body[body.index('public final class'):].replace('public final class','static final class',1)
new_calls=''
for kind,name in enumerate(flat,11):
    if name=='Octagon':
        continue  # Java's genShape is empty. The Horizon shape is tested separately.
    turns=1 if name=='Square' else 4
    new_calls+=f"""
    for(int a=0;a<3;a++)for(int b=0;b<3;b++)for(int c=0;c<{turns};c++){{
        Grid g=new Grid(s);
        new PatternShape2d{name}().fillTemplate(g,new IStatementParameter[]{{
            PatternParameterAxis.values()[a],PatternParameterHollow.values()[b],
            PatternParameterRotation.values()[c]}});
        print({kind},a,b,c,s,g);
    }}"""
for part,name in enumerate(['HALF','QUARTER','EIGHTH'],19):
    turns=1 if name=='HALF' else 4
    new_calls+=f"""
    for(int a=0;a<3;a++)for(int b=0;b<6;b++)for(int c=0;c<{turns};c++){{
        Grid g=new Grid(s);
        new PatternSpherePart(PatternSpherePart.SpherePartType.{name}).fillTemplate(g,
            new IStatementParameter[]{{PatternParameterHollow.values()[a],
            PatternParameterFacing.values()[b],PatternParameterRotation.values()[c]}});
        print({part},a,b,c,s,g);
    }}"""
java+="""
static void print(int k,int a,int b,int c,BlockPos s,Grid g){
    System.out.println(k+" "+a+" "+b+" "+c+" "+s.getX()+" "+s.getY()+" "+s.getZ()+" "+new String(g.bits));
}
"""
java+=('public static void main(String[] args){if(args.length==0){'
       'for(BlockPos s:List.of(new BlockPos(5,3,4),new BlockPos(4,7,3),new BlockPos(1,3,6),new BlockPos(8,8,8))){'
       +calls+'}}else{for(BlockPos s:List.of(new BlockPos(5,3,4),new BlockPos(1,3,6))){'+new_calls+'}}}}')
with tempfile.TemporaryDirectory(dir=root,prefix='.build-wp23-') as tmp:
    f=Path(tmp)/'Reference.java'
    f.write_text(java)
    (root/'tests/wp23-masks.txt').write_bytes(subprocess.check_output(['java',f]))
    (root/'tests/wp23-shape-masks.txt').write_bytes(subprocess.check_output(['java',f,'shapes']))
