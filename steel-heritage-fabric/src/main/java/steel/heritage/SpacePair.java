package steel.heritage;

import static java.lang.Math.*;
import static steel.heritage.ElementMotion.Shape.*;
import static steel.heritage.FirePair.*;
import steel.heritage.ElementMotion.Plot;
import steel.heritage.WandEffects.Tone;

record SpacePair(Orbit orbit,long seed) implements PairMotion {
    enum Orbit { ACCRETION, DEEP_SPACE, EVENT_HORIZON }
    public int ticks(){return 39;}
    public void draw(Plot out,double t){
        var s=new PairStage(out,t,seed);
        double a=s.angle(),g=s.grow(),b=-1.19+.21*s.v(1);
        if(orbit==Orbit.EVENT_HORIZON){
            out.shape(VOID_CORE,0,.82,0,.52*g,a,0,0xffffff);
            for(int i=0;i<3;i++){
                double tilt=.38+.46*i;
                out.shape(RING,0,.82,0,(.64+.16*i)*g,a+i*2.1+t*(i==1?-1:1),tilt,i==1?0xdfbaff:0x8552ff);
            }
            for(int i=0;i<52;i++){
                double f=i*2.4+a+4*t,r=(.72+.23*s.v(i+1))*g;
                out.sprite(STAR,r*cos(f),.82+.37*sin(f+a),r*sin(f),.047*g,f,0xe9c3ff);
            }
        }else if(orbit==Orbit.DEEP_SPACE){
            out.shape(VOID_CORE,0,.69,0,.43*g,a,0,0xffffff);
            new ElementMotion(out,Tone.Cosmic,t,seed).cosmic(false);
        }else{
            s.core(.85,.43*g);
            out.sprite(RING,0,.85,0,.47*g,a,0xffde90);
            for(int i=0;i<378;i++){
                double f=a+i*2.4+6*t,r=(.78+.27*s.v(i+1))*g;
                double x=r*cos(f),z=r*sin(f);
                // Bend the far side up around the shadow and the near side under it.
                double bend=sqrt(max(0,1-z*z/.38))*(x<0?.59:-.15);
                double y=.85+.18*z+bend*g+.026*s.v(i+400);
                out.block(x,y,z,(.027+.023*abs(s.v(i+790)))*g,f,
                        r<.63?0xfffbd1:r<.78?0xffb847:r<.93?0xf25a1d:0xb62e55);
            }
        }
    }
}
