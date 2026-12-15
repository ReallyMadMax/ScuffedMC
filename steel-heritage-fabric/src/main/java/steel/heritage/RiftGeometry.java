package steel.heritage;

import com.mojang.blaze3d.vertex.PoseStack;
import com.mojang.blaze3d.vertex.VertexConsumer;
import static java.lang.Math.*;

/** End portal surfaces and alternate aperture palettes scoped to spell particles. */
final class RiftGeometry {
    static void sphere(PoseStack.Pose pose,VertexConsumer out){
        for(int i=0;i<24;i++)for(int j=-6;j<6;j++){
            vertex(pose,out,i,j); vertex(pose,out,i,j+1);
            vertex(pose,out,i+1,j+1); vertex(pose,out,i+1,j);
        }
    }
    private static void vertex(PoseStack.Pose p,VertexConsumer out,int i,int j){
        double a=i*PI/12,b=j*PI/12;
        out.addVertex(p,(float)(cos(a)*cos(b)),(float)sin(b),(float)(sin(a)*cos(b)));
    }

    // Sample two depths in local camera space. These pixels replace the portal surface.
    static int sky(QuenchVolume.Face cell,double dx,double dy,double t,boolean light){
        double x=cell.x()+dx*.46,y=cell.y()+dy*.46;
        double clouds=sin(12*x+1.6*sin(8*y+t*4))+sin(7*y+4*x-t*3)+.5*cos(17*x-15*y);
        for(int layer=1;layer<=2;layer++){
            double u=cell.x()+dx*.23*layer,v=cell.y()+dy*.23*layer;
            int key=(int)floor(21*u)+701*(int)floor(21*v);
            if(ElementMotion.sample(layer,key)>.958)return light?0xffffff:0xffda71;
        }
        if(light)return clouds<-.8?0xffb72c:clouds<.3?0xffde62:clouds<1?0xfffca4:0xfffff6;
        return clouds<-.8?0x35020c:clouds<.3?0x920011:clouds<1?0xe31209:0xff580c;
    }
}
