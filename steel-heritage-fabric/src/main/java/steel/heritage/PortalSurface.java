package steel.heritage;

import com.mojang.blaze3d.vertex.PoseStack;
import com.mojang.blaze3d.vertex.VertexConsumer;
import java.util.function.BooleanSupplier;
import net.minecraft.client.renderer.texture.OverlayTexture;
import net.minecraft.util.LightCoordsUtil;
import org.joml.Vector3f;
import org.joml.Quaternionf;

/** Project a distant sky onto the original aperture when Iris overrides the End Portal pass. */
final class PortalSurface {
    interface Mesh { void draw(PortalSurface surface); }
    private static final BooleanSupplier ACTIVE=iris();
    private static BooleanSupplier iris(){
        try {
            var api=Class.forName("net.irisshaders.iris.api.v0.IrisApi");
            var instance=api.getMethod("getInstance").invoke(null);
            var active=api.getMethod("isShaderPackInUse");
            return ()->{
                try {return (boolean)active.invoke(instance);}
                catch(ReflectiveOperationException e){return false;}
            };
        } catch(ReflectiveOperationException | LinkageError absent){return ()->false;}
    }
    static boolean shaders(){return ACTIVE.getAsBoolean();}

    private final PoseStack.Pose pose;
    private final VertexConsumer out;
    private final boolean textured;
    private final Quaternionf camera;
    private final float offsetU,offsetV;
    private final Vector3f ray=new Vector3f();

    private PortalSurface(PoseStack.Pose pose,VertexConsumer out,Quaternionf camera,float drift){
        this.pose=pose;
        this.out=out;
        this.camera=camera;
        this.textured=camera!=null;
        offsetU=.5f+.035f*(float)Math.sin(drift);
        offsetV=.5f+.035f*(float)Math.cos(drift);
    }
    static void submit(RiftState state,PoseStack pose,Mesh mesh,float time,Quaternionf camera){
        if(camera!=null){
            state.addSky(pose,(p,v)->mesh.draw(new PortalSurface(p,v,camera,time)));
        }else{
            state.addRift(pose,(p,v)->mesh.draw(new PortalSurface(p,v,null,0)));
        }
    }
    int segments(){
        if(!textured)return 1;
        // Resolve the rapid change in view angle near the muzzle.
        return Math.clamp((int)Math.ceil(pose.pose().getColumn(2,ray).length()*4),1,48);
    }

    void vertex(float x,float y,float z){
        if(!textured){out.addVertex(pose,x,y,z);return;}
        // Position is camera relative. Different depths shift against the rim as the viewer moves.
        pose.pose().transformPosition(ray.set(x,y,z));
        out.addVertex(ray);
        float inv=1f/(float)Math.sqrt(.0025f+ray.lengthSquared());
        float worldX=ray.x,worldY=ray.y;
        camera.transformInverse(ray);
        float u=offsetU+(.37f*ray.x+.07f*worldX)*inv;
        float v=offsetV+(.37f*ray.y+.07f*worldY)*inv;
        out.setColor(0xffffffff).setUv(u,v).setOverlay(OverlayTexture.NO_OVERLAY)
            .setLight(LightCoordsUtil.FULL_BRIGHT).setNormal(0,1,0);
    }
}
