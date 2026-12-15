package steel.heritage;

import net.minecraft.client.Camera;
import net.minecraft.client.Minecraft;
import net.minecraft.client.multiplayer.ClientLevel;
import net.minecraft.client.particle.SingleQuadParticle;
import net.minecraft.client.renderer.state.level.QuadParticleRenderState;
import net.minecraft.data.AtlasIds;
import net.minecraft.resources.Identifier;
import net.minecraft.world.phys.Vec3;
import org.joml.Quaternionf;

/** A world-space shock front, suspended emblem or ballistic fragment. */
final class CastParticle extends SingleQuadParticle {
    enum Motion { FLOOR, HALO, CREST, SHARD, ORBIT, SUSTAIN }
    private final Motion motion;
    private final float spin;

    CastParticle(ClientLevel world, Vec3 pos, Identifier mask, Motion motion, int tint,
                 float size, int ticks, float spin, Vec3 velocity) {
        super(world,pos.x,pos.y,pos.z,Minecraft.getInstance().getAtlasManager()
                .getAtlasOrThrow(AtlasIds.PARTICLES).getSprite(mask));
        this.motion=motion;
        this.spin=spin;
        quadSize=size;
        lifetime=ticks;
        hasPhysics=false;
        friction=motion==Motion.SHARD ? .91f : 1f;
        gravity=motion==Motion.SHARD ? .36f : 0;
        xd=velocity.x;
        yd=velocity.y;
        zd=velocity.z;
        setColor(.18f+.82f*((tint>>16)&255)/255f,.18f+.82f*((tint>>8)&255)/255f,.18f+.82f*(tint&255)/255f);
        if(motion==Motion.SHARD)roll=oRoll=random.nextFloat()*6.283f;
        setSize(size*2,size*2);
    }

    boolean worldChanged(ClientLevel world) { return level!=world; }

    void follow(Vec3 at, float angle, float opacity) {
        if(at.distanceToSqr(x,y,z)>16) {
            xo=at.x;
            yo=at.y;
            zo=at.z;
        }
        setPos(at.x,at.y,at.z);
        roll=angle;
        alpha=opacity;
        age=0;
    }

    @Override public void tick() {
        super.tick();
        oRoll=roll;
        roll+=spin;
        float remaining=1f-(float)age/lifetime;
        alpha=Math.clamp(remaining*2f,0f,1f);
    }

    @Override public float getQuadSize(float partial) {
        float t=Math.clamp((age+partial)/lifetime,0f,1f);
        return quadSize*switch(motion) {
            case SUSTAIN -> 1f;
            case SHARD -> 1f-t*t;
            case FLOOR -> 1f-.84f*(1-t)*(1-t)*(1-t);
            case HALO, ORBIT -> .5f+.5f*(1-(1-t)*(1-t));
            case CREST -> .35f+.65f*Math.min(1,t*5);
        };
    }

    @Override public void extract(QuadParticleRenderState state, Camera camera, float partial) {
        double d=camera.position().distanceToSqr(x,y,z);
        if(motion!=Motion.FLOOR && d<Math.max(1.6,quadSize*quadSize*1.5))return;
        if(motion==Motion.ORBIT) {
            float t=age+partial;
            var rotation=new Quaternionf().rotationY(t*spin)
                    .rotateX(-1.57f+Math.copySign(.66f,spin)).rotateZ(2*t*spin);
            extractRotatedQuad(state,camera,rotation,partial);
        } else if(motion==Motion.FLOOR) {
            var rotation=new Quaternionf().rotationX((float)-Math.PI/2).rotateZ((age+partial)*spin);
            extractRotatedQuad(state,camera,rotation,partial);
        } else super.extract(state,camera,partial);
    }

    @Override protected Layer getLayer() {return Layer.TRANSLUCENT;}
    @Override protected int getLightCoords(float partial) {return net.minecraft.util.LightCoordsUtil.FULL_BRIGHT;}
}
