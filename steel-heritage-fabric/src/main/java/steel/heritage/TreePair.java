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
            double yaw=.21*s.v(2);
            s.tear(0,.94*g,0,.94*g,yaw,0);
            for(int side=-1;side<=1;side+=2)for(int j=0;j<=50;j++){
                double f=j/50.,angle=PI*f,twist=6*angle+side*a;
                double d=side*(.13+.47*sin(angle))+.065*cos(twist),z=.10*sin(twist);
                double y=(.05+1.80*f)*g;
                for(int k=0;k<=(j%6==3?4:0);k++){
                    double r=(d+side*k*.049)*g;
                    out.block(r*cos(yaw)+z*sin(yaw),y+.038*k*g,z*cos(yaw)-r*sin(yaw),
                        (.077-.012*k)*g,yaw,k>0?0xb5ffcd:j%3==0?0x7139ac:0x256650);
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
