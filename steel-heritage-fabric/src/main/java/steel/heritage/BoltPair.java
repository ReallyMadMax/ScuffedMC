package steel.heritage;

import static java.lang.Math.*;
import static steel.heritage.ElementMotion.Shape.*;
import static steel.heritage.FirePair.*;
import steel.heritage.ElementMotion.Plot;
import steel.heritage.WandEffects.Tone;

record BoltPair(Tone other,long seed) implements PairMotion {
    public int ticks(){return other==Tone.Nature?43:other==Tone.Light?18:27;}
    static void colored(Plot out,double t,long seed,Tone tone){
        var stage=new PairStage(out,t,seed);
        Plot bolt=(x,y,z,h,b,c)->{
            boolean inner=c==0xfffee1;
            int color=switch(tone){
                case Fire -> inner?0xff7969:0xff0612;
                default -> 0xffffff;
            };
            out.block(x,y,z,h,b,color);
            if(tone==Tone.Light && c==0xff9d0d && abs(y*4-rint(y*4))<.05)
                stage.ray(x,y,z,stage.angle()+y*9,.18*sin(y*10),17*h,0xffffff);
        };
        new ElementMotion(bolt,Tone.Lightning,t,seed).draw(Tone.Lightning);
        out.sprite(STAR,0,.1,0,.15*stage.grow(),stage.angle(),tone==Tone.Fire?0xff1022:0xffffff);
    }
    public void draw(Plot out,double t){
        var s=new PairStage(out,t,seed);
        double a=s.angle(),g=s.grow();
        switch(other){
            case Light -> colored(out,t,seed,other);
            case Dark -> {
                new ElementMotion(out,Tone.Dark,t,seed).draw(Tone.Dark);
                out.sprite(MIST,0,.55,0,.37*g,a,0x8b22ff);
                for(int i=0;i<4;i++){
                    double pulse=t*6+i*.25,b=a+floor(pulse)*2.4+i*PI/2;
                    double r=g*pop((pulse%1)*3);
                    VoidStudies.zap(s,0,.55,0,r*cos(b),.55+r*(.46+.81*sin(b)),r*sin(b),b,0xc782ff,0x26053b);
                }
            }
            case Venom -> {
                double x=0,y=.05,z=0;
                for(int i=0;i<8;i++){
                    double b=a+i*2.4,r=.54+.21*s.v(i+1),u=t*10-i-1;
                    double X=r*cos(b),Y=.36+.13*i+.14*s.v(i+12),Z=r*sin(b);
                    if(u>-.45 && u<.55)WaterPair.yellow(out,x,y,z,X-x,Y-y,Z-z,b,1.15);
                    if(u<.3)out.sprite(VENOM_BUBBLE,X,Y,Z,.19*g*pop((.3-u)*4),b,0xadff29);
                    if(u>0 && u<1.6)out.sprite(STAR,X,Y,Z,.27*sin(u*PI/1.6),b,0xb3fffe);
                    x=X;y=Y;z=Z;
                }
            }
            case Nature -> {
                double split=pop((t-.57)*3);
                PlantMotion.tree(out,t*1.7,seed,0,.82);
                s.strike(.51,.31,.65*(1-split));
            }
            case Cosmic -> {
                out.sprite(STAR,0,.86,0,.29*g,a+4*t,0xf1ffff);
                for(int i=0;i<8;i++){
                    double b=a+i*PI/4+t*.69,r=.81*g,y=.86+.57*sin(3*b);
                    out.sprite(STAR,r*cos(b),y,r*sin(b),.117*g,b,0xffd68c);
                }
                for(int i=0;i<2;i++){
                    double beat=8*t+i*.56;
                    if(beat%1>.78)continue;
                    double b=a+PI/4*floor(beat*3)+t*.69,c=b+PI/4*(2+i),r=.81*g;
                    VoidStudies.zap(s,r*cos(b),.86+.57*sin(3*b),r*sin(b),
                        r*cos(c),.86+.57*sin(3*c),r*sin(c),floor(beat)+i,0xffb000,0xfff438);
                }
            }
            case Void -> VoidStudies.lightning(s);
            default -> throw new IllegalStateException();
        }
    }
}
