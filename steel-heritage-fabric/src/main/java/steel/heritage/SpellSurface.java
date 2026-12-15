package steel.heritage;

import java.util.Arrays;
import java.util.ArrayList;
import net.fabricmc.loader.api.FabricLoader;
import net.minecraft.client.multiplayer.ClientLevel;
import net.minecraft.core.BlockPos;
import net.minecraft.world.level.chunk.status.ChunkStatus;
import net.minecraft.world.phys.AABB;
import net.minecraft.world.phys.Vec3;
import static java.lang.Math.*;

/** Snapshot one impact footprint. Never query the world during particle extraction. */
final class SpellSurface {
    static final int DOWN=5, UP=3;
    final int x0,z0,side,base;
    private final AABB[][] local;
    private final double origin;
    private volatile AABB[][] lod;
    private final int center;
    private final boolean ward;
    static final boolean TRACE=Boolean.getBoolean("ancestry.terrainTrace");
    private static final java.util.concurrent.atomic.AtomicBoolean warned=new java.util.concurrent.atomic.AtomicBoolean();
    static void warn(Throwable ex){if(warned.compareAndSet(false,true))System.err.println("Wand LOD unavailable: "+ex);}

    SpellSurface(ClientLevel world,Vec3 at,float radius,boolean ward){
        this.ward=ward;
        origin=at.y;
        base=(int)floor(at.y+.001);
        int pad=(int)ceil(radius*1.55)+1;
        side=2*pad+1;
        center=pad*side+pad;
        x0=(int)floor(at.x)-pad;
        z0=(int)floor(at.z)-pad;
        local=new AABB[side*side][];
        var pos=new BlockPos.MutableBlockPos();
        var boxes=new ArrayList<AABB>();
        int missing=0;
        for(int i=0;i<local.length;i++){
            int x=x0+i%side,z=z0+i/side;
            if(world.getChunkSource().getChunk(x>>4,z>>4,ChunkStatus.FULL,false)==null){
                missing++;
                continue;
            }
            boxes.clear();
            for(int y=base+UP-1;y>=base-DOWN;y--){
                pos.set(x,y,z);
                var state=world.getBlockState(pos);
                if(state.isAir())continue;
                for(var box:state.getCollisionShape(world,pos).toAabbs())
                    boxes.add(box.move(0,y,0));
                var fluid=state.getFluidState();
                if(!fluid.isEmpty())boxes.add(new AABB(0,y,0,1,y+fluid.getHeight(world,pos),1));
            }
            local[i]=boxes.toArray(AABB[]::new);
        }
        if(TRACE)System.out.println("Spell surface "+at+" local="+(local.length-missing)+" missing="+missing);
        if(missing!=0 && FabricLoader.getInstance().isModLoaded("voxy")){
            try {VoxySurface.load(world,this);}
            catch(LinkageError | RuntimeException ex){warn(ex);}
        }
    }
    boolean needsLod(int i){return local[i]==null;}
    void publish(AABB[][] columns){
        lod=columns;
        if(TRACE)System.out.println("Spell Voxy surface "+Arrays.stream(columns)
            .filter(java.util.Objects::nonNull).mapToDouble(c->top(c,.5,.5,origin))
            .filter(Double::isFinite).summaryStatistics());
    }
    // Ignore overhead platforms with air beneath them. Keep the nearest continuous floor.
    static double top(AABB[] boxes,double x,double z,double reference){
        double best=Double.NaN;
        for(var box:boxes){
            if(x<box.minX||x>=box.maxX||z<box.minZ||z>=box.maxZ)continue;
            if(box.minY>reference+.01)continue;
            best=Double.isNaN(best)?box.maxY:max(best,box.maxY);
        }
        if(!Double.isFinite(best))return best;
        for(int i=boxes.length-1;i>=0;i--){
            var b=boxes[i];
            if(b.minY<=best+.001&&b.maxY>best&&x>=b.minX&&x<b.maxX&&z>=b.minZ&&z<b.maxZ)best=b.maxY;
        }
        return best;
    }
    private double height(int i,double x,double z){
        var boxes=local[i];
        if(boxes!=null)return top(boxes,x,z,origin);
        AABB[][] distant=lod;
        return distant==null||distant[i]==null?Double.NaN:top(distant[i],x,z,origin);
    }
    double offset(double x,double z){
        int bx=(int)floor(x),bz=(int)floor(z);
        if(bx<x0||bx>=x0+side||bz<z0||bz>=z0+side)return Double.NaN;
        int i=bx-x0+(bz-z0)*side;
        double h=height(i,x-bx,z-bz);
        // A stack filling the entire scan is a wall, not a place to draw a floor glyph.
        return h>=base+UP?Double.NaN:h-origin;
    }
    boolean grounded(Vec3 at){
        double h=height(center,at.x-floor(at.x),at.z-floor(at.z));
        return h<base+UP && h<=origin+.55 && h>=origin-(ward?4:1.05);
    }
}
