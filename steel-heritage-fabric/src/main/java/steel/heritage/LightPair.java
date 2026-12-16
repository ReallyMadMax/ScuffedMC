package steel.heritage;

import static java.lang.Math.*;
import static steel.heritage.ElementMotion.Shape.*;
import static steel.heritage.FirePair.*;
import steel.heritage.ElementMotion.Plot;
import steel.heritage.WandEffects.Tone;

record LightPair(Tone other,long seed) implements PairMotion {
    static final float ECLIPSE_Y=.87f;
    static float eclipseYaw(ImpactFace face,net.minecraft.world.phys.Vec3 delta){
        var d=face.rotation.transformInverse(new org.joml.Vector3f((float)delta.x,(float)delta.y,(float)delta.z));
        return d.x*d.x+d.z*d.z<1e-6f?(float)(PI/2):(float)atan2(d.z,-d.x);
    }
    public int ticks(){return 38;}
    public void draw(Plot out,double t){
        var s=new PairStage(out,t,seed);
        double g=s.grow(),a=s.angle();
        switch(other){
            case Venom -> {
                for(int i=0;i<14;i++){
                    double b=a+i*2.4,r=.78*sqrt(i/13.),x=r*cos(b),z=r*sin(b);
                    double y=.27+.55*t+.23*s.v(i+1),h=g*(.14+.06*s.v(i+21));
                    double burst=clamp((t-.31-.034*i)/.2,0,1);
                    if(burst>0){
                        for(int k=0;k<7;k++){
                            double f=b+2*PI*k/7;
                            s.ray(x,y,z,f,.75*sin(3*f),.69*sin(PI*burst),k%2==0?0x43ff37:0xafff37);
                        }
                        continue;
                    }
                    double pulse=pow(max(0,cos(11*t-i*.59)),3);
                    out.sprite(VENOM_BUBBLE,x,y,z,h,b,0x69f559);
                    out.sprite(MIST,x,y,z,h*(.8+1.6*pulse),0,0xb0ff17);
                    out.sprite(STAR,x,y,z,h*pulse,b,0xf8ff93);
                }
            }
            case Nature -> {
                double grow=pop(t*2.4),y=1.08*grow,b=1.24+.49*sin(5*t+a);
                for(int i=0;i<19;i++)out.block(0,y*i/19,0,.05*g,0,0x5aaa19);
                for(int k:new int[]{-1,1})out.shape(SPROUT,0,.48*y,.13*k*g,.22*g,k*1.57,0,0xffffff);
                double h=pop((t-.24)*5)*g;
                for(int i=0;i<16;i++){
                    double f=PI*i/8,x=cos(f)*cos(b),z=-cos(f)*sin(b);
                    for(int j=0;j<7;j++){
                        double r=j*.073*h;
                        out.block(x*r,y+r*sin(f),z*r,(j<3?.086:j==6?.048:.07)*h,b,
                                j<3?0x793619:j==3?0xff9500:0xffdb11);
                    }
                    s.ray(0,y,0,atan2(z,x),sin(f),pop((t-.57)*4)*h,0xffea47);
                }
            }
            case Cosmic -> {
                double x=0,y=0,z=0;
                for(int i=0;i<10;i++){
                    double f=a+.87*i,r=.68+.2*s.v(i+1);
                    double X=r*cos(f),Y=.27+.135*i+.15*s.v(i+15),Z=r*sin(f);
                    double u=pop((t-.068*i)*11);
                    if(i>0)for(int j=0;j<30;j++){
                        double q=j*u/30;
                        out.block(x+(X-x)*q,y+(Y-y)*q,z+(Z-z)*q,.015*u*g,0,0x86caff);
                    }
                    out.sprite(STAR,X,Y,Z,(.13+.038*sin(17*t+i))*g*u,a,0xfffac3);
                    x=X;y=Y;z=Z;
                }
            }
            case Dark -> {
                double shift=1.19*cos(PI*t),y=ECLIPSE_Y;
                // Keep the sun between two separate, depth-writing moons. Each
                // crosses a different face, so a side view reveals both bodies.
                double sun=.45*g,moon=.49*g;
                out.sprite(DISC,0,y,0,sun,0,0xffed79);
                for(int side=-1;side<=1;side+=2)
                    out.sprite(DISC,1.04*side*g,y,side*shift,moon,0,0x070314);
                double light=pop(abs(shift)*3.6);
                if(light<.001)break;
                for(int i=0;i<32;i++){
                    double b=a+i*PI/16,dy=sin(b),dz=cos(b);
                    double len=(.45+.14*s.v(i+2))*g*light;
                    s.ray(0,y+sun*dy,sun*dz,copySign(PI/2,dz),dy,len,0xffc446);
                }
                out.sprite(STAR,.14,y+.29,.34,.23*g*exp(-350*pow(t-.59,2)),a,0xffffff);
            }
            case Void -> {
                s.tear(0,.94,0,.98*g,.22*s.v(1),-.16);
                for(int i=0;i<14;i++){
                    double f=a+2.4*i,h=.94+.63*s.v(i+4);
                    if(i%2==0)s.ray(0,h,0,f,.49*s.v(i+22),(.77+.28*s.v(i+52))*g,0xffef94);
                    out.sprite(STAR,.11*cos(f),h,.23*sin(f),.088*g*abs(sin(8*t+i)),f,0xfff6ab);
                }
            }
            default -> throw new IllegalStateException();
        }
    }
}
