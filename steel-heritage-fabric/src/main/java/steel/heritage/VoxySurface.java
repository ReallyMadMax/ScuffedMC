package steel.heritage;

import java.util.ArrayList;
import net.minecraft.world.phys.AABB;
import net.minecraft.world.level.EmptyBlockGetter;
import net.minecraft.core.BlockPos;
import net.minecraft.world.level.block.SlabBlock;
import net.minecraft.world.level.block.StairBlock;
import java.util.concurrent.*;
import it.unimi.dsi.fastutil.longs.Long2ObjectOpenHashMap;
import me.cortex.voxy.common.world.WorldEngine;
import me.cortex.voxy.common.world.WorldSection;
import me.cortex.voxy.common.world.other.Mapper;
import me.cortex.voxy.commonImpl.WorldIdentifier;
import net.minecraft.client.multiplayer.ClientLevel;

/** Optional Voxy adapter. Read the finest cached voxel available, as in Ping's LOD aim. */
final class VoxySurface {
    private static final ExecutorService WORKER=new ThreadPoolExecutor(1,1,0,TimeUnit.SECONDS,
        new ArrayBlockingQueue<>(24),Thread.ofPlatform().daemon().name("Wand LOD").factory());
    static void load(ClientLevel world,SpellSurface footprint){
        WorldEngine engine=WorldIdentifier.ofEngineNullable(world);
        if(engine==null)return;
        engine.acquireRef();
        try{
            WORKER.execute(()->{
                try{read(engine,footprint);}
                catch(LinkageError | RuntimeException error){SpellSurface.warn(error);}
                finally{engine.releaseRef();}
            });
        }catch(RuntimeException | LinkageError error){
            engine.releaseRef();
            throw error;
        }
    }
    private static void read(WorldEngine engine,SpellSurface s){
        var cache=new Long2ObjectOpenHashMap<WorldSection>();
        var columns=new AABB[s.side*s.side][];
        var boxes=new ArrayList<AABB>();
        try{
            for(int i=0;i<columns.length;i++){
                if(!s.needsLod(i))continue;
                int x=s.x0+i%s.side,z=s.z0+i/s.side;
                boxes.clear();
                for(int y=s.base+SpellSurface.UP-1;y>=s.base-SpellSurface.DOWN;y--){
                    sample(engine,cache,boxes,x,y,z);
                }
                columns[i]=boxes.toArray(AABB[]::new);
            }
            s.publish(columns);
        }finally{
            for(var section:cache.values())if(section!=null)section.release();
        }
    }
    private static void sample(WorldEngine engine,Long2ObjectOpenHashMap<WorldSection> cache,
                               ArrayList<AABB> boxes,int x,int y,int z){
        for(int level=0;level<=4;level++){
            int shift=level+5,sx=x>>shift,sy=y>>shift,sz=z>>shift;
            long id=WorldEngine.getWorldSectionId(level,sx,sy,sz);
            if(!cache.containsKey(id))cache.put(id,engine.acquireIfExists(level,sx,sy,sz));
            WorldSection section=cache.get(id);
            if(section==null)continue;
            long[] blocks=section._unsafeGetRawDataArray();
            if(blocks==null)continue;
            long voxel=blocks[WorldSection.getIndex((x>>level)&31,(y>>level)&31,(z>>level)&31)];
            if(Mapper.isAir(voxel))return;
            // Only use shape information encoded in the voxel itself on this worker.
            if(level==0){
                var state=engine.getMapper().getBlockStateFromBlockId(Mapper.getBlockId(voxel));
                if(state.getBlock() instanceof SlabBlock || state.getBlock() instanceof StairBlock){
                    for(var box:state.getCollisionShape(EmptyBlockGetter.INSTANCE,BlockPos.ZERO).toAabbs())
                        boxes.add(box.move(0,y,0));
                    return;
                }
            }
            boxes.add(new AABB(0,y,0,1,y+1,1));
            return;
        }
    }
}
