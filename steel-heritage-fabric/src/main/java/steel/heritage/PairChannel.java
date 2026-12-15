package steel.heritage;

import net.minecraft.world.phys.Vec3;
import steel.heritage.ElementMotion.Plot;
import steel.heritage.ElementMotion.Shape;
import steel.heritage.RiftGeometry.Surface;
import steel.heritage.WandEffects.Tone;
import static java.lang.Math.*;
import static steel.heritage.ElementMotion.Shape.*;

/** Distances run along the actual clipped segment. Only cross sections grow with Size. */
final class PairChannel {
    private static final int WHITE=0xffffff, CYAN=0x8cffff, BLUE=0x309dff, PINK=0xff86c3,
        LIME=0xacff32, LEAF_GREEN=0x72c52b, GOLD=0xffce38, VIOLET=0xaf66ff, INK=0x200c28;
    private static final int[] RAINBOW={0xff485f,0xff9930,0xffea41,0x61ff88,0x4ef5ff,0x548fff,0xc16bff};
    private final Plot out;
    private final Vec3 start,end,axis,right,up;
    private final double length,width,time,yaw,pitch;

    PairChannel(Plot plot,Vec3 start,Vec3 end,double width,double time){
        this.out=plot; this.start=start; this.end=end; this.width=width; this.time=time;
        length=start.distanceTo(end);
        axis=end.subtract(start).normalize();
        right=axis.cross(abs(axis.y)>.98?new Vec3(0,0,1):new Vec3(0,1,0)).normalize();
        up=right.cross(axis);
        yaw=atan2(-axis.x,-axis.z);
        pitch=acos(clamp(-axis.y,-1.,1.));
    }
    static int contact(Tone first,Tone other){
        if(first==Tone.Lightning || other==Tone.Lightning){
            if(other==Tone.Light)return WHITE;
            if(other==Tone.Dark)return VIOLET;
            if(first==Tone.Earth)return 0xff761a;
            return GOLD;
        }
        if(first==Tone.Venom || other==Tone.Venom)return LIME;
        if(first==Tone.Light || other==Tone.Light){
            if(first==Tone.Earth)return 0xeab8ff;
            if(other==Tone.Nature || other==Tone.Dark)return GOLD;
            return WHITE;
        }
        if(first==Tone.Nature && other==Tone.Void)return 0x92ffde;
        if(other==Tone.Void || other==Tone.Dark)return first==Tone.Cosmic && other==Tone.Dark?0xff9836:VIOLET;
        if(first==Tone.Ice || other==Tone.Ice)return CYAN;
        if(other==Tone.Nature)return first==Tone.Air?PINK:LEAF_GREEN;
        if(other==Tone.Earth)return 0xc99463;
        if(first==Tone.Water)return BLUE;
        return 0x9caaff;
    }

    void draw(Tone first,Tone other){
        switch(first){
            case Water -> water(other);
            case Air -> air(other);
            case Ice -> ice(other);
            case Earth -> earth(other);
            case Lightning -> lightning(other);
            case Light -> light(other);
            case Venom -> poison(other);
            case Nature -> nature(other);
            case Cosmic -> cosmic(other);
            case Dark -> {
                core(true,.218);
                helix(.294,.033,1.67,.3,0,0xffb6fa);
                helix(.379,.028,1.67,.3,PI,0x8764ff);
                for(int i=0;i<4;i++)ring(at(travel(i,4,.24)),.37,.025,0xce8fff);
            }
            default -> throw new AssertionError(first);
        }
    }

    private Vec3 at(double d){return start.add(axis.scale(d));}
    private Vec3 offset(Vec3 p,double x,double y){return p.add(right.scale(width*x)).add(up.scale(width*y));}
    private Vec3 orbit(Vec3 p,double r,double a){return offset(p,r*cos(a),r*sin(a));}
    private int count(double spacing,int limit){return clamp((int)ceil(length/spacing),1,limit);}
    // Keep an object's phase and appearance as it crosses the next spacing interval.
    private double travel(int i,int n,double speed){return (length*i/n+time*speed)%length;}
    private void sprite(Shape shape,Vec3 p,double h,double angle,int color){
        out.sprite(shape,p.x,p.y,p.z,h*width,angle,color);
    }
    private void model(Shape type,Vec3 p,double h,double angle){sprite(type,p,h,angle,WHITE);}
    private void voxel(Vec3 p,double h,double a,int color){out.block(p.x,p.y,p.z,h*width,a,color);}
    private void drop(Vec3 p,double h){out.shape(DROP,p.x,p.y,p.z,h*width,yaw,pitch,WHITE);}
    private void core(boolean portal,double h){out.cylinder(start,end,h*width,portal);}
    private void tube(Surface material,double h){out.conduit(start,end,h*width,material,time);}
    private void link(Vec3 a,Vec3 b,double h,Surface material){
        if(a.distanceToSqr(b)<1e-9)return;
        Vec3 pad=b.subtract(a).normalize().scale(.52*h*width);
        out.conduit(a.subtract(pad),b.add(pad),h*width,material,time);
    }
    private void helix(double r,double h,double turns,double spin,double phase,int color){
        int n=count(h*1.58,174);
        for(int i=0;i<=n;i++){
            double d=length*i/n,a=d*turns-time*spin+phase;
            voxel(orbit(at(d),r,a),h,a,color);
        }
    }
    private void ring(Vec3 p,double radius,double h,int color){
        int n=clamp((int)ceil(PI*radius/h),10,32);
        for(int i=0;i<n;i++)voxel(orbit(p,radius,i*2*PI/n),h,0,color);
    }
    private void petals(Vec3 p,double radius,double a,int color){
        for(int k=0;k<7;k++){
            double b=a+k*(2*PI/7);
            sprite(LEAF,orbit(p,radius,b),radius*.79,b,color);
        }
        sprite(DISC,p,radius*.63,a,color==GOLD?0x743818:0xffdf56);
    }
    private void arc(Vec3 a,Vec3 b,int seed,double h,Surface surface){
        int n=clamp((int)ceil(a.distanceTo(b)*5),3,12);
        long frame=(long)floor(time*.52);
        Vec3 prev=a;
        for(int k=1;k<=n;k++){
            int key=seed*31+k;
            Vec3 p=k==n?b:offset(a.lerp(b,(double)k/n),.185*ElementMotion.sample(frame,key),
                .215*ElementMotion.sample(frame,-key));
            link(prev,p,h,surface);
            prev=p;
        }
    }
    private void bubbles(double radius,double size,int tint){
        int n=count(.59,38);
        for(int i=0;i<n;i++){
            double a=i*2.4+time*.21;
            sprite(VENOM_BUBBLE,orbit(at(travel(i,n,.226)),radius,a),size*(1+.21*cos(a)),a,tint);
        }
    }
    private void water(Tone t){
        if(t==Tone.Dark)core(false,.128);
        if(t==Tone.Void)core(true,.115);
        if(t==Tone.Cosmic){
            model(OCEAN_PLANET,at(travel(0,1,.184)),.41,time*.13);
            model(ICE_WORLD,at(travel(1,2,.184)),.265,-time*.15);
        }
        int n=count(t==Tone.Light?.93:.69,38);
        for(int i=0;i<n;i++){
            double d=travel(i,n,.295),a=d*1.95-time*.33;
            Vec3 p=at(d);
            switch(t){
                case Light -> {
                    drop(p,.249);
                    for(int k=0;k<7;k++){
                        double b=a+2*PI*k/7;
                        voxel(orbit(p,.185,b),.047,b,RAINBOW[k]);
                        voxel(orbit(p.add(axis.scale(-.107*width)),.251,b),.036,b,RAINBOW[k]);
                    }
                }
                case Venom -> {
                    drop(orbit(p,.077,a),.255);
                    sprite(VENOM_BUBBLE,orbit(p,.198,a+PI),.099,a,LIME);
                }
                case Nature -> {
                    drop(p,.23);
                    sprite(LEAF,orbit(p,.19,a),.151,a,LEAF_GREEN);
                    if(i%4==0)petals(orbit(p,.21,a+PI),.139,a,PINK);
                }
                case Cosmic -> {
                    drop(orbit(p,.339,a),.193);
                    drop(orbit(p,.339,a+PI),.145);
                }
                case Dark -> {
                    double r=.163+.327*(1-d/length);
                    drop(orbit(p,r,a*1.32),.193);
                    drop(orbit(p,r,a*1.32+PI),.152);
                }
                case Void -> {
                    double r=.264+.095*sin(a);
                    drop(orbit(p,r,a),.233);
                    if(i%4==0)ring(p,.294,.028,VIOLET);
                }
                default -> throw new AssertionError(t);
            }
        }
    }
    private void air(Tone t){
        switch(t){
            case Ice,Earth,Nature -> {
                helix(.24,.062,1.86,.45,0,t==Tone.Earth?0xffd693:0xc0faff);
                int n=count(t==Tone.Earth?.88:.38,52);
                for(int i=0;i<n;i++){
                    double d=travel(i,n,.29),a=1.86*d-time*.45+PI;
                    Vec3 p=orbit(at(d),.289+.064*cos(i*2.2),a);
                    if(t==Tone.Ice){
                        sprite(SHARD,p,.174,a,CYAN);
                        sprite(STAR,orbit(at(d),.17,a+1.2),.104,a,WHITE);
                    }else if(t==Tone.Earth){
                        model(STONE,p,.181+.064*sin(i*5),a);
                        model(STONE,orbit(at(d),.136,a+2),.081,-a);
                    }else{
                        sprite(LEAF,p,.18,a,i%3==0?0xffe0ec:PINK);
                        if(i%6==0)petals(at(d),.137,-a,0xffafd2);
                    }
                }
            }
            case Lightning -> {
                Vec3 last=start;
                int n=count(1.65,18);
                for(int i=0;i<=n;i++){
                    Vec3 p=i==n?end:offset(at((i+time*.185%1)*length/n),.088*sin(i),.17*cos(i*3.1+time*.14));
                    if(i<n)model(CLOUD,p,.327,i+time*.084);
                    arc(last,p,i,.036,Surface.ARC);
                    last=p;
                }
            }
            case Light -> {
                int n=count(.105,139);
                for(int i=0;i<=n;i++){
                    double d=length*i/n,a=d*1.27-time*.24;
                    Vec3 p=offset(at(d),.16*cos(a),.152*sin(a));
                    for(int k=0;k<4;k++)voxel(offset(p,.035*k,(k-1.5)*(.109+.036*cos(a*2))),.07,a,
                        switch(k){case 0->0x4affa7;case 1->0x50f1fe;case 2->0x6596ff;default->0xba77ff;});
                }
            }
            case Venom -> {
                int n=count(.32,44);
                for(int i=0;i<n;i++){
                    double d=travel(i,n,.216),a=d*1.82-time*.44;
                    model(GAS,orbit(at(d),.112,a),.325+.063*sin(i*3.7),a);
                    if(i%2==0)sprite(VENOM_BUBBLE,orbit(at(d),.31,a+PI),.132,a,LIME);
                }
            }
            case Cosmic -> {
                helix(.29,.045,1.37,.317,0,0x85bfff);
                helix(.29,.045,1.37,.317,PI,VIOLET);
                int n=count(.56,50);
                for(int i=0;i<n;i++){
                    double d=travel(i,n,.241),a=d*1.37-time*.317;
                    sprite(STAR,orbit(at(d),.29,a+(i%2)*PI),.145+.05*cos(a),a,WHITE);
                }
            }
            case Dark -> {
                core(false,.14);
                helix(.295,.066,2.21,.58,0,0x9871fb);
                helix(.235,.039,2.21,.58,PI,0x8ef7ff);
            }
            case Void -> {
                // A twisting portal ribbon with a narrow white wind along its opposite edge.
                int n=count(.14,120);
                Vec3 prev=null;
                for(int i=0;i<=n;i++){
                    double d=length*i/n,a=d*1.9-time*.45;
                    Vec3 p=orbit(at(d),.204,a);
                    if(prev!=null)out.cylinder(prev,p,.126*width,true);
                    prev=p;
                }
                helix(.215,.051,1.9,.45,PI,0xc0adff);
            }
            default -> throw new AssertionError(t);
        }
    }

    private void ice(Tone t){
        switch(t){
            case Earth -> {
                int n=count(1.08,17);
                for(int i=0;i<n;i++){
                    double d=travel(i,n,.255),a=i+time*.18;
                    Vec3 p=at(d);
                    model(STONE,p,.253,a);
                    for(int k=0;k<3;k++){
                        double b=a+k*2.094;
                        Vec3 q=orbit(p,.225,b);
                        out.shape(ICE_DROP,q.x,q.y,q.z,.183*width,yaw,pitch,WHITE);
                    }
                }
            }
            case Lightning -> chain(t,ICE_WORLD,1.27,.228,Surface.ARC);
            case Light -> {
                tube(Surface.GLACIER,.123);
                int n=count(1.74,11);
                for(int i=0;i<n;i++){
                    Vec3 p=at(travel(i,n,.26));
                    for(int j=0;j<28;j++)voxel(orbit(p,.33,j*PI/14+time*.14),.045,0,RAINBOW[j/4]);
                    sprite(STAR,p,.245,time*.12,WHITE);
                }
            }
            case Venom -> {
                tube(Surface.VENOM_ICE,.202);
                int n=count(1.1,22);
                for(int i=0;i<n;i++){
                    double d=travel(i,n,.175),a=d*2-time*.25;
                    sprite(MIST,orbit(at(d),.245,a),.206,a,LIME);
                }
            }
            case Nature -> {
                tube(Surface.GLACIER,.098);
                int n=count(.53,40);
                for(int i=0;i<n;i++){
                    double d=travel(i,n,.2),a=d*2.7-time*.31;
                    model(FROST_LEAVES,orbit(at(d),.164,a),.175,a);
                    sprite(LEAF,orbit(at(d),.179,a+PI),.163,a,CYAN);
                }
            }
            case Cosmic -> {
                int n=count(3.64,6);
                for(int i=0;i<n;i++){
                    double d=travel(i,n,.309);
                    model(ICE_WORLD,at(d),.321,time*.19+i);
                    for(int k=1;k<=11 && k*.112<d;k++){
                        double a=i+k*2.4+time*.33;
                        sprite(SHARD,orbit(at(d-k*.112),k*.017,a),.172-.011*k,a,k%2==0?CYAN:0x977eff);
                    }
                }
            }
            case Dark -> {
                tube(Surface.BLACK_ICE,.187);
                int n=count(.73,34);
                for(int i=0;i<n;i++){
                    double a=i*2.4+time*.114;
                    sprite(SHARD,orbit(at(travel(i,n,.237)),.212,a),.131,a,i%3==0?0x869cfc:0x402557);
                }
            }
            case Void -> {
                core(true,.174);
                int n=count(.47,55);
                for(int i=0;i<n;i++){
                    double d=travel(i,n,.201),a=2.26*d-time*.31;
                    Vec3 p=orbit(at(d),.195,a);
                    out.shape(ICE_DROP,p.x,p.y,p.z,.192*width,yaw,pitch,WHITE);
                    sprite(SHARD,orbit(at(d),.185,a+PI),.143,a,CYAN);
                }
            }
            default -> throw new AssertionError(t);
        }
    }

    private void earth(Tone t){
        if(t==Tone.Lightning){
            tube(Surface.MAGMA,.203);
            int n=count(1.62,14);
            for(int i=0;i<n;i++){
                double d=travel(i,n,.239),a=time*.21+i;
                arc(orbit(at(d),.21,a),orbit(at(min(length,d+.84)),.21,a+.8),i,.024,Surface.ARC);
            }
            return;
        }
        switch(t){
            case Light -> tube(Surface.AMETHYST_LIGHT,.084);
            case Nature -> tube(Surface.VINE,.095);
            case Dark -> core(false,.146);
            case Void -> core(true,.165);
            default -> {}
        }
        int n=count(t==Tone.Cosmic?2.1:t==Tone.Void?1.24:1.03,18);
        for(int i=0;i<n;i++){
            double d=travel(i,n,.221),a=d*1.82-time*.25;
            Vec3 p=at(d);
            switch(t){
                case Light -> {
                    model(STONE,p,.204,a);
                    for(int k=0;k<3;k++){
                        double b=a+k*2.094;
                        Vec3 q=orbit(p,.211,b),v=q.subtract(p).normalize();
                        out.shape(AMETHYST,q.x,q.y,q.z,.196*width,atan2(v.x,v.z),acos(clamp(v.y,-1.,1.)),WHITE);
                    }
                    sprite(STAR,orbit(p,.315,a),.127,a,0xfac5ff);
                }
                case Venom -> {
                    model(STONE,p,.237,a);
                    model(GAS,orbit(p,.267,a),.201,-a);
                    sprite(VENOM_BUBBLE,orbit(p,.281,a+PI),.115,a,LIME);
                }
                case Nature -> {
                    double split=.076+.148*(1+sin(a))*.5;
                    for(int k:new int[]{-1,1})model(STONE,orbit(p,k*split,a),.172,k*a);
                    model(SPROUT,orbit(p,.24,a+PI/2),.219,a);
                }
                case Cosmic -> {
                    model(CORE_ROCK,p,.321,a);
                    for(int j=0;j<4;j++)model(STONE,orbit(p,.427,a+j*PI/2),.109,a+j);
                }
                case Dark -> {
                    double f=1-d/length;
                    model(STONE,orbit(p,.12+.421*f,a),.079+.136*f,a);
                    model(STONE,orbit(p,.12+.367*f,a+PI),.054+.071*f,-a);
                }
                case Void -> {
                    model(STONE,orbit(p,.349,a),.219,a);
                    model(STONE,orbit(p,.349,a+PI),.126,-a);
                }
                default -> throw new AssertionError(t);
            }
        }
    }

    // Consecutive spans share the exact moving node, including on vertical shots.
    private void chain(Tone kind,Shape node,double spacing,double size,Surface color){
        int n=count(spacing,21);
        Vec3 prev=start;
        double f=(time*.285%spacing)/spacing;
        for(int i=0;i<=n;i++){
            double d=(i+f)*length/n,a=d*2.22-time*.31;
            Vec3 p=i==n?end:orbit(at(d),.166,a);
            arc(prev,p,i,.037,color);
            if(i<n){
                sprite(node,p,size,a,kind==Tone.Venom?LIME:WHITE);
                if(kind==Tone.Void || kind==Tone.Dark){
                    sprite(RING,p,size*1.24,a,VIOLET);
                    for(int k=0;k<2;k++)arc(p,orbit(p,.475,a+PI*k),i*9+k,.018,color);
                }
                if(kind==Tone.Cosmic){
                    sprite(STAR,p,size*1.27,a,0xffef92);
                    arc(p,orbit(p,.359,a),i*17,.021,color);
                }
            }
            prev=p;
        }
    }
    private void lightning(Tone t){
        switch(t){
            case Light -> {
                Vec3 last=start;
                int n=count(.98,24);
                for(int i=1;i<=n;i++){
                    double a=i*2.4+floor(time*.48)*1.7;
                    Vec3 p=i==n?end:orbit(at(i*length/n),.155,a);
                    arc(last,p,i,.051,Surface.WHITE_ARC);
                    if(i%3==1){
                        sprite(STAR,p,.265,time*.25,WHITE);
                        arc(p,orbit(p,.422,a),-i,.022,Surface.WHITE_ARC);
                    }
                    last=p;
                }
            }
            case Venom -> chain(t,VENOM_BUBBLE,.882,.215,Surface.ARC);
            case Nature -> {
                tube(Surface.THORN,.078);
                chain(t,SPROUT,1.28,.234,Surface.ARC);
            }
            case Cosmic -> chain(t,CORE_ROCK,1.96,.264,Surface.ARC);
            case Dark -> chain(t,DECAY,2.31,.272,Surface.PURPLE_ARC);
            case Void -> chain(t,VOID_CORE,2.55,.264,Surface.ARC);
            default -> throw new AssertionError(t);
        }
    }

    private void light(Tone t){
        switch(t){
            case Venom -> {
                tube(Surface.ACID,.06);
                int n=count(.89,19);
                for(int i=0;i<n;i++){
                    double d=travel(i,n,.245),a=d*2.8-time*.17;
                    Vec3 p=orbit(at(d),.117,a);
                    double flash=pow(.5+.5*cos(a),4);
                    sprite(VENOM_BUBBLE,p,.211*(1-.68*flash),a,LIME);
                    sprite(STAR,p,.392*flash,a,0xe4ff87);
                    if(flash>.33)for(int k=0;k<5;k++)link(p,orbit(p,.389*flash,a+k*1.257),.019,Surface.ACID);
                }
            }
            case Nature -> {
                tube(Surface.VINE,.081);
                int n=count(1.36,13);
                for(int i=0;i<n;i++){
                    double d=travel(i,n,.206),a=i+time*.152;
                    Vec3 p=at(d);
                    petals(p,.212,a,GOLD);
                    model(SPROUT,p.add(axis.scale(-.36*width)),.22,a);
                }
            }
            case Cosmic -> {
                int n=count(1.17,29);
                Vec3 prev=start;
                for(int i=0;i<=n;i++){
                    double d=(i+time*.213%1)*length/n,a=d*2.33-time*.235;
                    Vec3 p=i==n?end:orbit(at(d),.34,a);
                    link(prev,p,.021,Surface.STAR_LINK);
                    if(i<n)sprite(STAR,p,.21+.062*cos(a),a*.54,i%2==0?WHITE:0xffe977);
                    prev=p;
                }
            }
            case Dark -> {
                core(false,.174);
                int n=count(1.73,10);
                for(int i=0;i<n;i++){
                    Vec3 p=at(travel(i,n,.238));
                    ring(p,.234,.035,0xffed93);
                    sprite(STAR,orbit(p,.239,i+time*.231),.15,time*.11,WHITE);
                }
            }
            case Void -> {
                tube(Surface.RADIANT,.213);
                int n=count(.79,28);
                for(int i=0;i<n;i++){
                    Vec3 p=at(travel(i,n,.234));
                    double a=i*2.4+time*.14;
                    link(orbit(p,.2,a),orbit(p,.44+.094*sin(a),a),.023,Surface.BEACON);
                    sprite(STAR,orbit(p,.22,a),.125,a,WHITE);
                }
            }
            default -> throw new AssertionError(t);
        }
    }
    private void poison(Tone t){
        switch(t){
            case Nature -> {
                tube(Surface.VINE,.078);
                int n=count(2.13,7);
                for(int i=0;i<n;i++){
                    double d=travel(i,n,.23),a=i+time*.31;
                    Vec3 p=at(d);
                    double open=.16+.74*(.5+.5*cos(a));
                    double facing=atan2(axis.x,axis.z);
                    for(int k:new int[]{-1,1}){
                        double tilt=k*open+.16;
                        Vec3 hinge=p.add(axis.scale(.18*width));
                        Vec3 q=hinge.add(0,-.081*width*sin(tilt),0).add(axis.scale(-.081*width*cos(tilt)));
                        out.shape(k<0?JAW_A:JAW_B,q.x,q.y,q.z,.45*width,facing,tilt,WHITE);
                    }
                    sprite(VENOM_BUBBLE,p.add(axis.scale(.34*width)),.143*open,a,LIME);
                    model(SPROUT,p.add(axis.scale(-.369*width)),.235,a);
                }
            }
            case Cosmic -> {
                bubbles(.305,.121,LIME);
                int n=count(3.6,5);
                for(int i=0;i<n;i++)model(TOXIC_PLANET,at(travel(i,n,.231)),.362,time*.18+i);
            }
            case Dark -> {
                core(false,.14);
                int n=count(.466,44);
                for(int i=0;i<n;i++){
                    double d=travel(i,n,.245),r=.156+.286*d/length,a=d*2.8-time*.49;
                    sprite(VENOM_BUBBLE,orbit(at(d),r,a),.17,a,LIME);
                    sprite(MIST,orbit(at(d),r,a),.143,-a,0x3ad719);
                }
            }
            case Void -> {
                core(true,.191);
                helix(.199,.039,1.95,.308,0,0x6fff33);
                bubbles(.273,.137,LIME);
            }
            default -> throw new AssertionError(t);
        }
    }
    private void nature(Tone t){
        switch(t){
            case Cosmic -> {
                int n=count(2.64,7);
                for(int i=0;i<n;i++){
                    double d=travel(i,n,.21),a=time*.18+i;
                    Vec3 p=at(d);
                    model(OCEAN_PLANET,p,.265,a);
                    Vec3 tip=offset(p,0,.47);
                    link(offset(p,0,.183),tip,.056,Surface.VINE);
                    model(CANOPY,tip,.209,-a);
                    sprite(STAR,orbit(p,.37,a),.114,a,GOLD);
                }
            }
            case Dark -> {
                tube(Surface.THORN,.118);
                int n=count(.532,44);
                for(int i=0;i<n;i++){
                    double d=travel(i,n,.225),a=d*2.87-time*.36;
                    model(DECAY,orbit(at(d),.176,a),.16,a);
                    sprite(LEAF,orbit(at(d),.201,a+PI),.161,a,0xb14383);
                }
            }
            case Void -> {
                core(true,.091);
                int n=count(.106,148);
                for(int i=0;i<=n;i++){
                    double d=length*i/n,a=1.46*d-time*.29,r=.184+.103*sin(2.3*a);
                    for(int k=0;k<3;k++){
                        double b=a+k*2.094;
                        voxel(orbit(at(d),r,b),.074,b,k==0?0x34a78f:0x8234bb);
                        if(i%6==0)voxel(orbit(at(d),r+.082,b),.04,b,0x99ffd8);
                    }
                }
            }
            default -> throw new AssertionError(t);
        }
    }
    private void cosmic(Tone t){
        boolean portal=t==Tone.Void;
        core(portal,.152);
        if(portal){
            helix(.32,.038,1.24,.292,0,0xa379ff);
            helix(.32,.038,1.24,.292,PI,0x76bfff);
            for(int i=0;i<3;i++){
                double d=travel(i,3,.19),a=d*1.24-time*.292+PI*(i%2);
                model(i==0?RINGED_PLANET:i==1?LAVA_PLANET:OCEAN_PLANET,orbit(at(d),.32,a),i==0?.36:.212,a);
            }
        }else{
            helix(.243,.056,1.38,.51,0,0xff6925);
            helix(.268,.035,1.38,.51,.417,0xffd779);
            int n=count(.395,66);
            for(int i=0;i<n;i++){
                double d=travel(i,n,.288),a=d*1.38-time*.51;
                sprite(STAR,orbit(at(d),.315,a+.3),.083,a,0xffed94);
            }
        }
    }
}
