package steel.heritage;

import static java.lang.Math.*;
import static steel.heritage.ElementMotion.Shape.*;
import static steel.heritage.FirePair.*;
import steel.heritage.ElementMotion.Plot;
import steel.heritage.WandEffects.Tone;

/** Common geometry in impact-local coordinates, sampled from the same clock and cast seed. */
record PairStage(Plot out,double t,long seed) {
    double v(int i){return ElementMotion.sample(seed,i);}
    double angle(){return PI*v(0);}
    double grow(){return pop(6*t)*fade(t);}
    void ray(double x,double y,double z,double a,double up,double length,int color){
        double h=length*.5,r=h*sqrt(1-up*up);
        out.shape(BEAM,x+r*cos(a),y+h*up,z+r*sin(a),h,a,up,color);
    }
    void tear(double x,double y,double z,double size,double yaw,double tilt){
        out.shape(riftAt(ElementMotion.riftFrame(t)),x,y,z,size,yaw,tilt,0xffffff);
    }
    void core(double y,double r){
        out.sprite(RING,0,y,0,r*1.12,0,0x885aff);
        out.sprite(DISC,0,y,0,r,0,0x060119);
    }
    void strike(double start,double duration,double base){
        double f=(t-start)/duration;
        if(f<0 || f>=1)return;
        Plot bolt=(x,y,z,h,a,c)->out.block(x,y+base,z,h,a,c);
        new ElementMotion(bolt,Tone.Lightning,.35*f,seed).draw(Tone.Lightning);
    }
}
