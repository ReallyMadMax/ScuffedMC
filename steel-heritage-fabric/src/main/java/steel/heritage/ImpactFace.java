package steel.heritage;

import net.minecraft.world.phys.Vec3;
import org.joml.Quaternionf;
import org.joml.Quaternionfc;
import org.joml.Vector3f;

/** Local +Y always points out of the block. Rotate, never mirror, the spell. */
enum ImpactFace {
    UP(0,0), DOWN(Math.PI,0), NORTH(-Math.PI/2,0), SOUTH(Math.PI/2,0),
    EAST(0,-Math.PI/2), WEST(0,Math.PI/2);

    final Quaternionfc rotation;
    final Vec3 normal;
    ImpactFace(double x,double z){
        rotation=new Quaternionf().rotationX((float)x).rotateZ((float)z);
        normal=orient(new Vec3(0,1,0));
    }
    Vec3 orient(Vec3 v){
        var p=rotation.transform(new Vector3f((float)v.x,(float)v.y,(float)v.z));
        return new Vec3(p.x,p.y,p.z);
    }
    float roll(Quaternionfc camera){
        if(this==UP)return 0;
        if(this==DOWN)return (float)Math.PI;
        var axis=camera.transformInverse(new Vector3f((float)normal.x,(float)normal.y,(float)normal.z));
        return axis.x*axis.x+axis.y*axis.y<.001f?0:(float)Math.atan2(-axis.x,axis.y);
    }
}
