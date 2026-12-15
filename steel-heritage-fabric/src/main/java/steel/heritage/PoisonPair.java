package steel.heritage;

import static java.lang.Math.*;
import static steel.heritage.ElementMotion.Shape.*;
import static steel.heritage.FirePair.*;
import steel.heritage.ElementMotion.Plot;
import steel.heritage.WandEffects.Tone;

record PoisonPair(Tone other,long seed) implements PairMotion {
    public int ticks(){return 36;}
    public boolean followsTerrain(){return other==Tone.Dark;}
    public void draw(Plot out,double t){
        var s=new PairStage(out,t,seed);
        double a=s.angle(),g=s.grow();
        switch(other){
            case Nature -> {
                double bite=pop((t-.46)*11),yaw=.56+.23*s.v(2);
                double h=.91*pop(t*4);
                out.shape(TRAP_BASE,0,h,0,h,yaw,0,0xffffff);
                // Rotate around the shared hinge at grid row 11, not the model center.
                for(int k:new int[]{-1,1}){
                    double tilt=k*(.92*(1-bite)+.08)+.16;
                    double dy=.333*h,dz=.18*h;
                    double z=dy*sin(tilt)+dz*(cos(tilt)-1);
                    out.shape(k<0?JAW_A:JAW_B,z*sin(yaw),h+dy*(cos(tilt)-1)-dz*sin(tilt),
                              z*cos(yaw),h,yaw,tilt,0xffffff);
                }
                if(bite<1)out.sprite(VENOM_BUBBLE,0,1.96-.99*pop(t*1.8),0,.18*(1-bite),a,0xbaff29);
                for(int i=0;i<6;i++){
                    double u=clamp((t-.55-.06*s.v(i+3))*2.6,0,1);
                    out.shape(GAS,u*.48*cos(a+i),1.01+.72*u,u*.48*sin(a+i),.19*sin(PI*u),a+i,0,0xffffff);
                }
            }
            case Cosmic -> {
                out.shape(TOXIC_PLANET,0,.78,0,.54*g,a+3*t,0,0xffffff);
                for(int i=0;i<16;i++){
                    double u=(t*1.5+i/16.)%1,b=a+4*t+u*5,r=(.46+.54*u)*g;
                    out.sprite(VENOM_BUBBLE,r*cos(b),.79+.24*sin(b+a),r*sin(b),.117*g*sin(PI*u),b,0xcdff51);
                }
            }
            case Dark -> {
                s.core(.17,.22*g);
                for(int i=0;i<37;i++){
                    double u=clamp((t-.014*i)/.46,0,1),b=a+2.4*i,r=(.86+.25*s.v(i+1))*pop(u);
                    double h=(.13+.074*s.v(i+50))*sin(PI*u);
                    double y=.16+(.27+.18*s.v(i+91))*sin(PI*u);
                    out.sprite(VENOM_BUBBLE,r*cos(b),y,r*sin(b),h,b,0x95ff39);
                    out.sprite(MIST,r*cos(b),y,r*sin(b),h*.77,b,0x5fdf1d);
                }
            }
            case Void -> {
                s.tear(0,.12,0,.89*g,a,PI/2);
                for(int i=0;i<19;i++){
                    double u=clamp((t-.09-.08*s.v(i+1))/.78,0,1),r=.49*s.v(i+21),b=a+.7*u;
                    double h=pop(u*1.08)*pop((1-u)*3);
                    out.sprite(VENOM_BUBBLE,r*cos(b),.15+(1.02+.45*s.v(i+41))*h,r*sin(b),.129*h,b,0x91ff1a);
                }
            }
            default -> throw new IllegalStateException();
        }
    }
}
