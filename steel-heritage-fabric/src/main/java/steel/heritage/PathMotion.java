package steel.heritage;

import net.minecraft.world.phys.Vec3;
import static java.lang.Math.*;
import steel.heritage.ElementMotion.Plot;

/** A local frame on the server sweep. Positive z follows the bolt or surface normal. */
final class PathMotion implements WandVolume.Motion {
    private static final double TAU=2*PI;
    final Vec3 forward,right,up;
    final String event,marks;
    final double length,start;
    final int ticks;

    PathMotion(String event,Vec3 delta,double start,String marks){
        this.event=event;
        this.marks=marks;
        this.start=start;
        length=delta.length();
        forward=length<.001?new Vec3(0,1,0):delta.normalize();
        right=forward.cross(abs(forward.y)>.97?new Vec3(0,0,1):new Vec3(0,1,0)).normalize();
        up=right.cross(forward);
        ticks=switch(event){
            case "trail" -> 5;
            case "bounce","pierce" -> 8;
            case "power","relay","split" -> 10;
            default -> 15;
        };
    }

    @Override public int ticks(){return ticks;}
    @Override public void draw(Plot mesh,double t,float partial){draw(mesh,t);}
    void draw(Plot mesh,double t){
        Plot local=(x,y,z,h,a,rgb)->mesh.block(
            x*right.x+y*up.x+z*forward.x,
            x*right.y+y*up.y+z*forward.y,
            x*right.z+y*up.z+z*forward.z,h,a,rgb);
        double open=1-pow(1-t,3);
        switch(event){
            case "trail" -> travel(local,t);
            case "bounce","echo" -> {
                boolean bounce=event.equals("bounce");
                for(int i=0;i<40;i++){
                    double a=i*TAU/40, r=(bounce?.76:1.65)*open;
                    local.block(r*cos(a),r*sin(a),.04+.13*t,.062*(1-t),a,
                        bounce?(i%4==0?0xffffff:0x93ff6b):0xff899f);
                }
            }
            case "power" -> {
                for(int j=0;j<4;j++)for(int i=0;i<10;i++){
                    double a=TAU*j/4+PI/4, u=i/10.;
                    double d=(.05+.36*sin(PI*t))*(1-u);
                    local.block(d*cos(a),d*sin(a),open*(.42+u*1.16),.083*(1-.55*u)*(1-t*t),a,
                        ElementFusion.mix(0x9950ff,0xfff6ff,u));
                }
            }
            case "pierce","relay" -> {
                boolean pierce=event.equals("pierce");
                for(int j=0;j<3;j++)for(int i=0;i<18;i++){
                    double a=TAU*i/18,d=.16+.17*open;
                    local.block(d*cos(a),d*sin(a),open*(.42+j*.45),.042*(1-t*t),a,pierce?0xffb74c:0x73ffc4);
                }
            }
            case "split" -> {
                for(int j=0;j<3;j++)for(int i=0;i<10;i++){
                    double a=TAU*j/3,d=open*(.15+i*.16);
                    local.block(d*sin(a),d*cos(a),.08,.07*(1-t),a,0xffd365);
                }
            }
        }
    }

    private void travel(Plot out,double t){
        // Sample in traveled blocks so changing speed never restarts a chevron or helix.
        double fade=1-t*t;
        if(marks.contains("R")){
            for(double d=ceil((start-.45)/1.16)*1.16+.45;d<start+length;d+=1.16){
                for(int side=0;side<4;side++)for(int j=1;j<=6;j++){
                    double a=side*PI/2, r=j*.067;
                    out.block(r*cos(a),r*sin(a),d-start-j*.082+.36*t,.057*fade,0,
                        ElementFusion.mix(0xe5ffff,0x279bff,j/6.));
                }
            }
        }
        for(double d=ceil(start*10)/10.;d<start+length;d+=.1){
            double z=d-start;
            if(marks.contains("H")){
                for(int j=0;j<2;j++){
                    double a=d*2.75+j*PI+t*3.6;
                    double r=.41+.065*sin(d*4);
                    out.block(r*cos(a),r*sin(a),z,.059*fade,a,
                        ElementFusion.mix(0x2bf289,0xfffe85,.5+.5*sin(d*4-t*5)));
                }
            }
            if(marks.contains("S")&&d%.85<.43){
                out.block(-.25,0,z,.043*fade,0,0x86efff);
                out.block(.25,0,z,.043*fade,0,0x86efff);
            }
            if(marks.contains("T")&&d%1.8<.1)
                for(int j=0;j<4;j++)out.block(.28*cos(j*PI/2),.28*sin(j*PI/2),z,.067*fade,0,0xffde89);
            if(marks.contains("F")&&d%1.4<.1)
                for(int j=0;j<16;j++){
                    double a=j*TAU/16,r=.32*(1-t);
                    out.block(r*cos(a),r*sin(a),z,.045*fade,a,0xc6a5ff);
                }
        }
    }
}
