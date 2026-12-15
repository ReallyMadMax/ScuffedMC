package steel.heritage;

import net.minecraft.world.phys.Vec3;
import org.joml.Quaternionf;

public final class ImpactFaceCheck {
    public static void main(String[] args) {
        for(var face:ImpactFace.values()){
            Vec3 expected=switch(face) {
                case UP -> new Vec3(0,1,0);
                case DOWN -> new Vec3(0,-1,0);
                case EAST -> new Vec3(1,0,0);
                case WEST -> new Vec3(-1,0,0);
                case NORTH -> new Vec3(0,0,-1);
                case SOUTH -> new Vec3(0,0,1);
            };
            Vec3 x=face.orient(new Vec3(1,0,0)), z=face.orient(new Vec3(0,0,1));
            if(face.normal.distanceToSqr(expected)>1e-10 || z.cross(x).distanceToSqr(expected)>1e-10
                    || Math.abs(x.dot(expected))+Math.abs(z.dot(expected))>1e-5
                    || !Float.isFinite(face.roll(new Quaternionf())))
                throw new AssertionError(face);
        }
        System.out.println("All six block face frames passed");
    }
}
