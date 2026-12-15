package steel.heritage;

import static java.lang.Math.*;
import static steel.heritage.ElementMotion.Shape.*;
import steel.heritage.ElementMotion.Plot;
import steel.heritage.WandEffects.Tone;

/** Impact-local choreography. Steam and firestorms have their own paths in ElementFusion. */
record FirePair(Tone other,long seed) implements PairMotion {
    public boolean followsTerrain(){return other==Tone.Earth;}
    public int ticks(){return switch(other){
        case Lightning -> 25;
        case Nature,Ice -> 40;
        case Light -> 26;
        default -> 34;
    };}
    private double v(int i){return ElementMotion.sample(seed,i);}
    private double angle(){return PI*v(0);}
    static double pop(double t){double x=1-clamp(t,0,1);return 1-x*x*x;}
    static double fade(double t){return pop((1-t)*5);}
    public void draw(Plot out,double t){
        switch(other){
            case Ice -> freeze(out,t);
            case Earth -> lava(out,t);
            case Lightning -> strike(out,t);
            case Light -> sun(out,t,false);
            case Venom -> toxic(out,t);
            case Nature -> wildfire(out,t);
            case Cosmic -> sun(out,t,true);
            case Dark -> ember(out,t);
            case Void -> furnace(out,t);
            default -> throw new IllegalStateException();
        }
    }

    static double crack(QuenchVolume.Face p,double t){
        double h=p.y()+1;
        if(h>clamp((t-.27)*5,0,2))return 0;
        double seam=abs(sin(atan2(p.x(),p.z())*3+1.6*h+.44*sin(12*h)));
        return seam<.33?1-seam*2:0;
    }
    private void freeze(Plot out,double t){
        double melt=pop((t-.68)*4);
        double size=.84*pop((t-.08)*4)*(1-melt);
        ElementMotion.flame(out,t,0,angle(),0,.03,0,1.52*pop(10*t)*(1-melt));
        if(size>0)out.shape(FROZEN_FIRE,0,size,0,size,angle(),0,0xffffff);
        for(int i=0;i<16;i++){
            double u=clamp((t-.66-.04*v(i+1))/.31,0,1);
            if(u<=0 || u>=1)continue;
            double a=angle()+2.4*i,r=(.7+.28*v(20+i))*pop(u);
            double h=.35+(.72+.35*v(40+i))*u;
            out.sprite(i%2==0?PUFF:WISP,r*cos(a),h,r*sin(a),.27*sin(PI*u),a,0xffffff);
            out.block(r*cos(a),.08+.6*sin(PI*u),r*sin(a),.079*(1-u),a,0x75e7ff);
        }
    }

    private void lava(Plot out,double t){
        double radius=pop(4*t)*fade(t);
        for(int x=-10;x<=10;x++)for(int z=-10;z<=10;z++){
            double a=atan2(z,x)+angle(),d=hypot(x,z)/10;
            double depth=radius*(.94+.04*sin(5*a)+.04*cos(3*a))-d;
            if(depth<0)continue;
            double flow=sin(13*d-9*t+2*sin(3*a))+cos(1.4*x+.8*z+6*t)+v(1+(x+10)*21+z+10);
            int c=depth<.08?0x662517:flow>1.55?0xffed64:flow>.4?0xffae13:flow>-.7?0xff6806:0xd83604;
            out.block(x*.1,.044+.005*flow,z*.1,.053,0,c);
        }
        for(int i=0;i<12;i++){
            double u=(t*2+i*.618)%1,a=angle()+2.4*i,r=.73*radius*sqrt(i/12.);
            out.block(r*cos(a),.09+.24*sin(PI*u),r*sin(a),.052*sin(PI*u)*radius,a,0xffc124);
        }
    }

    private void strike(Plot out,double t){
        BoltPair.colored(out,t,seed,Tone.Fire);
    }

    private void sun(Plot out,double t,boolean cosmic){
        double grow=pop(t*5)*fade(t),r=(cosmic?.32:.48)*grow,y=cosmic?.69:.82;
        if(cosmic)new ElementMotion(out,Tone.Cosmic,t,seed).cosmic(false);
        out.shape(SUN,0,y,0,r,angle()+t*1.8,0,0xffffff);
        for(int i=0;i<16;i++){
            double a=angle()+i*PI/8,up=.53*sin(i*2.4+angle()),flat=sqrt(1-up*up);
            double x=flat*cos(a),z=flat*sin(a);
            if(!cosmic && i%2==0){
                double half=(.56+.078*v(i+1))*grow;
                out.shape(BEAM,x*half,y+up*half,z*half,half,a,up,0xffc936);
            }else{
                double len=r*(.48+.23*v(1+i)+.12*sin(15*t+i));
                for(int j=0;j<7;j++){
                    double d=r+.15*len*j;
                    out.block(x*d,y+up*d,z*d,(.066-.007*j)*grow,a,j<3?0xff7303:0xffd648);
                }
            }
        }
    }

    static int venomTint(int rgb){
        return switch(rgb){
            case 0xfff6bd -> 0xf1ffaf;
            case 0xffd836 -> 0xbcff26;
            case 0xff870c -> 0x68ed0a;
            case 0xff4808 -> 0x23bd13;
            default -> 0x099547;
        };
    }
    private void toxic(Plot out,double t){
        double grow=pop(t*7)*fade(t);
        for(int i=0;i<9;i++){
            double a=angle()+2.4*i,r=(.73+.08*v(1+i))*sqrt(i/8.);
            double h=.235*grow;
            out.sprite(flameFrame((int)(t*40)+i),r*cos(a),h,r*sin(a),h,a,0xffffff);
        }
        for(int i=0;i<13;i++){
            double u=clamp(1.9*t-.068*i,0,1),a=angle()+i*2.4;
            double r=.45+.31*v(i+11),h=.16+u*(1.12+.28*v(i+30)),s=.152*sin(PI*u);
            double x=r*cos(a)+.06*sin(7*u),z=r*sin(a);
            out.sprite(VENOM_BUBBLE,x,h,z,s,a,0xb2ff24);
            out.sprite(flameFrame((int)(t*40)+i),x,h+s*1.19,z,s*.78,a,0xffffff);
        }
    }

    private void wildfire(Plot out,double t){
        double size=PlantMotion.tree(out,t*1.55,seed,0,.83);
        for(int i=0;i<15;i++){
            double b=angle()+2.4*i,r=size*(.43+.16*v(i+1));
            ElementMotion.flame(out,t,i,b,r*cos(b),size*(1.12+.43*v(i+21)),r*sin(b),
                    .63*pop((t-.24-.12*v(i+44))*5)*fade(t));
        }
        for(int i=0;i<6;i++){
            double a=angle()+i*2.4;
            ElementMotion.flame(out,t,i,a,.15*cos(a),i*.095,.15*sin(a),.64*pop((t-.035*i)*6)*fade(t));
        }
    }

    private void ember(Plot out,double t){
        double close=pop((t-.53)*2.5);
        for(int i=0;i<13;i++){
            double u=clamp((t-.12-.08*v(i+1))/.72,0,1);
            double a=angle()+2*PI*i/13+u*u*7,r=(.86+.08*v(i+20))*(1-u*u);
            double h=u*(.54+.15*sin(2*a)*(1-u));
            ElementMotion.flame(out,t,i,a,r*cos(a),h,r*sin(a),.82*pop(7*t)*(1-u*u));
        }
        double core=.32*pop(t*6)*(1-close);
        out.sprite(DISC,0,.55,0,core,0,0x06010d);
        out.sprite(RING,0,.55,0,core*1.1,0,0xff660a);
        if(t>.78)out.block(0,.55,0,.073*fade(t),angle(),0xff3900);
    }

    private void furnace(Plot out,double t){
        double size=(1.07+.07*v(1))*pop(t*5),yaw=-1.12+.28*v(2),tilt=-.36+.10*v(3);
        int frame=ElementMotion.riftFrame(t);
        var type=ElementMotion.Shape.riftAt(frame);
        out.shape(type,0,.94*size,0,size,yaw,tilt,0xffffff);
        var rows=QuenchVolume.get(type).portal;
        if(rows.length==0)return;
        for(int i=0;i<18;i++){
            var row=rows[(i/2+1)*rows.length/10];
            double u=(t*2.7+i*.618)%1;
            double x=(i%2==0?row.left():row.right())*size;
            double y=(row.bottom()+row.top())*.5*size;
            double dx=cos(yaw)*x+sin(yaw)*sin(tilt)*y;
            double dz=-sin(yaw)*x+cos(yaw)*sin(tilt)*y;
            double h=.94*size+cos(tilt)*y;
            ElementMotion.flame(out,t,i,yaw,dx,h-.09,dz,.25*frame/7.);
            double pull=1+.65*(1-u);
            out.block(dx*pull,h+.22*(1-u),dz*pull,.042*(1-u),yaw,0xffb021);
        }
    }
}
