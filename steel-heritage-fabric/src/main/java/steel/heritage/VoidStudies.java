package steel.heritage;

import static java.lang.Math.*;
import static steel.heritage.ElementMotion.Shape.*;
import steel.heritage.ElementMotion.Plot;

/** Void impacts in the local frame of the struck surface. */
final class VoidStudies {
    static void earth(PairStage s){
        Plot out=s.out();
        double t=s.t(),a=s.angle(),g=s.grow(),y=.96;
        out.shape(VOID_CORE,0,y,0,.45*g,a,0,0xffffff);
        out.sprite(RING,0,y,0,.47*g,a,0x9a63ea);
        int count=4+SpellVariant.index(s.seed(),3);
        double tilt=.74+.24*s.v(1),axis=PI*s.v(23);
        double orbit=a+(s.v(2)<0?-1:1)*t*(5.4+.56*s.v(3));
        for(int i=0;i<count;i++){
            double b=orbit+2*PI*i/count,r=(.94+.036*s.v(4+i))*g;
            double x=r*cos(b)*cos(tilt),z=r*sin(b);
            double size=(.246+.039*s.v(10+i))*g;
            out.shape(BOULDER,x*cos(axis)-z*sin(axis),y+r*cos(b)*sin(tilt),
                    x*sin(axis)+z*cos(axis),size,b+3*t*s.v(16+i),0,0xffffff);
        }
    }

    // Stepped, fast-changing forks. Incoming and outgoing segments share endpoints.
    static void zap(PairStage s,double x,double y,double z,double X,double Y,double Z,double phase,int rim,int core){
        double dx=X-x,dy=Y-y,dz=Z-z;
        for(int j=0;j<=39;j++){
            double f=j/39.,u=.127*ElementMotion.zigzag(f,phase),v=.114*ElementMotion.zigzag(f,phase+3);
            double px=x+dx*f+u,py=y+dy*f+v,pz=z+dz*f-u;
            double h=.034*s.grow();
            s.out().block(px,py,pz,h,0,rim);
            s.out().block(px+h*.67,py+h*.46,pz,h*.73,0,core);
        }
    }

    static void lightning(PairStage s){
        Plot out=s.out();
        double a=s.angle(),t=s.t(),g=s.grow();
        int pulse=(int)(9*t);
        for(int i=0;i<3;i++){
            double b=a+2.3*t+i*2*PI/3,c=b+2*PI/3;
            double x=.76*cos(b),y=.93+.56*sin(b+a),z=.76*sin(b);
            out.shape(VOID_CORE,x,y,z,.258*g,b,0,0xffffff);
            out.sprite(RING,x,y,z,.282*g,b,0xb487ff);
            if(i==pulse%3)continue;
            zap(s,x,y,z,.76*cos(c),.93+.56*sin(c+a),.76*sin(c),b+pulse,0xffb000,0xfff438);
            // Two gates discharge on each beat. Anchor a thin fork to each active rim.
            int key=3*pulse+i;
            double dir=b+.65*s.v(10+key),up=.68*s.v(42+key);
            double flat=sqrt(1-up*up),length=.38+.1*s.v(75+key);
            for(int j=0;j<=18;j++){
                double f=j/18.,d=(.248+length*f)*g;
                double bend=.052*ElementMotion.zigzag(f,dir+pulse)*g;
                out.block(x+d*flat*cos(dir)-bend*sin(dir),y+d*up+bend,
                        z+d*flat*sin(dir)+bend*cos(dir),(.028-.016*f)*g,0,j%4==0?0xffbd03:0xfff438);
            }
        }
    }
}
