package steel.heritage;

import static java.lang.Math.*;
import static steel.heritage.ElementMotion.Shape.*;
import static steel.heritage.FirePair.*;
import steel.heritage.ElementMotion.Plot;
import steel.heritage.WandEffects.Tone;

record EarthPair(Tone other,long seed) implements PairMotion {
    public int ticks(){return other==Tone.Nature?42:35;}
    public void draw(Plot out,double t){
        var s=new PairStage(out,t,seed);
        double a=s.angle(),g=s.grow();
        switch(other){
            case Lightning -> {
                s.strike(.17,.24,.32);
                double heat=pop((t-.21)*3);
                if(heat>0)new FirePair(Tone.Earth,seed).draw(out,(t-.21)/.79);
                for(int i=0;i<6;i++){
                    double b=a+i*2.4,r=.61*sqrt(i/5.),h=(i==0?.45:.24)*g*(1-.87*heat);
                    out.shape(i==0?BOULDER:STONE,r*cos(b),h+.055,r*sin(b),h,b,0,0xffffff);
                }
                for(int i=0;i<22;i++){
                    double b=a+2.4*i,u=clamp((t-.21)*2+.1*s.v(i),0,1);
                    out.block(u*cos(b),.08+(.5+.35*s.v(i+24))*sin(PI*u),u*sin(b),.067*sin(PI*u),b,0xff6b06);
                }
            }
            case Light -> {
                double yaw=-1.26+.18*s.v(1),size=.94*g;
                out.shape(GEODE,0,size,0,size,yaw,0,0xffffff);
                for(int i=0;i<9;i++){
                    double f=a+i*2*PI/9,u=cos(f),v=sin(f);
                    double r=.43*size,h=(.27+.12*s.v(i+3))*pop((t-.04)*5)*g;
                    double x=r*u*cos(yaw),y=size+r*v,z=-r*u*sin(yaw);
                    out.shape(AMETHYST,x,y,z,h,yaw+.29*u,-1.07+.3*v,0xffffff);
                    double dx=x-.15*sin(yaw),dz=z-.15*cos(yaw);
                    out.sprite(MIST,dx,y,dz,.19*g,f,0xd788ff);
                    s.ray(dx,y,dz,atan2(-u*sin(yaw)-.66*cos(yaw),u*cos(yaw)-.66*sin(yaw)),
                        .74*v,(.89+.19*s.v(i+19))*g,0xffefff);
                }
                out.shape(AMETHYST,0,size,0,.39*g,yaw,-.99,0xffffff);
            }
            case Nature -> {
                g=pop(t*32)*fade(t);
                double open=pop((t-.024)*6),b=1.24+.18*s.v(1),d=.39*open;
                for(int k:new int[]{-1,1}){
                    double x=k*d*cos(b),z=-k*d*sin(b);
                    out.shape(k<0?LEFT_ROCK:RIGHT_ROCK,x,.46*g,z,.52*g,b,0,0xffffff);
                    out.shape(CANOPY,1.54*x,.82*g,1.54*z,.18*open*g,b,0,0xffffff);
                }
                for(int i=0;i<5;i++)for(int j=0;j<16;j++){
                    double r=j*.053*open,f=a+i*1.26+.28*sin(6*r);
                    out.block(r*cos(f),.05+.13*abs(sin(5*r)),r*sin(f),(.09-.004*j)*open,f,0x76401c);
                }
                PlantMotion.tree(out,min(1,.044+1.49*t),seed,.06,.96);
            }
            case Venom -> {
                for(int i=0;i<6;i++){
                    double b=a+2.4*i,r=.76*sqrt(i/5.),x=r*cos(b),z=r*sin(b),h=g*(.36+.15*s.v(i+1));
                    out.shape(STONE,x,.15*g,z,.24*g,b,0,0xffffff);
                    for(int j=0;j<6;j++)out.block(x,h*j/5,z,(.168-.01*j)*g,b,j>=4?0xc6ac13:0x624c3a);
                    for(int j=0;j<3;j++){
                        double u=(t*1.8+i*.54+j/3.)%1;
                        out.shape(GAS,x+.14*u*cos(b),h+u*.88,z+.14*u*sin(b),(.12+.18*u)*sin(PI*u)*g,b+t,0,0xffffff);
                    }
                }
            }
            case Cosmic,Dark -> {
                boolean dark=other==Tone.Dark;
                if(dark)s.core(.68,.28*g);
                else out.shape(CORE_ROCK,0,.68,0,.49*g,a+2*t,0,0xffffff);
                for(int i=0;i<35;i++){
                    double u=dark?clamp((t-.1-.18*s.v(i+1))*1.32,0,1):0;
                    double b=a+2.4*i+3*t+5*u*u,r=(.9+.12*s.v(i+36))*(dark?1-u*u:pop(t*3));
                    double y=dark?.14+.54*pop(u*3)+.54*sin(u*PI)*s.v(i+72):.68+.32*r*sin(b+a);
                    out.shape(STONE,r*cos(b),y,r*sin(b),(.093+.052*s.v(i+110))*g*(dark?1.42*(1-u):1),b+4*t,0,0xffffff);
                }
            }
            case Void -> VoidStudies.earth(s);
            default -> throw new IllegalStateException();
        }
    }
}
