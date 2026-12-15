package steel.heritage;

import static java.lang.Math.*;
import static steel.heritage.ElementMotion.Shape.*;
import steel.heritage.ElementMotion.Plot;
import steel.heritage.ElementMotion.Shape;
import steel.heritage.WandEffects.Tone;
import net.minecraft.world.phys.Vec3;

/** A travelling version of each reaction, drawn in the beam's local cross section. */
final class FusionBeam {
    private static final int WHITE=0xffffff;
    private final Plot out;
    private final Vec3 right,up;
    private final double time;
    private double x,y,z,scale,a,s,c;
    static int rank(Tone t){
        return switch(t){
            case Fire->0; case Water->1; case Air->2; case Ice->3; case Earth->4;
            case Lightning->5; case Light->6; case Venom->7; case Nature->8;
            case Cosmic->9; case Dark->10; case Void->11; case Divine->12;
        };
    }
    static boolean draw(Plot plot,Tone first,Tone second,Vec3 axis,Vec3 right,Vec3 up,double length,double width,double time,boolean continuation){
        if(rank(first)>rank(second)){Tone swap=first;first=second;second=swap;}
        if(first==second || second==Tone.Divine)return false;
        Vec3 start=continuation?Vec3.ZERO:right.scale(.29).add(up.scale(-.24));
        Vec3 end=axis.scale(length);
        if(first==Tone.Fire || (first==Tone.Water && rank(second)<=rank(Tone.Lightning))){
            new FusionBeam(plot,right,up,time).stream(first,second,start,end,width);
        }else if(start.distanceToSqr(end)>1e-8){
            new PairChannel(plot,start,end,width,time).draw(first,second);
        }
        return true;
    }
    private FusionBeam(Plot plot,Vec3 right,Vec3 up,double time){
        out=plot;this.right=right;this.up=up;this.time=time;
    }
    private void mark(Shape shape,double u,double v,double h,int rgb){
        u*=scale;v*=scale;
        double X=x+right.x*u+up.x*v,Y=y+right.y*u+up.y*v,Z=z+right.z*u+up.z*v;
        if(shape==null)out.block(X,Y,Z,h*scale,a,rgb);
        else if(shape==AMETHYST)out.shape(shape,X,Y,Z,h*scale,a,.75*s,rgb);
        else out.sprite(shape,X,Y,Z,h*scale,a,rgb);
    }
    private void line(double h,int color){mark(null,0,0,h,color);}
    private void coil(double r,double h,int color){mark(null,r*c,r*s,h,color);}
    private void stream(Tone first,Tone t,Vec3 start,Vec3 end,double width){
        var span=end.subtract(start);
        double length=span.length();
        if(length<.001)return;
        Vec3 axis=span.normalize();
        boolean fire=first==Tone.Fire;
        if(fire && (t==Tone.Water || t==Tone.Ice)){
            out.conduit(start,end,.163*width,RiftGeometry.Surface.STEAM,time);
            int n=clamp((int)ceil(length*3),2,78);
            for(int i=0;i<n;i++){
                double f=(i+time*.59)%n/n,phase=4*i+time*.15;
                var p=start.add(span.scale(f)).add(right.scale(.075*width*cos(phase))).add(up.scale(.093*width*sin(phase)));
                out.sprite(PUFF,p.x,p.y,p.z,(.24+.055*sin(i*4.7+time*.24))*width,phase,WHITE);
            }
        }else if(t==Tone.Earth){
            out.conduit(start,end,(fire?.206:.17)*width,fire?RiftGeometry.Surface.LAVA:RiftGeometry.Surface.MUD,time);
        }else if(t==Tone.Void){
            out.conduit(start,end,.226*width,RiftGeometry.Surface.FURNACE,time);
        }else if(t==Tone.Light){
            // Full-span preview. During play each moving sun has its own swept segment.
            for(double d=time*.8%3.2;d<length;d+=3.2)SolarMotion.drawSun(out,start.add(axis.scale(d)),width,time);
        }else if(t==Tone.Cosmic || t==Tone.Dark || t==Tone.Air){
            if(t==Tone.Dark)out.cylinder(start,end,.145*width,false);
            if(t==Tone.Cosmic)out.conduit(start,end,.108*width,RiftGeometry.Surface.RED,time);
            int n=clamp((int)ceil(length*9),4,180);
            for(int i=0;i<=n;i++){
                double f=i/(double)n,d=f*length;
                Vec3 p=start.add(span.scale(f));
                x=p.x;y=p.y;z=p.z;scale=width;
                a=d*1.94-time*.43;s=sin(a);c=cos(a);
                if(t==Tone.Air){
                    coil(.265,.075, i%3==0?0x91eaff:WHITE);
                    if(fire){
                        line(.125+.025*s,c>.3?0xffd428:0xff5208);
                        if(i%5==0)mark(flameFrame((int)(time+i)),0,.075,.215,WHITE);
                    }
                }else if(t==Tone.Dark){
                    coil(.216,.058,c>.54?0xff4322:0xdc091c);
                }else{
                    coil(.31,.038,0xff9a5b);coil(-.31,.038,0x85bcff);
                }
            }
            if(t==Tone.Cosmic){
                for(int i=0;i<2;i++){
                    double d=(time*(i==0?.21:.165)+i*length*.5)%length;
                    double angle=1.94*d-time*.43+PI*i;
                    Vec3 p=start.add(axis.scale(d)).add(right.scale(.31*width*cos(angle))).add(up.scale(.31*width*sin(angle)));
                    out.sprite(i==0?LAVA_PLANET:OCEAN_PLANET,p.x,p.y,p.z,.205*width,time*.18,WHITE);
                }
            }
            if(!fire)drops(t,start,axis,length,width);
        }else if(fire && t==Tone.Venom){
            int n=clamp((int)ceil(length*2.35),2,52);
            for(int i=0;i<n;i++){
                double phase=i*4+time*.27;
                var p=start.add(span.scale((i+time*.54)%n/n)).add(up.scale(.1*sin(phase)*width)).add(right.scale(.1*cos(phase)*width));
                double size=(.196+.042*cos(i*6.8))*width;
                out.sprite(VENOM_BUBBLE,p.x,p.y,p.z,size,phase,0xbbff50);
                out.sprite(flameFrame((int)(time+i)),p.x,p.y+size*.72,p.z,size*.83,phase,WHITE);
            }
        }else drops(t,start,axis,length,width);
    }

    private void drops(Tone t,Vec3 start,Vec3 axis,double length,double width){
        int n=clamp((int)ceil(length/(t==Tone.Lightning?1.1:.74)),2,48);
        Vec3 last=null;
        // The point is the trailing end of the drop, opposite the flight vector.
        double yaw=atan2(-axis.x,-axis.z),pitch=acos(clamp(-axis.y,-1.,1.));
        double offset=time*.37%1;
        for(int i=0;i<n;i++){
            double d=(i+offset)*length/n;
            double angle=(i-floor(time*.37))*2.4+time*.18;
            double r=(t==Tone.Lightning?.245:t==Tone.Air?.11:.035)*width;
            var p=start.add(axis.scale(d)).add(right.scale(r*cos(angle))).add(up.scale(r*sin(angle)));
            out.shape(t==Tone.Ice?ICE_DROP:DROP,p.x,p.y,p.z,(t==Tone.Ice?.254:.232)*width,yaw,pitch,WHITE);
            if(t==Tone.Lightning && last!=null){
                Vec3 q=last;
                for(int k=1;k<=6;k++){
                    int seed=i*13+k;
                    long frame=(long)floor(time*.59);
                    Vec3 v=k==6?p:last.lerp(p,k/6.).add(up.scale(.176*width*ElementMotion.sample(frame,seed)))
                        .add(right.scale(.136*width*ElementMotion.sample(frame,-seed)));
                    Vec3 overlap=v.subtract(q).normalize().scale(.018*width);
                    out.conduit(q.subtract(overlap),v.add(overlap),.035*width,RiftGeometry.Surface.ARC,time);
                    q=v;
                }
            }
            last=p;
        }
    }

}
