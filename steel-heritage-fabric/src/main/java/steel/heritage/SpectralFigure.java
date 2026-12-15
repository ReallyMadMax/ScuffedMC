package steel.heritage;

import net.minecraft.client.Minecraft;
import net.minecraft.client.multiplayer.ClientLevel;
import net.minecraft.client.particle.SingleQuadParticle;
import net.minecraft.data.AtlasIds;
import net.minecraft.resources.Identifier;
import net.minecraft.world.phys.Vec3;

/** A short-lived local sprite keeps large formations out of entity tracking. */
final class SpectralFigure extends SingleQuadParticle {
    static final Identifier MINSTREL=Identifier.parse("steel_heritage:minstrel");
    static final Identifier ARCHER = Identifier.parse("steel_heritage:spectral_archer");

    private final boolean mirrored;

    SpectralFigure(ClientLevel world, Vec3 pos, boolean crown, double angle, Identifier sprite) {
        super(world,pos.x,pos.y,pos.z,Minecraft.getInstance().getAtlasManager()
                .getAtlasOrThrow(AtlasIds.PARTICLES).getSprite(sprite));
        var left=Minecraft.getInstance().gameRenderer.mainCamera().leftVector();
        mirrored=left.x()*Math.sin(angle)+left.z()*Math.cos(angle)<0;
        quadSize=.94f;
        lifetime=5;
        hasPhysics=false;
        yd=Math.sin(angle)*.045;
        if(sprite.equals(MINSTREL)){roll=oRoll=.15f*(float)Math.sin(angle*3);}
        else if(crown)setColor(.84f,.81f,1f);
    }

    @Override protected float getU0() {return mirrored?super.getU1():super.getU0();}
    @Override protected float getU1() {return mirrored?super.getU0():super.getU1();}
    @Override protected Layer getLayer() {return Layer.TRANSLUCENT;}
    @Override protected int getLightCoords(float partialTick) {return 15728640;}
}
