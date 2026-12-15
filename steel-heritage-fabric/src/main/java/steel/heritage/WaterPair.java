package steel.heritage;

import static java.lang.Math.*;
import static steel.heritage.ElementMotion.Shape.*;
import static steel.heritage.FirePair.fade;
import static steel.heritage.FirePair.pop;
import steel.heritage.ElementMotion.Plot;
import steel.heritage.WandEffects.Tone;

record WaterPair(Tone other,long seed) implements PairMotion {
    static final double TAU=2*PI;
    static final int[] SPECTRUM={0xff344f,0xff8221,0xffeb54,0x65ff91,0x4ae3ff,0x416fff,0xbb50ff};
    private double v(int i){return ElementMotion.sample(seed,i);}
    private double phase(){return PI*v(0);}
    private static double unit(double n){return clamp(n,0,1);}
    public boolean followsTerrain(){return other==Tone.Earth || other==Tone.Venom;}
    public int ticks(){return other==Tone.Lightning?28:37;}
    public void draw(Plot out,double t){
        switch(other){
            case Air -> spout(out,t);
            case Ice,Lightning -> rain(out,t);
            case Earth -> mud(out,t);
            case Light -> prism(out,t);
            case Venom -> waves(out,t);
            case Nature -> lotus(out,t);
            case Cosmic -> tide(out,t);
            case Dark -> drain(out,t);
            case Void -> waterfall(out,t);
            default -> throw new IllegalStateException();
        }
    }
    private void pool(Plot out,double t,int c){
        for(int i=0;i<3;i++){
            double r=(.96-.18*i)*pop(6*t)*fade(t);
            out.shape(RING,0,.04+.015*i,0,r,phase()+t,0,c);
        }
    }

    private void spout(Plot out,double t){
        double g=pop(t*6)*fade(t);
        pool(out,t,0x44bdff);
        // Follow each stream all the way from the pool to its ballistic exit.
        for(int i=0;i<42;i++)for(int j=0;j<6;j++){
            double u=t*2.05-i*.031-.012*j;
            if(u<0 || u>1)continue;
            double b=phase()+2.4*i+min(.71,u)*11;
            double rise=clamp((u-.19)/.52,0,1),fly=max(0,(u-.71)/.29);
            double r=.18+.78*pow(max(0,1-u/.19),2)+.12*rise*rise+(.82+.16*v(i+1))*fly;
            double y=.09+1.35*rise+.99*fly-1.36*fly*fly;
            out.block(r*cos(b),y,r*sin(b),(.081-.009*j)*g,b,j==0?0xb1ffff:j<3?0x49ccff:0x1972e1);
        }
    }

    static void yellow(Plot out,double x,double y,double z,double dx,double dy,double dz,double seed,double power){
        arc((X,Y,Z,h,a,c)->out.block(X,Y,Z,h,a,c==0x3bbaff?0xffae00:0xffec17),x,y,z,dx,dy,dz,seed,power);
    }
    static void arc(Plot out,double x,double y,double z,double dx,double dy,double dz,double seed,double power){
        for(int j=0;j<=22;j++){
            double f=j/22.,k=.148*ElementMotion.zigzag(f,seed);
            out.block(x+dx*f+k,y+dy*f+.055*sin(PI*f),z+dz*f-k,.031*power,0,j%4==0?0x3bbaff:0xe1ffff);
        }
    }
    private void rain(Plot out,double t){
        boolean frozen=other==Tone.Ice;
        double px=0,py=0,pz=0;
        boolean previous=false;
        for(int i=0;i<14;i++){
            double hit=.29+.53*i/13.+.014*v(i+1),u=t-hit;
            double a=phase()+2.4*i+.17*v(i+20),r=.81*sqrt(i/13.);
            double x=r*cos(a),z=r*sin(a);
            if(u<-.29 || u>=.17)continue;
            if(u<0){
                double fall=1+u/.29;
                double y=.12+(1.45+.21*v(40+i))*(1-fall*fall);
                out.sprite(frozen?ICE_DROP:DROP,x,y,z,.17*pop(6*fall),a,0xffffff);
                if(!frozen && previous && (i+(int)(t*22))%3!=0)
                    yellow(out,px,py,pz,x-px,y-py,z-pz,a+floor(t*22),1);
                previous=true;px=x;py=y;pz=z;
                continue;
            }
            double f=u/.17;
            if(!frozen){
                out.shape(RING,x,.036,z,.26*pop(f),a,0,0x68d9ff);
                if(f<.75)yellow(out,x,.048,z,.45*cos(a),0,.45*sin(a),floor(t*38),1-f);
            }
            for(int j=0;j<7;j++){
                double b=a+TAU*j/7,d=.37*f;
                out.block(x+d*cos(b),.04+(.12+.18*v(j+64))*sin(PI*f),z+d*sin(b),
                        (frozen?.064:.03)*(1-f),b+6*f,j%2==0?0xc5ffff:0x48b9ff);
            }
        }
    }

    private void mud(Plot out,double t){
        double grow=pop(5*t)*fade(t);
        for(int x=-9;x<=9;x++)for(int z=-9;z<=9;z++){
            double a=atan2(z,x)+phase(),d=hypot(x,z)/9;
            if(d>grow*(.93+.055*cos(a*4)+.04*sin(7*a)))continue;
            double grain=v((x+9)*19+z+10);
            double wave=sin(18*d-12*t);
            out.block(x/9.,.038+.013*grain+.015*wave,z/9.,.058,0,
                wave>.86 && grain>.1?0xc28b54:grain>.55?0x845032:grain>-.36?0x683c29:0x482a21);
        }
        for(int i=0;i<22;i++){
            double u=unit((t-.1-.13*v(i+1))/.49),a=phase()+i*2.4,r=u*(.9+.22*v(24+i));
            double h=(.24+.19*v(48+i))*sin(PI*u);
            out.block(r*cos(a),.045+h,r*sin(a),(.052+.035*v(i+2))*grow,a,i%2==0?0x894726:0x60331a);
        }
    }

    private void prism(Plot out,double t){
        double g=pop(t*6)*fade(t),y=.97;
        out.sprite(DROP,0,y,0,.4*g,phase(),0xffffff);
        out.shape(BEAM,0,y+.52,0,.52*g,0,-1,0xffffff);
        for(int k=0;k<4;k++)for(int i=0;i<7;i++){
            double a=phase()+k*PI/2+(i-3)*.18;
            double half=.66*g,x=cos(a)*.8,z=sin(a)*.8;
            out.shape(BEAM,x*half,y-.6*half,z*half,half,a,-.6,SPECTRUM[i]);
            for(int j=3;j<20;j++){
                double d=j*.073*g;
                out.block(x*d,y-.6*d,z*d,.032*g,a,SPECTRUM[i]);
            }
        }
    }

    private void waves(Plot out,double t){
        for(int i=0;i<19;i++){
            double hit=.24+.38*i/18.,a=phase()+i*2.4,r=.85*sqrt(i/18.);
            double x=r*cos(a),z=r*sin(a),u=t-hit;
            if(u<-.24)continue;
            if(u<0){
                double f=1+u/.24;
                out.shape(DROP,x,.12+(1.6+.19*v(i+1))*(1-f*f),z,.17*pop(f*5),a,0,0xffffff);
            }else{
                double g=pop(19*u)*fade(t);
                out.shape(DISC,x,.038+i*.001,z,.25*g,a,0,0x4fb117);
                out.shape(VENOM_FOAM,x,.065,z,(.125+.03*sin(19*t+i))*g,a,0,0xffffff);
                out.sprite(VENOM_BUBBLE,x,.11+.25*(u*3%1),z,.066*g,a,0xbdff27);
            }
        }
    }

    private void lotus(Plot out,double t){
        pool(out,t,0x25b8f2);
        for(int i=0;i<5;i++){
            double a=phase()+i*TAU/5,r=.57+.07*v(i+1);
            out.shape(DISC,r*cos(a),.096, r*sin(a),.33*pop(t*6-.18*i)*fade(t),a,0,0x49ac54);
        }
        for(int i=0;i<14;i++){
            double a=phase()+i*TAU/7+(i>=7?.45:0);
            double open=pop((t-.18-.014*i)*3.6),g=open*fade(t);
            for(int j=0;j<9;j++){
                double f=j/8.,r=g*f*(i<7?.56:.33);
                for(int k=-1;k<=1;k++){
                    double w=k*.075*sin(PI*f)*g;
                    out.block(r*cos(a)-w*sin(a),.13+g*(.13*f+(i<7?.13:.38)*f*f),r*sin(a)+w*cos(a),
                            (.031+.034*sin(PI*f))*g,a,j>=7?0xffeefc:i<7?0xed4b98:0xff98ce);
                }
            }
        }
        out.shape(SUN,0,.26,0,.127*pop((t-.42)*5)*fade(t),phase(),0,0xffffff);
    }

    private void tide(Plot out,double t){
        double a=phase()+t*5,g=pop(t*5)*fade(t);
        out.shape(OCEAN_PLANET,0,.73,0,.47*g,a,0,0xffffff);
        out.shape(STONE,.93*cos(a),.73+.14*sin(a),.93*sin(a),.175*g,a,0,0xffffff);
        for(int i=0;i<90;i++){
            double b=TAU*i/90,r=(.45+.24*pow(cos(b-a),4)+.34*pop((t-.58)*3))*g;
            out.block(r*cos(b),.73+.14*sin(b),r*sin(b),.053*g,b,i%4==0?0x95faff:0x228eff);
            if(i%6==0)out.sprite(DROP,r*cos(b),.73+.14*sin(b),r*sin(b),.11*g,b,0xffffff);
        }
    }

    private void drain(Plot out,double t){
        double g=pop(t*6)*fade(t);
        out.shape(DISC,0,.05,0,.2*g,0,0,0x07021a);
        for(int i=0;i<6;i++)for(int j=0;j<87;j++){
            double f=j/86.,a=phase()+i*TAU/6+9*sqrt(f)-12*t,r=(.14+.84*f)*g;
            double h=.05+.41*sqrt(f)*g+.053*sin(3*a+13*t)*f;
            out.block(r*cos(a),h,r*sin(a),(.035+.045*f)*g,a,
                    (j+(int)(60*t))%24<4?0xccffff:i%3==0?0x09549f:i%3==1?0x2097ea:0x39dae9);
        }
    }

    private void waterfall(Plot out,double t){
        double g=pop(t*6)*fade(t),a=1.24+.18*v(1);
        var type=riftAt(ElementMotion.riftFrame(t));
        out.shape(type,-.34,1.68,0,.75*g,a,PI/2,0xffffff);
        out.shape(type,.21,.06,0,.89*g,a,PI/2,0xffffff);
        double flow=pop((t-.09)*5)*pop((.91-t)*5);
        for(int i=-6;i<=6;i++)for(int j=0;j<32;j++){
            double u=(j/32.+2.2*t+.08*v(i+7))%1;
            double w=i*.089*flow,d=.54*pop(u)+.038*sin(i+u*8);
            out.block(-.34+w*cos(a)+d*sin(a),1.68-1.55*u*u,w*sin(a)-d*cos(a),.059*flow,a,
                    u>.92 || j%14==0?0xb9ffff:i%3==0?0x50dcff:i%2==0?0x196ee8:0x20abff);
        }
        for(int i=0;i<30;i++){
            double u=(3*t+i*.618)%1;
            out.shape(PUFF,.23+.26*u,.11+.26*sin(PI*u),.63*v(i+18),.114*flow*sin(PI*u),a,0,0xffffff);
        }
    }
}
