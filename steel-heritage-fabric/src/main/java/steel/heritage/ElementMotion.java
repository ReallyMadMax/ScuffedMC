package steel.heritage;

import static java.lang.Math.*;
import static steel.heritage.ElementMotion.Shape.*;
import steel.heritage.WandEffects.Tone;

/** Stateless world-space curves in units of spell radius. Sampled at render time. */
final class ElementMotion {
    enum Shape { OAK, WILLOW, LOTUS, FERN, ROSE, TRAP_BASE, JAW_A, JAW_B, RING, ARC, BEAM, SHARD, STAR, LEAF, FLAME, DISC, MIST, BUBBLE, VENOM_BUBBLE, VENOM_FOAM, PUFF, WISP, FLECK, DROP, ICEBERG, DIVINE_SWORD, SABRE, GREATSWORD, ICE_SPIRE,
        BOULDER, PINNACLE, STRATUM0, STRATUM1, STRATUM2, STRATUM3, VOID_PLANE, STONE, SPROUT, CANOPY, FROST_LEAVES, CHERRY, DECAY, TOXIC_PLANET, ICE_WORLD, GEODE, AMETHYST, CORE_ROCK, LEFT_ROCK, RIGHT_ROCK, CLOUD, GAS, VOID_WIND, VOID_CORE, ICE_DROP, SUN, FROZEN_FIRE,
        OCEAN_PLANET, RINGED_PLANET, LAVA_PLANET,
        RIFT0, RIFT1, RIFT2, RIFT3, RIFT4, RIFT5, RIFT6, RIFT7,
        CROSS0, CROSS1, CROSS2, CROSS3, CROSS4, CROSS5, CROSS6, CROSS7,
        BURN0, BURN1, BURN2, BURN3, BURN4, BURN5, BURN6, BURN7;
        private static final Shape[] RIFTS={RIFT0,RIFT1,RIFT2,RIFT3,RIFT4,RIFT5,RIFT6,RIFT7};
        static Shape riftAt(int frame){return RIFTS[frame];}
        private static final Shape[] CROSSES={CROSS0,CROSS1,CROSS2,CROSS3,CROSS4,CROSS5,CROSS6,CROSS7};
        boolean stratum(){return ordinal()>=STRATUM0.ordinal() && ordinal()<=STRATUM3.ordinal();}
        boolean crossed(){return ordinal()>=CROSS0.ordinal() && ordinal()<=CROSS7.ordinal();}
        int riftFrame(){return ordinal()-(crossed()?CROSS0:RIFT0).ordinal();}
        boolean rift(){return riftFrame()>=0 && riftFrame()<RIFTS.length;}
        private static final Shape[] FLAMES={BURN0,BURN1,BURN2,BURN3,BURN4,BURN5,BURN6,BURN7};
        static Shape flameFrame(int frame){return FLAMES[frame%FLAMES.length];}
        boolean plant(){return ordinal()<=JAW_B.ordinal();}
        boolean floorFlame(){return ordinal()>=BURN0.ordinal()&&ordinal()<=BURN7.ordinal();}
    }
    interface Plot {
        // Tilt measures rotation from a horizontal plane. NaN faces the viewer.
        default void shape(Shape shape,double x,double y,double z,double radius,double angle,double tilt,int rgb) {
            block(x,y,z,radius,angle,rgb);
        }
        default void sprite(Shape shape,double x,double y,double z,double radius,double roll,int rgb) {
            shape(shape,x,y,z,radius,roll,Double.NaN,rgb);
        }
        // Custom geometry on the client. Sampling plots record the core's midpoint.
        default void cylinder(net.minecraft.world.phys.Vec3 start,net.minecraft.world.phys.Vec3 end,double radius,boolean portal){
            var mid=start.lerp(end,.5);
            block(mid.x,mid.y,mid.z,radius,0,portal?0x42106b:0x05020c);
        }
        default void conduit(net.minecraft.world.phys.Vec3 start,net.minecraft.world.phys.Vec3 end,
                             double radius,RiftGeometry.Surface surface,double time){
            var mid=start.lerp(end,.5);
            block(mid.x,mid.y,mid.z,radius,time,surface.color);
        }
        default void beginStroke(){}
        default void endStroke(boolean closed){}
        void block(double x,double y,double z,double size,double roll,int rgb);
    }
    private static final double TAU=2*PI;
    private final Plot out;
    private final double t,attack,angle,decay;
    private final int color;

    private final long seed;
    private final boolean enhanced;

    // Indexed SplitMix64 samples in [-1,1). A piece keeps its own values even
    // when another piece appears, vanishes, or a render frame is skipped.
    static double sample(long seed,int index){
        long z=seed+0x9e3779b97f4a7c15L*(index+1L);
        z=(z^(z>>>30))*0xbf58476d1ce4e5b9L;
        z=(z^(z>>>27))*0x94d049bb133111ebL;
        return ((z^(z>>>31))>>>11)*0x1.0p-52-1;
    }
    private double vary(int index){return sample(seed,index);}

    ElementMotion(Plot out,Tone tone,double time,long seed) {
        this(out,tone,time,seed,false);
    }
    ElementMotion(Plot out,Tone tone,double time,long seed,boolean enhanced) {
        this.enhanced=enhanced;
        this.out=out;
        color=tone.color;
        t=time;
        this.seed=seed;
        angle=PI*vary(0);
        attack=release(t*5);
        decay=smooth((1-t)*3.5);
    }
    static int ticks(Tone tone) {
        return switch(tone) {
            case Fire -> 22; case Ice -> 29; case Earth -> 24; case Lightning -> 13;
            case Cosmic -> 34; case Dark, Void -> 30; case Light -> 16;
            case Divine -> 33; case Water -> 25; case Air -> 21; case Nature -> 37; case Venom -> 28;
        };
    }
    private static double release(double x) {double a=1-clamp(x,0,1);return 1-a*a*a;}
    private static double smooth(double x) {x=clamp(x,0,1);return x*x*(3-2*x);}
    private void polar(double a,double r,double y,double h,int rgb) {
        out.block(r*cos(a),y,r*sin(a),h,a,rgb);
    }
    void draw(Tone tone) {
        switch(tone) {
            case Fire -> fire();
            case Ice -> ice();
            case Earth -> earth();
            case Lightning -> lightning();
            case Cosmic -> cosmic(true);
            case Dark -> singularity();
            case Void -> rift();
            case Light -> light();
            case Divine -> divine();
            case Water -> water();
            case Air -> air();
            case Nature -> nature();
            case Venom -> venom();
        }
    }
    private void fire() {
        if(enhanced){
            int count=1+SpellVariant.index(seed,3);
            for(int i=0;i<count;i++){
                double a=angle+(i-1)*PI;
                double r=i==0?0:.62+.04*vary(i);
                double size=i==0?2.65-.18*(count-1):1.49;
                firePatch(out,t,i,a,r,size*(1+.06*vary(6+i))*decay);
            }
            return;
        }
        for(int i=0;i<9;i++)
            firePatch(out,t,i,angle+i*2.39996323+.16*vary(1+i),
                    (.78+.075*vary(11+i))*sqrt(i/8.),decay*(1+.14*vary(21+i)));
    }

    // Fire burns down naturally, or a water drop extinguishes the patch early.
    static void firePatch(Plot out,double t,int i,double a,double r,double strength) {
        flame(out,t,i,a,r*cos(a),0,r*sin(a),release((t-.045*r)*10)*strength);
    }

    static void flame(Plot out,double t,int i,double a,double x,double base,double z,double fire) {
        if(fire>.001){
            double size=(.29+.05*cos(i*4+16*t))*fire;
            out.sprite(flameFrame((int)(t*40)+3*i),x,base+size,z,size,a,0xffffff);
            for(int j=0;j<3;j++){
                double u=(t*3+j/3.+.13*i)%1;
                out.block(x+.09*sin(5*u+i+j),base+size*(.9+1.55*u),z+.08*cos(i+j),
                        .021*(1-u)*fire,0,j==0?0xff6a08:0xffdb40);
            }
        }
    }

    private void ice(){
        int count=(enhanced?12:7)+SpellVariant.index(seed,3);
        for(int i=0;i<count;i++){
            double a=angle+TAU*i/(count-1)+.17*vary(20+i);
            double u=release((t-.015*i)*6)*decay;
            double h=(i==0?.91:.42+.19*vary(1+i))*u;
            double tilt=i==0?0:.52+.23*vary(40+i);
            double r=i==0?0:.41*u+h*sin(tilt);
            out.shape(ICE_SPIRE,r*cos(a),h*cos(tilt),r*sin(a),h,PI/2-a,tilt,0xffffff);
            for(int j=0;j<3;j++){
                double f=(t*1.8+j/3.+.17*i)%1;
                polar(a,r+.12*f,2*h+.38*f,.034*u*sin(PI*f),j==0?0xffffff:0x85eeff);
            }
        }
    }
    // A single mass heaves up from the impact, shedding chips at the base
    // and breaking into smaller fragments as it recedes.
    void iceberg() {
        double rise=release(t*3.3),fracture=smooth((t-.68)/.32);
        double size=(.89+.07*vary(1))*rise*(1-fracture);
        out.sprite(ICEBERG,0,size,0,size,angle+.32,0xffffff);
        for(int i=0;i<32;i++){
            double a=angle+i*2.4+.15*vary(40+i),seed=.5+.5*vary(2+i);
            double u=(t-.035-.09*seed)/.4;
            if(u>0&&u<1){
                polar(a,.35+(.48+.19*seed)*release(u),.05+(.28+.55*seed)*4*u*(1-u),
                        (.034+.032*seed)*(1-u*u),i%3==0?0xf4ffff:0x71e3ff);
            }
            if(fracture>0){
                double v=1-fracture;
                polar(a,.19+fracture*(.48+.36*seed),(.32+1.04*seed)*v+.35*sin(PI*fracture),
                        .084*sin(PI*fracture),i%2==0?0xc2fcff:0x358dff);
            }
        }
    }
    private void earth() {
        // One heavy stone rises in the middle. Smaller rocks settle around its foot.
        double settle=1-smooth((t-.77)/.23);
        double main=(.66+.065*vary(1))*release(t*4.6)*settle;
        double height=enhanced?main*1.82:main;
        out.shape(enhanced?PINNACLE:BOULDER,0,height,0,height,angle+.38,0,0xffffff);
        int rocks=(enhanced?5:2)+(int)((1+vary(2))*1.5);
        for(int i=0;i<rocks;i++){
            double a=angle+.21+i*TAU/rocks+.24*vary(3+i);
            double r=main*.38+.46+.08*vary(7+i);
            double size=(.27+.08*vary(11+i))*release(t*5-.2*i)*settle;
            out.shape(STONE,r*cos(a),size,r*sin(a),size,a,0,0xffffff);
        }
        for(int i=0;i<12;i++){
            double f=clamp(t*1.9-.045*(i%4),0,1);
            double a=angle+i*2.4, r=.44+(.5+.12*vary(15+i))*f;
            double size=(.045+.018*(i%3))*sin(PI*f);
            out.shape(STONE,r*cos(a),size+(.44+.17*(i%4))*4*f*(1-f),r*sin(a),size,a+5*f,0,0xffffff);
        }
    }
    // Opposite sides at consecutive corners, with uneven lengths and pinned ends.
    static double zigzag(double f,double seed) {
        double q=f*8;
        int n=(int)q;
        double a=corner(n,seed), b=corner(n+1,seed);
        return a+(b-a)*(q-n);
    }
    private static double corner(int n,double seed) {
        if(n==0 || n>=8)return 0;
        double width=.72+.28*sin(n*4.31+seed);
        return (n%2==0?1:-1)*width;
    }
    // Both paths terminate at the same contact point in impact-local space.
    private static final double[] BOLT_X={0,.09,-.12,.07,-.18,.23,.09,.19,0};
    private static final double[] BOLT_Z={0,.12,.34,-.16,-.26,.22,.06,.12,0};

    private static final double[] RETURN_X={-.29,-.16,.18,-.09,.29,-.12,-.19,.06,0};
    private static final double[] RETURN_Z={-.34,-.06,-.29,.24,.11,-.34,.08,-.12,0};

    private double elbow(int n,int base){
        if(n<=0 || n>=16)return 0;
        return (n%2==1?1:-1)*(.145+.062*vary(90+base+n));
    }
    private void lightning() {
        // Leave a visible pause before the second flash in the same 13-tick burst.
        boolean second=t>=.48;
        double age=second?(t-.48)/.46:t/.35;
        if(age>=1)return;
        double[] xs=second?RETURN_X:BOLT_X, zs=second?RETURN_Z:BOLT_Z;
        double fade=smooth((1-age)*2.2);
        int base=second?32:1;
        double width=(.042+.015*(1-age))*fade*(enhanced?1.72:1);
        for(int j=0;j<=96;j++){
            double f=j/96., q=f*8;
            if(f>6*age)break;
            int n=min(7,(int)q);
            double x=xs[n]+(q-n)*(xs[n+1]-xs[n]);
            double z=zs[n]+(q-n)*(zs[n+1]-zs[n]);
            // Interpolate displaced corners, never jitter individual points.
            if(n<7){
                x+=.145*((1-q+n)*vary(base+n)+(q-n)*vary(base+n+1));
                z+=.145*((1-q+n)*vary(base+9+n)+(q-n)*vary(base+10+n));
            }else{
                x+=.145*(8-q)*vary(base+7);
                z+=.145*(8-q)*vary(base+16);
            }
            // Long diagonal reaches alternate with short returns up the branch.
            // Each corner is sampled once in cast space, never smoothed over time.
            double corner=f*16;
            int segment=(int)corner;
            double offset=corner-segment;
            double kink=(1-offset)*elbow(segment,base)+offset*elbow(segment+1,base);
            x+=.64*kink;
            z+=kink;
            double y=.06+(enhanced?2.25:1.94)*(1-f)-.56*kink;
            out.block(x,y,z,width,0,0xff9d0d);
            if(j%2==0)out.block(x+width*.75,y,z,.65*width,0,0xfffee1);
            if(j==24 || j==48 || j==72 || enhanced && (j==36 || j==60)){
                double side=(j==48?-1:1)*(second?-1:1);
                for(int m=1;m<=30;m++){
                    double u=m/30.;
                    double bend=side*(u*(.65+.16*vary(base+18+j/24))+.116*zigzag(u,j*27./19+angle));
                    out.block(x+.32*u,y-(j==72?.45:.68)*u,z+bend,
                            (.034-.021*u)*fade*(enhanced?1.25:1),0,u<.4?0xfffadd:0xffbe14);
                }
            }
        }
    }
    private static final Shape[] WORLDS={RINGED_PLANET,LAVA_PLANET,OCEAN_PLANET,ICE_WORLD,TOXIC_PLANET};
    private static final int[] TRAILS={0xff88fe,0xff6930,0x416dff,0x83ffff,0xacff30};
    void cosmic(boolean star) {
        for(int i=0;i<(enhanced?5:3);i++)for(int j=0;j<38;j++) {
            double f=j/38.,a=i*TAU/(enhanced?5:3)+angle+t*2,b=t*(7+.7*vary(i+1))+PI*vary(i+4)-TAU*f;
            double x=.94*attack*cos(b),z=.32*attack*sin(b);
            double px=x*cos(a)-z*sin(a),py=.69+(.55+.07*vary(7+i))*attack*sin(b),pz=x*sin(a)+z*cos(a);
            if(j==0){
                Shape planet=WORLDS[i];
                double size=(i==0?.244:i==1?.126:.15)*attack*decay;
                out.shape(planet,px,py,pz,size,a+t,0,0xffffff);
            }else out.block(px,py,pz,.027*(1-.6*f)*decay,b,enhanced?TRAILS[i]:i==0?0xff88fe:i==1?color:0x5ba7ff);
        }
        if(star)out.sprite(STAR,0,.69,0,.39*attack*decay,t*5,0xffdcff);
    }
    private void singularity() {
        double close=smooth((t-.68)*3.2);
        if(enhanced){
            // Opposite inclinations, with the rear arcs passing behind the opaque core.
            double scale=attack*(1-close), center=.88, tilt=.62+.055*vary(3);
            for(int side=-1;side<=1;side+=2)for(int j=0;j<144;j++){
                double f=j/144., a=angle+side*(t*7+TAU*1.48*f);
                double r=scale*(1.36-.72*f), u=r*cos(a), depth=r*sin(a);
                out.block(u*cos(tilt),center+side*u*sin(tilt)+.17*depth,depth,
                        (.02+.04*f)*scale,a,j%13==0?0xffffff:side<0?Tone.Void.color:0x48fff6);
            }
            out.sprite(DISC,0,center,0,.67*scale,t*3,0x090219);
            out.sprite(RING,0,center,0,.74*scale,0,0x83ffff);
            return;
        }
        int arms=vary(1)>.4?5:4;
        double direction=vary(2)<0?-1:1;
        double curl=3.6+.65*vary(3),speed=7+vary(4);
        for(int i=0;i<arms;i++)for(int j=0;j<30;j++) {
            double f=j/29.,a=angle+i*TAU/arms+direction*(f*curl+t*speed);
            double r=(1-.86*f)*(1-.76*close);
            polar(a,r,.55+.32*cos(a)*r,(.014+.035*f)*decay,j%5==0?0xffffff:i%2==0?Tone.Void.color:0x48fff6);
        }
        out.sprite(DISC,0,.55,0,(.14+.16*attack)*(1-close),t*3,0x090219);
        out.sprite(RING,0,.55,0,(.16+.18*attack)*(1-close),0,0x83ffff);
    }
    static double impactTime(double t,double elapsed){
        return t+.15*(1-t)*(1-exp(-elapsed*.5));
    }
    static int riftFrame(double t){
        double open=release((t-.09)*3.6)*(1-smooth((t-.69)/.20));
        return (int)round(7*open);
    }
    // One continuous tear, with its base anchored at the impact point.
    private void rift(){
        // Close across the width only. Leave the full seam in place for the final fade.
        double size=(1.07+.07*vary(1))*release(t*5);
        if(enhanced){
            size*=1.24;
            out.shape(Shape.CROSSES[riftFrame(t)],0,size,0,size,.12*vary(2),.09*vary(3),0xffffff);
            return;
        }
        out.shape(Shape.RIFTS[riftFrame(t)],0,.94*size,0,size,.28*vary(2),-.36+.10*vary(3),0xffffff);
    }
    // Fixed impact origin. Stagger the translucent fan halfway between voxel rays.
    private void light(){
        double grow=release(t*3.6);
        for(int band=0;band<3;band++){
            int count=band==2?1:enhanced?12:8;
            double v=band==0?.28:band==1?.61:1, r=sqrt(1-v*v);
            for(int i=0;i<count;i++){
                double a=angle+TAU*i/count+(.18+band*PI/8);
                double x=cos(a)*r,z=sin(a)*r;
                double len=(1.34+.24*vary(1+i+8*band))*grow;
                double rise=enhanced?1.5*v:v;
                if(band==1){
                    double stretch=enhanced?hypot(r,rise):1;
                    double half=.59*len;
                    out.shape(BEAM,x*half,rise*half,z*half,half*stretch,a,rise/stretch,i%2==1?0xffdc77:0xfffce0);
                }else{
                    for(int j=1;j<=16;j++){
                        double f=j/16.,d=f*len*.79,w=(.033+.023*f)*grow;
                        int tint=f<.38?0xfffef2:f<.7?0xffed98:i%3==0?0xffb329:0xffd54f;
                        out.block(x*d,rise*d,z*d,w,0,tint);
                    }
                }
            }
        }
        out.block(0,0,0,.119*grow,0,0xfffdf4);
    }
    private void divine() {
        // Keep one third below the impact plane and the halo level with the grip.
        double halfLength=.86+.035*vary(1), fall=min(1,t/.25);
        double center=halfLength/3+1.85*(1-fall*fall);
        Shape sword=switch(SpellVariant.index(seed,3)){
            case 1 -> SABRE; case 2 -> GREATSWORD; default -> DIVINE_SWORD;
        };
        if(t>.25 && t<.48)for(int i=0;i<20;i++){
            double f=(t-.25)/.23;
            polar(angle+i*2.4,.15+.8*f,.05+(.25+.18*vary(10+i))*sin(PI*f),.046*(1-f),0xffeaa5);
        }
        out.shape(sword,0,center,0,halfLength,.32*vary(2),0,0xffffff);
        double spin=angle+TAU*(1.5+.27*vary(3))*t*(vary(4)<0?-1:1);
        double height=center+.65+.045*vary(5), halo=.84+.085*vary(6);
        out.shape(RING,0,height,0,halo/.92,0,0,color);
        for(int i=0;i<2;i++){
            double a=spin+i*PI;
            out.shape(ARC,0,height,0,halo/.82,a,0,0xfff7bb);
            out.sprite(STAR,halo*cos(a),height,-halo*sin(a),.12,0,0xfffcdf);
        }
    }
    // Time is relative to the splash. Fire + Water uses the same drop and
    // schedules its steam at that instant.
    static void rainDrop(Plot out,int i,double a,double x,double z,double height,double elapsed) {
        double fall=1+elapsed/.22;
        if(fall>=0&&elapsed<0){
            double y=.15+height*(1.42+.17*sin(i*4))*(1-fall*fall);
            double size=.168*release(fall*5);
            out.sprite(DROP,x,y,z,size,a,0xffffff);
            out.block(x,y+size*1.45,z,.04*fall,0,0x87efff);
        }
        if(elapsed<0)return;
        if(elapsed<.12)for(int j=0;j<6;j++){
            double u=elapsed/.12,b=a+j*TAU/6;
            out.block(x+.29*u*cos(b),.046+.19*sin(PI*u),z+.29*u*sin(b),
                    .037*(1-u*u),b, j%2==0?0x239cff:0x9dfaff);
        }
    }
    private void water() {
        if(enhanced){
            // A central drop lands first, followed by two smaller heavy drops.
            for(int i=0;i<3;i++){
                double a=angle+(i-1)*PI,r=i==0?0:.58+.06*vary(i);
                double x=r*cos(a),z=r*sin(a),age=t-.37-.19*i-.018*vary(i+4);
                double size=(i==0?.48:.355)*(1+.07*vary(i+8));
                if(age<0){
                    double fall=1+age/.37;
                    if(fall<=0)continue;
                    out.sprite(DROP,x,size+(1.5+.13*vary(i+11))*(1-fall*fall),z,
                        size*release(4*fall),a,0xffffff);
                }else if(age<.25){
                    double u=age/.25,ring=1.88*size*release(u);
                    out.beginStroke();
                    for(int j=0;j<32;j++){
                        double b=a+TAU*j/32;
                        out.block(x+ring*cos(b),.05,z+ring*sin(b),.083*(1-u*u),b,
                            j%4==0?0xe8ffff:u<.4?0x66edff:0x269cff);
                    }
                    out.endStroke(true);
                    for(int j=0;j<10;j++){
                        double b=a+TAU*j/10,d=size*u*2;
                        out.block(x+d*cos(b),.05+size*sin(PI*u),z+d*sin(b),
                            .079*(1-u),b,j%2==0?0x1b97ff:0x85edff);
                    }
                }
            }
            return;
        }
        int drops=14;
        for(int i=0;i<drops;i++){
            double a=angle+i*2.39996323+.23*vary(1+i),r=(.79+.09*vary(15+i))*sqrt(i/(drops-1.));
            double x=r*cos(a),z=r*sin(a),elapsed=t-(.22+.56*i/(drops-1.)+.019*vary(29+i));
            rainDrop(out,i,a,x,z,1+.14*vary(43+i),elapsed);
            if(elapsed<0||elapsed>=.22)continue;
            double u=elapsed/.22,ring=.27*release(u);
            out.beginStroke();
            for(int j=0;j<16;j++){
                double b=a+TAU*j/16;
                out.block(x+ring*cos(b),.034,z+ring*sin(b),.046*(1-u*u),b,
                        j%3==0?0xdeffff:u<.4?0x62eaff:0x269cff);
            }
            out.endStroke(true);
        }
    }

    // Short gusts wrap around an open funnel. The lower layers turn faster,
    // and the lip drifts sideways as it lifts free of the ground.
    static boolean twinFunnels(long seed){return sample(seed,1)<-.22;}

    private void air() {
        double rise=release(t*4),lift=smooth((t-.66)/.34);
        boolean twin=!enhanced && twinFunnels(seed);
        double axis=angle+1.2*t;
        double gap=twin?.47*rise:0;
        int count=twin?2:1;
        for(int i=0;i<count;i++){
            double offset=i==0?gap:-gap;
            funnel(out,angle+i*PI,t,lift,decay,twin?.52:enhanced?1.1:1,
                    (twin?.77:1)+.09*vary(2+i),0,offset*cos(axis),offset*sin(axis),twin?.72:1,enhanced?10:5);
        }
        // Loose flecks enter at the base and spiral up through the gaps.
        for(int i=0;i<22;i++){
            double u=(t*1.6+i*.618)%1,a=angle+2.4*i-13*t;
            double r=rise*(.32+.64*u*u)*(twin?.52:1),offset=i%2==0?gap:-gap;
            out.block(offset*cos(axis)+r*cos(a),.06+rise*(twin?1.05:1.37)*u,
                    offset*sin(axis)+r*sin(a),.036*sin(PI*u)*decay,a,i%3==0?0x77dace:color);
        }
    }

    static void funnel(Plot out,double angle,double t,double lift,double decay,
                               double spread,double height,double ignition,double x,double z,double scale) {
        funnel(out,angle,t,lift,decay,spread,height,ignition,x,z,scale,5);
    }

    private static void funnel(Plot out,double angle,double t,double lift,double decay,
                               double spread,double height,double ignition,double x,double z,double scale,int strands) {
        for(int i=0;i<strands;i++){
            double layer=i/(strands-1.),phase=angle+i*2.4-t*(14-4*layer);
            double growth=release(t*5-.6*layer);
            for(int j=0;j<=32;j++){
                double f=j/32.,a=phase+f*4.1;
                double v=.76*layer+.24*f;
                double y=.07+1.28*v*growth+.35*lift;
                double r=(.16+.68*v*v+.06*sin(2*a+6*t))*growth+.2*lift;
                double dx=.15*v*sin(7*t),dz=.13*v*cos(7*t);
                double width=(.017+.065*pow(sin(PI*f),.72))*growth*decay;
                int tint=f<.28?0x70c3c8:f<.63?0xc5fff7:0xf6ffff;
                double heat=smooth((ignition-v)*4);
                if(heat>0){
                    int fire=f<.22?0xff3409:f<.57?0xff7908:f<.88?0xffc31b:0xfff8a5;
                    tint=ElementFusion.mix(tint,fire,heat);
                }
                out.block(x+spread*(dx+r*cos(a)),height*y,z+spread*(dz+r*sin(a)),width*scale*(1+.2*heat),a,tint);
            }
        }
    }
    private void nature(){
        int stems=enhanced?6:4;
        for(int i=0;i<stems;i++){
            double dir=angle+i*TAU/stems,reach=(.53+.22*vary(i+2))*decay;
            double growth=release((t-.013*i)*2.9);
            for(int j=0;j<=30;j++){
                double u=j/30.*growth,b=dir+u*2.6+.09*sin(t*7+dir);
                double r=reach*(.34+.74*sin(PI*u))+.07*sin(10*u);
                double y=.045+u*(1.29+.39*vary(12+i))*decay;
                double size=(.067-.027*u)*decay*growth;
                out.block(r*cos(b),y,r*sin(b),size,b,j%3==1?0x619323:0x205123);
                if(j%6!=3)continue;
                double tip=b+(j%12==3?.6:-.6);
                for(int k=1;k<=4;k++){
                    double d=k*size*.83;
                    out.block(r*cos(b)+d*cos(tip),y+d*.68,r*sin(b)+d*sin(tip),
                        size*(1-.18*k),b,k>=3?0xeaff94:0x90b538);
                }
                out.sprite(LEAF,r*cos(b),y,r*sin(b),size*1.65,tip,0x9ade52);
            }
        }
    }
    private void venom() {
        for(int i=0;i<16;i++) {
            double a=i*2.4+angle+.36*vary(1+i),u=clamp(1.7*t-.05*i,0,1);
            double r=(.48+.32*vary(17+i))*(enhanced?1.25:1);
            double h=.12+u*(.65+.5*vary(33+i)),s=(.105+.026*vary(49+i))*sin(PI*u);
            out.sprite(VENOM_BUBBLE,r*cos(a),h,r*sin(a)+.07*sin(u*5),s*(enhanced?3.4:1.5),0,color);
            // A rooted bubble swells, bursts and leaves a short ripple.
            double cycle=(t*(2.1+.21*(i%3))+i*.618+.5*(1+vary(65+i)))%1;
            double x=r*attack*cos(a),z=r*attack*sin(a);
            double peak=(.102+.016*(i%4))*attack*decay*(enhanced?1.98:1);
            if(cycle<.76){
                double size=peak*smooth(cycle/.55)*(1-smooth((cycle-.67)/.09));
                out.shape(VENOM_FOAM,x,size,z,size,a,0,color);
            }else{
                double pop=(cycle-.76)/.24;
                out.shape(VENOM_BUBBLE,x,.023,z,peak*(1+.55*pop)*(1-smooth(pop)),0,0,0x96e735);
            }
        }
        // Small flecks lift through the gaps between the larger bubbles.
        for(int i=0;i<8;i++){
            double u=clamp((t-.084*i)*2.45,0,1);
            if(u<=0 || u>=1)continue;
            double a=angle+1.2+i*2.4;
            polar(a,.38+.1*(i%4)+.11*u,.09+u*(.55+.18*(i%3)),
                    .029*sin(PI*u),i%2==0?0x83ff31:0x41d839);
        }
    }
}
