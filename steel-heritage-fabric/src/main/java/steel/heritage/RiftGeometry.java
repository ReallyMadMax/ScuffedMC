package steel.heritage;

import com.mojang.blaze3d.vertex.PoseStack;
import com.mojang.blaze3d.vertex.VertexConsumer;
import net.minecraft.client.renderer.texture.OverlayTexture;
import net.minecraft.util.LightCoordsUtil;
import static java.lang.Math.*;

/** End portal surfaces and alternate aperture palettes scoped to spell particles. */
final class RiftGeometry {
    @FunctionalInterface private interface Point { void put(float x,float y,float z); }

    static void portalTube(PortalSurface sky){tube(sky::vertex,sky.segments());}
    static void darkTube(PoseStack.Pose pose,VertexConsumer out){
        tube((x,y,z)->vertexColor(pose,out,x,y,z,0x05020c),1);
    }
    static void disc(PoseStack.Pose pose,VertexConsumer out,int color){
        for(int i=0;i<40;i++){
            double a=i*PI/20,b=(i+1)*PI/20;
            vertexColor(pose,out,0,0,0,color);
            vertexColor(pose,out,(float)cos(a),(float)sin(a),0,color);
            vertexColor(pose,out,(float)cos(b),(float)sin(b),0,color);
            vertexColor(pose,out,0,0,0,color);
        }
    }

    private static void tube(Point point,int segments){
        final int sides=32;
        for(int i=0;i<sides;i++){
            double a=i*2*PI/sides,b=(i+1)*2*PI/sides;
            float x=(float)cos(a),y=(float)sin(a),u=(float)cos(b),v=(float)sin(b);
            for(int j=0;j<segments;j++){
                float z0=(float)j/segments,z1=(float)(j+1)/segments;
                point.put(x,y,z0*z0); point.put(u,v,z0*z0);
                point.put(u,v,z1*z1); point.put(x,y,z1*z1);
            }
            point.put(0,0,0); point.put(u,v,0);
            point.put(x,y,0); point.put(0,0,0);
            point.put(0,0,1); point.put(x,y,1);
            point.put(u,v,1); point.put(0,0,1);
        }
    }
    enum Surface {
        STEAM(0xffffff), LAVA(0xff620b), RED(0xff1826), FURNACE(0x94000c), MUD(0x71412a), ARC(0xffe42a),
        WHITE_ARC(0xffffff), PURPLE_ARC(0xce7bff), STAR_LINK(0x88dfff), GOLD(0xffc846),
        BEACON(0xffffdc), GLACIER(0x9eeeff), BLACK_ICE(0x181633), VENOM_ICE(0x78bbff),
        MAGMA(0x51241a), VINE(0x527121), THORN(0x230f21), RADIANT(0xffeb92),
        AMETHYST_LIGHT(0xf8bfff), ACID(0x7bef32);
        final int color;
        Surface(int color){this.color=color;}
    }

    // Opaque tiles keep the core continuous even when Reach spreads particles apart.
    static void conduit(PoseStack.Pose pose,VertexConsumer out,Surface surface,double length,double time,double eyeX,double eyeY){
        boolean solid=switch(surface){
            case RED,ARC,WHITE_ARC,PURPLE_ARC,STAR_LINK,GOLD,BEACON,AMETHYST_LIGHT,ACID -> true;
            default -> false;
        };
        int n=solid?1:min(192,(int)ceil(length*8)),sides=solid && surface!=Surface.RED?6:12;
        for(int i=0;i<sides;i++){
            double a=i*2*PI/sides,b=(i+1)*2*PI/sides;
            float x=(float)cos(a),y=(float)sin(a),u=(float)cos(b),v=(float)sin(b);
            for(int k=0;k<n;k++){
                float z=(float)k/n,w=(float)(k+1)/n;
                double d=z*length-.21*time;
                int col=surface.color;
                if(surface==Surface.FURNACE || surface==Surface.RADIANT){
                    col=sky(d*.48,cos(a)*.48+sin(a)*.37,eyeX,eyeY,time*.034,surface==Surface.RADIANT);
                }else if(!solid){
                    double grain=sin(d*4+sin(a*3+d*2))+cos(7*d-a*2)+.65*ElementMotion.sample(i,(int)floor(d*7));
                    if(surface==Surface.LAVA)col=grain>1.2?0xffe352:grain>.2?0xff9b13:grain>-.9?0xff5806:0xd62c04;
                    if(surface==Surface.MUD)col=grain>1.4?0xb28557:grain>.25?0x8d5731:grain>-.9?0x754728:0x55311e;
                    if(surface==Surface.GLACIER || surface==Surface.VENOM_ICE){
                        col=grain>1?0xf1ffff:grain>-.4?0x95edff:0x58aeeb;
                        if(surface==Surface.VENOM_ICE && abs(grain)<.35)col=0x90ff1a;
                    }
                    if(surface==Surface.BLACK_ICE)col=grain>1.65?0x7990e2:grain>.7?0x413864:0x110d26;
                    if(surface==Surface.MAGMA)col=abs(grain)<.23?0xffdb38:abs(grain)<.58?0xff5712:grain>0?0x562621:0x321c21;
                    if(surface==Surface.VINE)col=grain>1?0x9ad738:grain>0?0x629c29:0x396020;
                    if(surface==Surface.THORN)col=grain>1.3?0x862761:grain>0?0x411933:0x1d1021;
                    if(surface==Surface.STEAM)col=grain<-.5?0xdce5ed:0xffffff;
                }
                vertexColor(pose,out,x,y,z,col);vertexColor(pose,out,u,v,z,col);
                vertexColor(pose,out,u,v,w,col);vertexColor(pose,out,x,y,w,col);
            }
            for(int cap=0;cap<=1;cap++){
                vertexColor(pose,out,0,0,cap,surface.color);
                vertexColor(pose,out,cap==0?u:x,cap==0?v:y,cap,surface.color);
                vertexColor(pose,out,cap==0?x:u,cap==0?y:v,cap,surface.color);
                vertexColor(pose,out,0,0,cap,surface.color);
            }
        }
    }
    private static void vertexColor(PoseStack.Pose pose,VertexConsumer out,float x,float y,float z,int color){
        out.addVertex(pose,x,y,z).setColor(0xff000000|color).setUv(.5f,.5f)
            .setOverlay(OverlayTexture.NO_OVERLAY).setLight(LightCoordsUtil.FULL_BRIGHT).setNormal(pose,0,1,0);
    }

    static void solidSphere(PoseStack.Pose pose,VertexConsumer out,int color){
        sphereMesh((x,y,z)->vertexColor(pose,out,x,y,z,color));
    }
    static void sphere(PortalSurface out){sphereMesh(out::vertex);}
    private static void sphereMesh(Point out){
        for(int i=0;i<24;i++)for(int j=-6;j<6;j++){
            vertex(out,i,j); vertex(out,i,j+1);
            vertex(out,i+1,j+1); vertex(out,i+1,j);
        }
    }
    private static void vertex(Point out,int i,int j){
        double a=i*PI/12,b=j*PI/12;
        out.put((float)(cos(a)*cos(b)),(float)sin(b),(float)(sin(a)*cos(b)));
    }

    // Sample two depths in local camera space. These pixels replace the portal surface.
    static int sky(QuenchVolume.Face cell,double dx,double dy,double t,boolean light){
        return sky(cell.x(),cell.y(),dx,dy,t,light);
    }
    private static int sky(double cx,double cy,double dx,double dy,double t,boolean light){
        double x=cx+dx*.46,y=cy+dy*.46;
        double clouds=sin(12*x+1.6*sin(8*y+t*4))+sin(7*y+4*x-t*3)+.5*cos(17*x-15*y);
        for(int layer=1;layer<=2;layer++){
            double u=cx+dx*.23*layer,v=cy+dy*.23*layer;
            int key=(int)floor(21*u)+701*(int)floor(21*v);
            if(ElementMotion.sample(layer,key)>.958)return light?0xffffff:0xffda71;
        }
        if(light)return clouds<-.8?0xffb72c:clouds<.3?0xffde62:clouds<1?0xfffca4:0xfffff6;
        return clouds<-.8?0x35020c:clouds<.3?0x920011:clouds<1?0xe31209:0xff580c;
    }
}
