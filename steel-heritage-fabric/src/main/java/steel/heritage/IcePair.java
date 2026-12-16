package steel.heritage;

import static java.lang.Math.*;
import static steel.heritage.ElementMotion.Shape.*;
import static steel.heritage.FirePair.fade;
import static steel.heritage.FirePair.pop;
import steel.heritage.ElementMotion.Plot;
import steel.heritage.WandEffects.Tone;

record IcePair(Tone other,long seed) implements PairMotion {
    private double v(int n){return ElementMotion.sample(seed,n);}
    private double phase(){return PI*v(0);}
    public int ticks(){return other==Tone.Lightning?29:35;}
    public boolean followsTerrain(){return other==Tone.Dark;}

    public void draw(Plot out,double t){
        double g=pop(4*t)*fade(t);
        switch(other){
            case Earth -> new ElementMotion(out,Tone.Ice,t,seed).iceberg();
            case Lightning -> thunder(out,t);
            case Light -> sundog(out,t,g);
            case Venom -> poison(out,t,g);
            case Nature -> tree(out,t);
            case Cosmic -> icePlanet(out,t,g);
            case Dark -> blackIce(out,t,g);
            case Void -> {
                out.shape(VOID_CORE,0,.81,0,.49*g,phase(),0,0xffffff);
                // A hollow crown of ice opens around the exposed portal.
                for(int i=0;i<9;i++){
                    double b=phase()+2*PI*i/9;
                    double r=.59*g,h=(.39+.18*v(i+1))*g;
                    double tilt=.37+.1*v(i+12);
                    out.shape(ICE_DROP,r*cos(b),h,r*sin(b),h,PI/2-b,tilt,0xffffff);
                    out.sprite(STAR,r*cos(b),h*1.75,r*sin(b),.104*g,b,0xbdffff);
                    for(int j=0;j<12;j++){
                        double f=j/12.,c=b+f*.7;
                        out.block(.51*g*cos(c),.81+.4*g*sin(c),.51*g*sin(c),.033*g,b,0x99f9ff);
                    }
                }
            }
            default -> throw new IllegalStateException();
        }
    }

    private void thunder(Plot out,double t){
        double u=clamp((t-.49)/.49,0,1);
        double s=.79*pop(3.6*t);
        if(u==0)out.shape(ICEBERG,0,s,0,s,phase(),0,0xffffff);
        if(t>=.42 && t<.68){
            Plot bolt=new Plot(){
                public void block(double x,double y,double z,double size,double spin,int c){
                    out.block(x,s*1.83+y*.57,z,size,spin,c);
                }
            };
            new ElementMotion(bolt,Tone.Lightning,(t-.42)*1.32,seed).draw(Tone.Lightning);
        }
        if(u>0 && u<1)for(int i=0;i<68;i++){
            double a=phase()+2.4*i,r=.29*abs(v(i+53))+(.85+.27*v(i+1))*pop(u);
            double h=(1-u)*(.72+.54*v(i+70))+(.42+.32*v(i+140))*sin(PI*u);
            double size=(.084+.044*v(i+210))*(1-u);
            if(i%6==0)out.shape(ICE_DROP,r*cos(a),h,r*sin(a),size*1.8,a+u*7,0,0xffffff);
            else out.block(r*cos(a),h,r*sin(a),size,a+u*7,i%2==0?0x65dfff:0xffffff);
        }
    }

    private void sundog(Plot out,double t,double g){
        out.shape(ICEBERG,0,.66*g,0,.66*g,phase(),0,0xffffff);
        var stage=new PairStage(out,t,seed);
        for(int i=0;i<13;i++){
            double a=phase()+i*2.4,r=.67+.32*v(i+1);
            stage.ray(r*cos(a),2.05,r*sin(a),a+PI,-.84,1.61*g,0xfff4b1);
            out.sprite(STAR,r*cos(a),1.84,r*sin(a),.084*g,a,0xfffbea);
        }
        for(int i=0;i<7;i++)out.shape(RING,0,.043+i*.002,0,(.73+.064*i)*g,phase(),0,WaterPair.SPECTRUM[i]);
    }

    private void poison(Plot out,double t,double g){
        out.shape(ICEBERG,0,.86*g,0,.86*g,phase(),0,0xffffff);
        for(int i=0;i<10;i++){
            double a=phase()+i*2.4,u=g;
            double puff=(2.1*t+.5+.5*v(i+1))%1;
            double dist=.43+.41*puff;
            out.shape(GAS,dist*cos(a),.27+.88*puff,dist*sin(a),(.12+.13*puff)*sin(PI*puff)*g,a+t,0,0xffffff);
            for(int j=0;j<12;j++){
                double f=j/11.,r=.34+.62*f*u;
                out.block(r*cos(a),.052,r*sin(a),.069*u,0,j%3==0?0xbffc22:0x59c407);
            }
            double size=.12*u*(.7+.3*sin(t*23+i));
            out.shape(VENOM_FOAM,.84*cos(a),size,.84*sin(a),size,a,0,0xffffff);
            out.sprite(VENOM_BUBBLE,.76*cos(a),.16+.46*((t*2+i*.32)%1),.76*sin(a),.073*u,a,0xa3ff1b);
        }
    }

    private void tree(Plot out,double t){
        double size=PlantMotion.tree(out,t,seed,0,.89);
        for(int i=0;i<11;i++){
            double a=phase()+i*2.4,r=size*(.45+.16*v(i+1));
            out.shape(ICE_DROP,r*cos(a),size*(1.26+.21*v(i+13)),r*sin(a),.094*size,a,0,0xffffff);
        }
    }

    private void icePlanet(Plot out,double t,double g){
        out.shape(ICE_WORLD,0,.83,0,.48*g,phase()+1.7*t,0,0xffffff);
        for(int i=0;i<132;i++){
            double a=phase()+2.4*i+4*t,r=(.83+.16*v(i+1))*g;
            double x=r*cos(a),y=.83+.49*r*sin(a+.24*phase()),z=r*sin(a);
            if(i%6==0)out.shape(ICE_DROP,x,y,z,.092*g,a,0,0xffffff);
            else out.block(x,y,z,.033*g,a,i%3==0?0x94d6ff:0xdadaff);
            if(i%13==0)out.sprite(STAR,x,y,z,.12*g,a,0xffffff);
        }
    }

    private void blackIce(Plot out,double t,double g){
        if(t>=.73){
            double f=(t-.73)/.27;
            for(int i=0;i<44;i++){
                double a=phase()+i*2.4,d=(.8+.45*v(45+i))*pop(f);
                double h=.39*(1-f)+(.69+.47*v(i+1))*sin(PI*f);
                out.block(d*cos(a),h,d*sin(a),(.099+.044*v(92+i))*(1-f*f),a+7*f,
                    i%4==0?0xc6faff:i%3==0?0x527adc:0x17102e);
            }
            return;
        }
        // Six black crystal blades grow along the surface, each with opposing side branches.
        for(int i=0;i<6;i++){
            double a=phase()+i*PI/3,reach=g*(.97+.09*v(i+1));
            for(int j=0;j<17;j++){
                double f=j/16.,x=f*reach*cos(a),z=f*reach*sin(a);
                double h=(.048+.15*(1-f))*g;
                out.block(x,h,z,.072*g,0,0x100c25);
                out.block(x,h+.063*g,z,.036*g,0,abs(t*2-f-.48)<.075?0xd0ffff:0x4663af);
                if(j!=6 && j!=11)continue;
                for(int sign=-1;sign<=1;sign+=2)for(int k=1;k<=7;k++){
                    double b=a+sign*PI/3,r=k*.05*reach;
                    double xx=x+r*cos(b),zz=z+r*sin(b);
                    out.block(xx,.07,zz,.057*g,0,0x201540);
                    out.block(xx,.124,zz,.023*g,0,0x769be7);
                }
            }
        }
        out.shape(ICEBERG,0,.41*g,0,.41*g,phase(),0,0xffffff);
    }
}
