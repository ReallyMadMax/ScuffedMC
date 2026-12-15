package steel.heritage;

import static java.lang.Math.*;
import static steel.heritage.ElementMotion.Shape.*;
import static steel.heritage.FirePair.*;
import steel.heritage.ElementMotion.Plot;
import steel.heritage.WandEffects.Tone;

record TreePair(Tone other,long seed) implements PairMotion {
    public int ticks(){return 43;}
    public void draw(Plot out,double t){
        var s=new PairStage(out,t,seed);
        double a=s.angle(),g=s.grow();
        if(other==Tone.Void){
            for(int i=0;i<5;i++){
                double b=a+i*1.257,r=.69+.13*s.v(i+1);
                s.tear(r*cos(b),.065,r*sin(b),.31*g,b,PI/2);
                for(int j=0;j<=42;j++){
                    double f=j/42.*pop((t-.035*i)*2.7),h=sin(PI*f);
                    double c=b+3.77*f+.23*sin(12*f+4*t),d=r*(1-.64*h);
                    double x=d*cos(c),y=.08+h*(.83+.35*s.v(i+9)),z=d*sin(c);
                    out.block(x,y,z,(.078-.029*f)*g,c,j%8==0?0xe98eff:i%2==0?0x6230a3:0x2c897e);
                    if(j%8==0)out.block(x+.082*cos(c),y+.05,z+.082*sin(c),.035*g,c,0x9affd0);
                }
            }
            return;
        }
        boolean dark=other==Tone.Dark;
        double base=dark?0:.79*g;
        if(!dark)out.shape(OCEAN_PLANET,0,.45*g,0,.46*g,a+t,0,0xffffff);
        double h=PlantMotion.tree(out,dark?t:max(0,(t-.12)/.88),seed,base,dark?.92:.65);
        if(!dark)for(int i=0;i<30;i++){
            double f=a+i*2.4,r=h*(.59+.18*s.v(i+1));
            out.sprite(STAR,r*cos(f),base+h*(1.45+.37*s.v(i+32)),r*sin(f),.12*h,f+t,i%2==0?0xffdf7c:0x97eaff);
        }
        if(dark)for(int i=0;i<9;i++)for(int j=0;j<19;j++){
            double b=a+.698*i+.15*sin(.45*j),r=.05*j*pop(2*t);
            out.block(r*cos(b),.04,r*sin(b),(.079-.003*j)*g,b,j%5==1?0x5d265f:0x0f0917);
        }

    }
}
