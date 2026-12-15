package steel.heritage;

import java.util.ArrayDeque;
import net.minecraft.client.Minecraft;
import net.minecraft.client.multiplayer.ClientLevel;
import net.minecraft.client.particle.SingleQuadParticle;
import net.minecraft.data.AtlasIds;
import net.minecraft.resources.Identifier;
import net.minecraft.world.phys.Vec3;

/** Soundcheck sends connected air cells in wave order. Preserve their exposed
 * face orientation so a ceiling, step or corner stays readable in darkness. */
final class CaveEcho {
    private record Face(Vec3 center, Vec3 u, Vec3 v, int born) {}
    private static final Vec3 X=new Vec3(1,0,0), Y=new Vec3(0,1,0), Z=new Vec3(0,0,1);
    private static final Vec3[] NORMAL={Y,Y.scale(-1),X,X.scale(-1),Z.scale(-1),Z};
    private static final class Pixel extends SingleQuadParticle {
        private static final Identifier SPRITE=Identifier.parse("minecraft:generic_5");
        Pixel(ClientLevel level,Vec3 at,boolean front) {
            super(level,at.x,at.y,at.z,Minecraft.getInstance().getAtlasManager()
                    .getAtlasOrThrow(AtlasIds.PARTICLES).getSprite(SPRITE));
            quadSize=front?.087f:.059f;
            lifetime=front?6:10;
            hasPhysics=false;
            if(front)setColor(1f,.81f,.32f);
            else setColor(.18f,.95f,.94f);
        }
        @Override protected Layer getLayer(){return Layer.TRANSLUCENT;}
        @Override protected int getLightCoords(float partialTick){return 15728640;}
    }
    private static final ArrayDeque<Face> faces=new ArrayDeque<>();
    private static ClientLevel world;
    private static int tick;
    private static final int MAX_FACES=8192, LIFETIME=65;

    static void clear() {
        world=null;
        faces.clear();
    }

    static void receive(String[] parts) {
        ClientLevel level=Minecraft.getInstance().level;
        if(level==null)return;
        if(level!=world){clear();world=level;}
        Vec3 origin=new Vec3(Integer.parseInt(parts[1])+.5,Integer.parseInt(parts[2])+.5,Integer.parseInt(parts[3])+.5);
        for(int i=4;i<parts.length;i++){
            int code=Integer.parseInt(parts[i]);
            Vec3 cell=origin.add(((code>>18)&63)-32,((code>>12)&63)-32,((code>>6)&63)-32);
            for(int f=0;f<6;f++){
                if((code&(1<<f))==0)continue;
                if(faces.size()==MAX_FACES)faces.removeFirst();
                Vec3 center=cell.add(NORMAL[f].scale(.44));
                faces.addLast(new Face(center,f<2?X:Y,f>=4?X:Z,tick));
            }
        }
    }

    static void tick(ClientLevel level) {
        if(world!=level){clear();return;}
        tick++;
        Vec3 eye=Minecraft.getInstance().gameRenderer.mainCamera().position();
        // Rotate through the cave, keeping a fixed per-frame particle ceiling.
        int points=0;
        for(int i=Math.min(faces.size(),512);i>0 && points<155;i--){
            Face face=faces.removeFirst();
            int age=tick-face.born;
            if(age>LIFETIME)continue;
            faces.addLast(face);
            if(eye.distanceToSqr(face.center)<1.45)continue;
            double t=(age%8)/8.-.5;
            Vec3 pos=(age&1)==0
                    ?face.center.add(face.u.scale(t)).add(face.v.scale(.45))
                    :face.center.add(face.u.scale(.45)).add(face.v.scale(t));
            Minecraft.getInstance().particleEngine.add(new Pixel(level,pos,age<7));
            points++;
        }
    }
}
