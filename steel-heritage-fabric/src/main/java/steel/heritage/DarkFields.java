package steel.heritage;

import java.util.ArrayList;
import net.minecraft.client.multiplayer.ClientLevel;
import net.minecraft.core.BlockPos;
import net.minecraft.util.LightCoordsUtil;
import net.minecraft.world.level.BlockAndLightGetter;
import net.minecraft.world.level.Level;

/** Visual darkness only. Never edit world lighting or replace light-emitting blocks. */
public final class DarkFields {
    private record Field(BlockPos center, double radius, double peak, long start, int ticks, boolean rift, WandVolume owner) {
        void refresh(ClientLevel level) {
            // Allow one extra block for neighboring light samples at section seams.
            int pad=(int)Math.ceil(radius)+1;
            int x=center.getX(), y=center.getY(), z=center.getZ();
            level.setSectionRangeDirty((x-pad)>>4,(y-pad)>>4,(z-pad)>>4,
                    (x+pad)>>4,(y+pad)>>4,(z+pad)>>4);
        }
    }
    // Workers only see immutable snapshots while rebuilding terrain.
    private record Snapshot(ClientLevel world, Field[] fields) {}
    private static final ArrayList<Field> active=new ArrayList<>();
    private static volatile Snapshot visible;
    private static ClientLevel world;
    private static long now;

    private static void publish(){
        visible=active.isEmpty()?null:new Snapshot(world,active.toArray(Field[]::new));
    }

    static void tick(ClientLevel level,long tick){
        now=tick;
        if(level!=world){
            active.clear();
            world=level;
            visible=null;
        }
        // Publish all changes before scheduling section rebuilds, including overlapping casts.
        boolean removed=false;
        ArrayList<Field> dirty=null;
        for(int i=active.size()-1;i>=0;i--){
            Field field=active.get(i);
            long age=tick-field.start;
            int duration=SpellMotion.visualTicks(field.ticks);
            boolean done=!field.owner.isAlive() || (!field.owner.lingering() && age>=duration);
            double radius=done?0:field.peak*(field.owner.lingering()?field.owner.fieldLight(age):field.owner.eclipse()?totality(age,field.ticks):reach(age,field.ticks,field.rift));
            // A rift begins with a closed seam. Keep it scheduled until it opens.
            if(done){
                active.remove(i);
                removed=true;
            }
            if(radius==field.radius)continue;
            Field next=new Field(field.center,radius,field.peak,field.start,field.ticks,field.rift,field.owner);
            if(!done)active.set(i,next);
            if(dirty==null)dirty=new ArrayList<>();
            dirty.add(radius>field.radius?next:field);
        }
        if(removed || dirty!=null)publish();
        if(dirty!=null)for(Field field:dirty)field.refresh(level);
    }

    // The last few particle ticks are effectively invisible. Finish the inward
    // sweep with the visible core, leaving a tick for the terrain upload.
    static double extent(long age,int duration){
        int end=(int)Math.round(duration*.89);
        int spread=Math.min(5,duration/4);
        int collapse=Math.min(8,duration/4);
        return Math.clamp(Math.min((age+1.)/spread,(end-age)/(double)collapse),0.,1.);
    }

    static double totality(long age,int ticks){
        double elapsed=(age+1)/SpellMotion.VISUAL_DURATION;
        double t=Math.min(1,elapsed/ticks);
        return Math.clamp(1.2-5*Math.abs(t-.5),0.,1.);
    }

    static double reach(long age,int ticks,boolean rift){
        if(!rift)return extent(age,SpellMotion.visualTicks(ticks));
        // Prepare the next visible aperture one tick ahead of the terrain upload.
        double elapsed=(age+1)/SpellMotion.VISUAL_DURATION;
        return ElementMotion.riftFrame(ElementMotion.impactTime(Math.min(1,elapsed/ticks),elapsed))/7.;
    }

    static void absorb(ClientLevel level,WandVolume owner,BlockPos center,float size,int ticks,boolean rift){
        tick(level,now);
        double peak=Math.clamp(size*2.4,4.,12.);
        var field=new Field(center,owner.eclipse()?0:peak*reach(0,ticks,rift),peak,now,ticks,rift,owner);
        active.add(field);
        publish();
        if(field.radius>0)field.refresh(level);
    }

    static double factor(BlockPos center,double radius,BlockPos pos){
        double d=center.distSqr(pos)/(radius*radius);
        if(d>=1)return 1;
        double f=Math.max(0,(d-.12)/.88);
        return f*f*(3-2*f);
    }

    public static int shade(BlockAndLightGetter view,BlockPos pos,int packed){
        Snapshot snap=visible;
        // Sodium's LevelSlice deliberately throws from getLightEngine(). Terrain
        // workers already have packed light, so only check identity for real levels.
        if(snap==null || packed==0 || (view instanceof Level && view!=snap.world))return packed;
        double scale=1;
        for(Field field:snap.fields){
            if(field.radius==0)continue;
            double light=factor(field.center,field.radius,pos);
            if(field.rift)light=1-(1-light)*(field.radius/field.peak);
            scale=Math.min(scale,light);
            if(scale==0)return 0;
        }
        return scale==1?packed:LightCoordsUtil.smoothPack(
                (int)(LightCoordsUtil.smoothBlock(packed)*scale),
                (int)(LightCoordsUtil.smoothSky(packed)*scale));
    }
}
