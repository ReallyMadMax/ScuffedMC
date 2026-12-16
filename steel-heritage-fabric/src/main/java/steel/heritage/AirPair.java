package steel.heritage;

import static java.lang.Math.*;
import static steel.heritage.ElementMotion.Shape.*;
import static steel.heritage.FirePair.fade;
import static steel.heritage.FirePair.pop;
import steel.heritage.ElementMotion.Plot;
import steel.heritage.WandEffects.Tone;

record AirPair(Tone other,long seed) implements PairMotion {
    private double v(int n){return ElementMotion.sample(seed,n);}
    private double phase(){return PI*v(0);}
    public int ticks(){return other==Tone.Lightning?29:36;}
    public void draw(Plot out,double t){
        switch(other){
            case Ice,Earth -> debris(out,t);
            case Lightning,Venom -> cloud(out,t);
            case Light -> aurora(out,t);
            case Nature -> cherry(out,t);
            case Cosmic -> galaxy(out,t);
            case Dark -> sink(out,t);
            case Void -> vortex(out,t);
            default -> throw new IllegalStateException();
        }
    }
    private void debris(Plot out,double t){
        boolean ice=other==Tone.Ice;
        double g=pop(t*5)*fade(t);
        if(ice)out.shape(ICEBERG,0,.59*g,0,.59*g,phase(),0,0xffffff);
        for(int i=0;i<4;i++)for(int j=0;j<42;j++){
            double u=j/41.,h=(i+u)/4,a=phase()+i*1.7+u*4.2-15*t;
            double r=(ice?.77:.22)+.44*h*h+.06*sin(7*h+10*t);
            out.block(r*g*cos(a),(.06+1.42*h)*g,r*g*sin(a),.058*g*sin(PI*u),a,
                    ice?0xa2ebff:j%4==0?0xe9cb98:0xb08659);
        }
        for(int i=0;i<(ice?125:22);i++){
            double u=(t*1.6+.5+.5*v(i+1))%1,a=phase()+i*2.4-12*t;
            double r=g*(ice?.39+.62*u:.21+.62*u*u);
            double h=.05+1.48*g*u,s=g*sin(PI*u);
            if(ice)out.block(r*cos(a),h,r*sin(a),(.038+.014*v(i+127))*s,a,0xf6ffff);
            else out.shape(STONE,r*cos(a),h,r*sin(a),(.123+.064*v(i+127))*s,a+t*7,0,0xffffff);
        }
    }
    private void cloud(Plot out,double t){
        boolean gas=other==Tone.Venom;
        double g=pop(t*6)*fade(t),height=gas?.73:1.78;
        for(int i=0;i<14;i++){
            double a=phase()+2.4*i+t*1.8,r=.73*sqrt(i/13.);
            double y=height+.12*sin(4*t+i)+.17*(1-r);
            out.shape(gas?GAS:CLOUD,r*g*cos(a),y*g,r*g*sin(a),(.34+.07*v(i+1))*g,a,0,0xffffff);
        }
        if(gas){
            for(int i=0;i<19;i++){
                double u=(t*2+.5+.5*v(i+1))%1,a=i*2.4+phase()+t,r=.9*g;
                out.sprite(VENOM_BUBBLE,r*cos(a),.28+.87*u,r*sin(a),.085*sin(PI*u)*g,a,0xa8ff44);
            }
        }else if(t>.18 && t<.87){
            new ElementMotion(out,Tone.Lightning,(t-.18)/.69,seed).draw(Tone.Lightning);
        }
    }
    private void aurora(Plot out,double t){
        double g=pop(t*5)*fade(t);
        for(int i=0;i<2;i++)for(int j=0;j<49;j++){
            double f=j/48.,z=2.2*(f-.5),w=7*f+phase()+i*2+4*t;
            double x=.31*sin(w)+.37*(i-.5),y=.51+.21*sin(w+2*f)+.27*i;
            double h=(.74+.16*sin(2*w)+.11*v(1+j))*g*sin(PI*f);
            out.shape(BEAM,x,y+h*.5,z,h*.5,0,1,i==0?0x27ffb0:0x4feaff);
            out.sprite(MIST,x,y+h*.83,z,.19*h,0,i==0?0x39ccff:0xaf52ff);
            out.block(x,y,z,.032*g*sin(PI*f),0,i==0?0x68ffbb:0x57dfff);
        }
    }
    private void cherry(Plot out,double t){
        double wind=phase(),g=pop(6*t)*fade(t);
        for(int i=0;i<86;i++){
            double u=(1.5*t+.5+.5*v(i+1))%1,a=i*2.4+8*u;
            double d=1.98*u-.99,w=.84*v(i+91)+.15*sin(a);
            double y=.12+(1-u)*(1.3+.47*v(i+185))+.095*sin(a*1.4);
            out.sprite(LEAF,d*cos(wind)-w*sin(wind),y,w*cos(wind)+d*sin(wind),
                (.07+.026*v(i+280))*sin(PI*u)*g,a,i%3==0?0xffe6f4:i%2==0?0xffaccf:0xff629d);
        }
    }
    private void sink(Plot out,double t){
        var stage=new PairStage(out,t,seed);
        double g=stage.grow();
        stage.core(1,.32*g);
        for(int side=-1;side<=1;side+=2)for(int i=0;i<4;i++)for(int j=0;j<48;j++){
            double f=(j/48.+1.4*t)%1,r=(.16+.71*(1-f)*(1-f))*g;
            double a=phase()+i*PI/2+side*(6*f-3*t);
            double h=1+side*(1-f)*g;
            if(f>.76)continue;
            out.block(r*cos(a),h,r*sin(a),(.024+.022*sin(PI*f))*g*pop(f*10),a,
                j%12<3?0xb4fff5:i%2==0?0x7c5fc3:0x64b9c6);
        }
    }
    private void galaxy(Plot out,double t){
        double g=pop(t*6)*fade(t);
        for(int i=0;i<2;i++)for(int j=0;j<135;j++){
            double f=j/134.,a=phase()+i*PI+5.5*f-6*t,r=(.06+.98*f+.069*v(j+1))*g;
            double x=r*cos(a),z=r*sin(a),y=.61+.38*z+.12*v(j+140);
            if(j==108)out.shape(i==0?OCEAN_PLANET:RINGED_PLANET,x,y,z,.17*g,a,0,0xffffff);
            else out.block(x,y,z,(.048-.028*f)*g,a,j%4==0?0xffffff:i==0?0x80dfff:0xcf75ff);
        }
        out.sprite(STAR,0,.61,0,.35*g,phase()+t,0xffe1ff);
    }

    // Both the star field and the stepped lips sample the same helical strip.
    private record Point(float x,float y,float z,float half){
        void vertex(PortalSurface out,int side){out.vertex(x,y+side*half,z);}
    }
    private static Point point(double angle,double layer,double f){
        double a=angle+4.45*f,r=.23+.64*layer*layer+.076*sin(a*2);
        return new Point((float)(r*cos(a)),(float)(1.28*layer+.38*f),(float)(r*sin(a)),
                (float)(.14*pow(max(0,sin(PI*f)),.65)));
    }
    static void ribbon(PortalSurface vertices,double angle,double layer){
        Point a=point(angle,layer,0);
        for(int j=1;j<=48;j++){
            Point b=point(angle,layer,j/48.);
            for(int side=-1;side<=1;side+=2){
                a.vertex(vertices,side);b.vertex(vertices,side);
                b.vertex(vertices,-side);a.vertex(vertices,-side);
            }
            a=b;
        }
    }
    private void vortex(Plot out,double t){
        double g=pop(t*5)*fade(t);
        for(int i=0;i<5;i++){
            double layer=i/4.,a=phase()+i*2.4-t*(11-3*layer);
            out.shape(VOID_WIND,0,.08,0,g,a,layer,0xffffff);
            for(int j=1;j<48;j++){
                Point p=point(a,layer,j/48.);
                double x=p.x*g,y=.08+p.y*g,z=p.z*g,w=g*p.half;
                out.block(x,y-w,z,.024*g,0,0xa354e5);
                out.block(x,y+w,z,.026*g,0,0xe7a3ff);
            }
        }
    }
}
