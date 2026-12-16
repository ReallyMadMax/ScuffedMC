package steel.heritage;

import net.minecraft.world.phys.Vec3;
import net.minecraft.world.phys.AABB;
import steel.heritage.ElementMotion.Plot;
import steel.heritage.WandEffects.Tone;
import static java.lang.Math.*;
import static steel.heritage.ElementMotion.Shape.*;

/** A short, overlapping sweep. The server supplies the exact origin and clipped end. */
final class ChannelMotion implements WandVolume.Motion {
    private final Tone[] tones;
    private final boolean continuation;
    private final Vec3 axis,right,up;
    private final double length,width,clock;

    ChannelMotion(Tone[] tones,Vec3 delta,float radius,long tick){
        this(tones,delta,radius,tick,false);
    }
    ChannelMotion(Tone[] tones,Vec3 delta,float radius,long tick,boolean continuation){
        this.continuation=continuation;
        boolean doubled=tones.length==2 && tones[0]==tones[1];
        this.tones=doubled?new Tone[]{tones[0]}:tones;
        length=delta.length();
        axis=delta.normalize();
        right=axis.cross(abs(axis.y)>.98?new Vec3(0,0,1):new Vec3(0,1,0)).normalize();
        up=right.cross(axis);
        width=clamp(radius/2.5,.5,8.)*(doubled?1.24:1);
        clock=tick;
    }
    AABB bounds(Vec3 origin){
        return new AABB(origin,origin.add(axis.scale(length))).inflate(.4+width);
    }
    boolean darkOrVoid(){
        for(Tone tone:tones)if(tone==Tone.Dark || tone==Tone.Void)return true;
        return false;
    }
    boolean pair(Tone a,Tone b){
        return tones.length==2 && ((tones[0]==a && tones[1]==b)||(tones[0]==b && tones[1]==a));
    }
    private void core(Plot out,double time,boolean portal){
        Vec3 start=continuation?Vec3.ZERO:right.scale(.29).add(up.scale(-.24)),end=axis.scale(length);
        out.cylinder(start,end,(portal?.226:.168)*width,portal);
        if(portal)return;
        Vec3 span=end.subtract(start),direction=span.normalize();
        Vec3 across=up.cross(direction).normalize(),normal=direction.cross(across);
        int steps=clamp((int)ceil(length*10),4,260);
        double radius=.304*width;
        for(int i=0;i<=steps;i++){
            double f=i/(double)steps,angle=f*length*1.82-time*.265;
            double u=cos(angle)*radius,v=sin(angle)*radius;
            double x=start.x+span.x*f,y=start.y+span.y*f,z=start.z+span.z*f;
            double dx=across.x*u+normal.x*v,dy=across.y*u+normal.y*v,dz=across.z*u+normal.z*v;
            out.block(x+dx,y+dy,z+dz,.056*width,angle,i%12==0?0xe9ebff:Tone.Void.color);
            out.block(x-dx,y-dy,z-dz,.052*width,angle,i%12==6?0xedffff:0x48fff6);
        }
    }
    @Override public int ticks(){return 4;}

    @Override public void draw(Plot out,double t,float partial){
        double time=clock+SpellMotion.visualTicks(ticks())*t;
        if((tones.length==1 || tones[0]==tones[1]) && (tones[0]==Tone.Dark || tones[0]==Tone.Void)){
            core(out,time,tones[0]==Tone.Void);
            return;
        }
        boolean red=pair(Tone.Fire,Tone.Lightning),charred=pair(Tone.Fire,Tone.Nature);
        boolean recolor=red||charred;
        if(!recolor && tones.length==2 && FusionBeam.draw(out,tones[0],tones[1],axis,right,up,length,width,time,continuation))return;
        int steps=clamp((int)ceil(length*8),4,220);
        for(int strand=0;strand<(recolor?1:tones.length);strand++){
            var tone=red?Tone.Lightning:charred?Tone.Nature:tones[strand];
            for(int j=0;j<=steps;j++){
                double f=j/(double)steps,d=length*f;
                double travel=d*2.6-time*.52;
                double a=travel+strand*PI;
                double r=!recolor && tones.length==2?.145:.043;
                double x=r*cos(a),y=r*sin(a);
                double h=.086,extra=.17;
                int c=tone.color;
                switch(tone){
                    case Fire -> {
                        y+=.105*max(0,sin(2.5*travel));
                        h+=.042*abs(sin(travel*1.7));
                        c=sin(travel)>.2?0xffdb32:0xff5811;
                    }
                    case Lightning -> {
                        double phase=floor(time*.39);
                        x+=.23*ElementMotion.zigzag(d*.34%1,phase);
                        y+=.28*ElementMotion.zigzag(d*.28%1,phase+2);
                        h=.069;c=red?(j%3==0?0xff675c:0xff0a17):(j%3==0?0xffffe1:0xffd411);
                    }
                    case Air -> {x+=.12*cos(a);y+=.12*sin(a);h=.054;}
                    case Water -> {y+=.1*sin(travel);c=j%4==0?0xb0fbff:0x1789fc;}
                    case Ice -> {h+=.044*pow(abs(cos(travel)),5);c=j%4==0?0xf4ffff:0x5bcaff;}
                    case Earth -> {h=.13+.065*sin(travel);c=j%4==0?0x865338:0xc68e5d;}
                    case Venom -> {y+=.08*sin(a*2);c=sin(travel)>0?0xb5ff1b:0x47c330;}
                    case Nature -> {x+=.074*cos(a);y+=.074*sin(a);c=charred?(j%4==0?0x392a29:0x110e12):0x519326;}
                    case Light,Divine -> {h=.102;c=tone==Tone.Divine?0xffde70:0xffffe1;}
                    case Dark,Void -> {h=.124;c=tone==Tone.Dark?0x260839:0x6a22bb;}
                    case Cosmic -> {x+=.067*sin(a);y+=.067*cos(a);c=sin(a)>.15?0xcb7aff:0x697cff;}
                }
                // Start below and to the side of the crosshair, converge on the hit.
                double muzzle=continuation?0:max(0,1-d/4)*(1-f);
                double scale=width*(continuation?1:min(1,d*.55+.16));
                x=x*scale+.29*muzzle;y=y*scale-.24*muzzle;
                double X=d*axis.x+x*right.x+y*up.x,Y=d*axis.y+x*right.y+y*up.y,Z=d*axis.z+x*right.z+y*up.z;
                out.block(X,Y,Z,h*scale,a,c);
                if(j%4!=0 || d<.65)continue;
                double u=extra*scale*cos(a),v=extra*scale*sin(a);
                double px=X+u*right.x+v*up.x,py=Y+u*right.y+v*up.y,pz=Z+u*right.z+v*up.z;
                switch(tone){
                    case Fire -> out.shape(flameFrame((int)(time+j)),px,py+.075,pz,.143*scale,a,0,0xffffff);
                    case Water -> out.shape(DROP,px,py,pz,.105*scale,a,0,0xffffff);
                    case Earth -> out.shape(STONE,px,py,pz,.122*scale,a,0,0xffffff);
                    case Ice -> out.sprite(SHARD,px,py,pz,.158*scale,a,0xdeffff);
                    case Nature -> out.sprite(LEAF,px,py,pz,.154*scale,a,charred?0x211b20:0xaaff59);
                    case Venom -> out.sprite(VENOM_BUBBLE,px,py,pz,.137*scale,a,0xacff22);
                    case Cosmic,Divine,Light -> out.sprite(STAR,px,py,pz,.143*scale,a,c);
                    case Lightning -> out.block(px,py,pz,.044*scale,a,red?0xff2637:0xffed52);
                    case Dark,Void,Air -> out.sprite(RING,X,Y,Z,.217*scale,a,tone==Tone.Air?0xbaffef:0xc484ff);
                }
            }
        }
    }
}
