package steel.heritage;

import net.minecraft.world.phys.AABB;

/** Same footprint resolver for locally loaded and LOD columns. */
public final class SpellSurfaceCheck {
    private static void check(double expected,double x,AABB... boxes){
        double actual=SpellSurface.top(boxes,x,.3,0);
        if(Double.compare(actual,expected)!=0)throw new AssertionError(expected+" vs "+actual);
    }
    public static void main(String[] args){
        AABB floor=new AABB(0,-1,0,1,0,1);
        AABB slab=new AABB(0,0,0,1,.5,1);
        AABB riser=new AABB(.5,.5,0,1,1,1);
        AABB overhead=new AABB(0,2,0,1,3,1);
        check(.5,.49,riser,slab,floor);
        check(1,.5,riser,slab,floor);
        check(0,.5,overhead,floor);
        check(-2,.2,floor.move(0,-2,0));
        check(2,.75,floor.move(0,2,0),floor.move(0,1,0),floor);
        check(Double.NaN,.5,overhead);
        check(Double.NaN,.5);
        System.out.println("7 surface tests passed");
    }
}
