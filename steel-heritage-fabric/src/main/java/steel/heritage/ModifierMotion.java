package steel.heritage;

import java.util.Arrays;
import static java.lang.Math.*;
import steel.heritage.ElementMotion.Plot;

/** Procedural sigils sampled independently of the elemental impact clock. */
final class ModifierMotion {
    private static final double TAU=2*PI;
    // Names match the server's wand cue. Trap and Animated are art previews.
    enum Rune {
        Reach(28,0x29a3ff,0xc6ffff), Homing(32,0x39dc86,0xffff82),
        Pierce(24,0xf46134,0xfff8bb), Trap(44,0x9d48ff,0xff3856),
        Animated(42,0x35d9ef,0xf593ff), Bounce(30,0x47bc40,0xc9ff63),
        Size(32,0xff9340,0xffeb88), Swift(22,0x29bfff,0xe9ffff),
        Power(30,0x9446ff,0xffbaf4), Haste(23,0xf83254,0xffd055),
        Lasting(46,0x5364ff,0x95faff), Fork(28,0x71aaff,0xfffaff),
        Magnet(34,0xf4495b,0x4bbaff), Mercy(40,0xfa5888,0xffefaa),
        Cleanse(36,0x48ecbf,0xffffff), Ward(42,0x33bfff,0xbefffa),
        Mend(36,0x37df80,0xffffb9), Harvest(32,0xdf9f3d,0xafff5a),
        Repel(25,0xff7957,0xfff6ab), Surge(24,0xff3348,0xffb839),
        Focus(32,0x9c75ff,0xfff9e8), Bloom(39,0xff79af,0xffef78),
        Thrift(34,0x45bd8d,0xfaff8f), Scatter(26,0x37b8da,0xc0fff5),
        Sight(32,0x8094f6,0xffde89), Reverse(29,0x9d52ed,0xffa3fa),
        Stasis(44,0x497bef,0xadfcff), Overdrive(30,0xff4125,0xffff52),
        Relay(33,0x29c19e,0xddff79), Echo(38,0x9564ed,0xff9690),
        Split(28,0xff9a29,0xfffece),
        Dash(28,0x55e8ff,0xe1ffff),
        Blink(30,0x55e8ff,0xe1ffff),
        Ascension(32,0x55e8ff,0xe1ffff),
        Glide(34,0x55e8ff,0xe1ffff),
        Grapple(36,0x55e8ff,0xe1ffff),
        Recoil(38,0x55e8ff,0xe1ffff),
        Exchange(40,0x55e8ff,0xe1ffff),
        Recall(42,0x55e8ff,0xe1ffff),
        Excavation(28,0x68db51,0xfff693),
        Cultivation(30,0x68db51,0xfff693),
        Irrigation(32,0x68db51,0xfff693),
        Transmutation(34,0x68db51,0xfff693),
        Smelting(36,0x68db51,0xfff693),
        Illumination(38,0x68db51,0xfff693),
        Absorption(40,0x68db51,0xfff693),
        Weathercall(42,0x68db51,0xfff693),
        Familiar(28,0xbf83ff,0xffe9bd),
        Sentinel(30,0xbf83ff,0xffe9bd),
        Swarm(32,0xbf83ff,0xffe9bd),
        Decoy(34,0xbf83ff,0xffe9bd),
        Possession(36,0xbf83ff,0xffe9bd),
        Resurrection(38,0xbf83ff,0xffe9bd),
        Totem(40,0xbf83ff,0xffe9bd),
        Inheritance(42,0xbf83ff,0xffe9bd),
        Wall(28,0xffad58,0xfffecd),
        Bridge(30,0xffad58,0xfffecd),
        Pillar(32,0xffad58,0xfffecd),
        Dome(34,0xffad58,0xfffecd),
        Staircase(36,0xffad58,0xfffecd),
        Platform(38,0xffad58,0xfffecd),
        Cage(40,0xffad58,0xfffecd),
        Permanence(42,0xffad58,0xfffecd),
        Barrier(28,0x539fff,0xa5fcff),
        Reflection(30,0x539fff,0xa5fcff),
        Fortification(32,0x539fff,0xa5fcff),
        Thorns(34,0x539fff,0xa5fcff),
        Sanctuary(36,0x539fff,0xa5fcff),
        Purification(38,0x539fff,0xa5fcff),
        Interception(40,0x539fff,0xa5fcff),
        SecondWind(42,0x539fff,0xa5fcff),
        OnImpact(28,0xfd628b,0xfff68e),
        OnKill(30,0xfd628b,0xfff68e),
        OnDamage(32,0xfd628b,0xfff68e),
        CriticalHealth(34,0xfd628b,0xfff68e),
        OnExpiration(36,0xfd628b,0xfff68e),
        Proximity(38,0xfd628b,0xfff68e),
        DelayedCast(40,0xfd628b,0xfff68e),
        Periodic(42,0xfd628b,0xfff68e),
        Reservoir(28,0x364bfa,0x61e8ff), Wellspring(26,0x00b9aa,0xaeffca),
        Channel(5,0x4dc8ff,0xfffce9), Lingering(20,0x9659fc,0xfcc0ff);
        final int ticks,ink,shine;
        Rune(int ticks,int ink,int shine){this.ticks=ticks;this.ink=ink;this.shine=shine;}
    }

    private final Rune[] runes;
    private final int[] lengths;
    final int ticks;

    enum Phase { CAST, SELF, UTILITY, HIT, BURST, FLIGHT, TRIGGER }
    static boolean active(Rune rune,Phase phase){
        // Guards, circles, summoned creatures and structures show themselves.
        // Retain a glyph for actions that otherwise have little visual feedback.
        if(phase==Phase.UTILITY)return switch(rune){
            case Magnet,Mercy,Cleanse,Ward,Mend,Harvest,Dash,Blink,Ascension,Glide,
                Grapple,Recoil,Exchange,Recall,Excavation,Cultivation,Irrigation,
                Transmutation,Smelting,Illumination,Absorption,Totem -> true;
            default -> false;
        };
        return switch(rune){
            case Channel,Reach,Homing,Swift,Sight,Focus -> phase==Phase.FLIGHT;
            case Bounce,Pierce,Relay,Split,Echo -> phase==Phase.TRIGGER;
            case Stasis -> phase==Phase.HIT;
            default -> phase==Phase.HIT||phase==Phase.BURST;
        };
    }

    ModifierMotion(SpellMotion spell){this(spell,null);}
    ModifierMotion(SpellMotion spell,Phase phase){
        runes=Arrays.stream(Rune.values()).filter(r->spell.has(r.name()) && (phase==null || active(r,phase)&&r!=Rune.Power)).toArray(Rune[]::new);
        lengths=new int[runes.length];
        int end=0;
        for(int i=0;i<runes.length;i++){
            lengths[i]=spell.life(runes[i].ticks);
            end=max(end,lengths[i]+i);
        }
        ticks=end;
    }

    void draw(Plot out,double age){
        for(int i=0;i<runes.length;i++){
            double t=(age-i)/lengths[i];
            if(t<=0||t>=1)continue;
            boolean ward=runes[i]==Rune.Ward;
            new Glyph(out,runes[i],i,ward?1:runes.length,t).draw();
            out.endStroke(false);
        }
    }

    private static double ease(double f){return 1-pow(1-clamp(f,0,1),3);}
    static final class Glyph {
        final Plot out;
        final Rune rune;
        final double t,grow,fade,scale,cx,cz;
        Glyph(Plot out,Rune rune,int index,int count,double t){
            this.out=out;this.rune=rune;this.t=t;
            grow=ease(t*4);
            fade=ease((1-t)*4)*ease(t*8);
            double angle=TAU*index/count+(count==4?PI/4:0);
            double radius=count==1?0:.84*grow;
            cx=radius*cos(angle);cz=radius*sin(angle);
            scale=count==1?1:count==2?.57:.47;
        }

        // A bright pulse travels through the pixels. A second wave changes their thickness.
        void dot(double x,double y,double z,double size,double phase){
            double wave=.5+.5*cos(TAU*(1.7*t-phase));
            double hot=wave*wave;
            double h=size*fade*(.69+.64*hot)*scale;
            double tint=.14+.66*hot+.19*sin(PI*t);
            int rgb=ElementFusion.mix(rune.ink,rune.shine,tint);
            out.block(cx+scale*x,.065+scale*y,cz+scale*z,h,0,rgb);
        }
        void ring(int n,double radius,double y,double phase,int sides){
            out.beginStroke();
            for(int i=0;i<n;i++){
                double a=TAU*i/n;
                double r=radius;
                if(sides>0)r*=cos(PI/sides)/cos((a+PI/sides)%(TAU/sides)-PI/sides);
                dot(r*cos(a),y,r*sin(a),.042,phase+(double)i/n);
            }
            out.endStroke(true);
        }
        void line(double x,double z,double X,double Z,int n,double phase){
            out.beginStroke();
            for(int i=0;i<n;i++){
                double f=i/(n-1.);
                dot(x+(X-x)*f,0,z+(Z-z)*f,.047,phase+f*.32);
            }
            out.endStroke(false);
        }

        // Pixel stamps are raised in rows, with brighter inlaid pixels marked by '+'.
        void stamp(String[] rows,double y,double size){
            for(int j=0;j<rows.length;j++){
                String row=rows[j];
                for(int i=0;i<row.length();i++){
                    char c=row.charAt(i);
                    if(c=='.')continue;
                    double q=(i+j)*.06;
                    double lift=.13*sin(PI*clamp((t-.08*q)*4,0,1));
                    dot((i-(row.length()-1)*.5)*size*grow,y+lift,(j-(rows.length-1)*.5)*size*grow,
                            size*(c=='+'?.65:.48),q+(c=='+'?.44:0));
                }
            }
        }
        static final String[] HEART={".##...##.","#++#.#++#","#+++#+++#","#+++++++#",".#+++++#.","..#+++#..","...#+#...","....#...."};
        static final String[] SHIELD={"....+....","..##+##..","##..+..##","#...+...#","#.+++++.#",".#..+..#.","..#.+.#..","...#+#...","....+...."};
        static final String[] CLOCK={"#######",".#+++#.","..#+#..","...+...","..#.#..",".#.+.#.","#######"};
        static final String[] LEAF={"......##","...###.#","..#..+.#",".#..+..#",".#.+..#.",".#+..#..",".####...","+......."};
        static final String[] SPRITE={"..+...+..","...#.#...",".#######.","##+###+##","#.+...+.#",".#..+..#.","..#####..",".#.....#."};
        static final String[] BOLT={"....###","...#+#.","..#+#..",".#++###","###++#.","..#+#..",".#+#...","##....."};

        void draw(){
            double r=grow, pulse=sin(PI*t), close=ease((t-.56)*4);
            switch(rune){
                case Reach,Swift,Reverse,Dash,Blink,Ascension,Glide,Grapple,Recoil,Exchange,Recall -> {
                    double dir=rune==Rune.Reverse?-1:1;
                    int n=rune==Rune.Swift?4:3;
                    for(int j=0;j<n;j++){
                        double z=dir*(.85-.45*j-(rune==Rune.Swift?1.4:1.02)*ease(t*1.8));
                        double w=(rune==Rune.Reach?.52:.34)*r;
                        for(int s:new int[]{-1,1})line(s*w,z+dir*.32,0,z,8,j*.21);
                    }
                    if(rune==Rune.Reach)line(0,1,0,1-2*r,20,0);
                    if(rune==Rune.Reverse)ring(38,.95*r,0,0,4);
                }
                case Channel,Homing,Focus,Sight -> {
                    double lock=1-.58*ease(t*2.4);
                    double x=rune==Rune.Homing?.44*sin(8*t)*(1-t):0;
                    for(int j=0;j<4;j++){
                        double a=j*PI/2;
                        for(int i=-6;i<=6;i++){
                            double b=a+i*.079;
                            double d=(rune==Rune.Focus?lock:.76)*r;
                            dot(x+d*cos(b),0,d*sin(b),.043,i*.045+j*.25);
                        }
                        double d=rune==Rune.Sight?1.13:lock+.23;
                        line(x+d*cos(a),d*sin(a),x+.42*d*cos(a),.42*d*sin(a),7,j*.25);
                    }
                    dot(x,.06,0,.12*r,t);
                    if(rune==Rune.Sight)ring(24,.35*r,0,0,4);
                }
                case Trap,Wall,Bridge,Pillar,Dome,Staircase,Platform,Cage,Permanence -> {
                    ring(48,1.16*r,0,0,4);
                    ring(28,.58*r,.02,.5,0);
                    for(int j=0;j<4;j++){
                        double a=j*PI/2+PI/4;
                        for(int i=0;i<8;i++){
                            double f=i/7.,d=.94*r-.61*f*close;
                            dot(d*cos(a),f*(.17+.72*close),d*sin(a),.059,f*.41);
                        }
                    }
                }
                case Animated,Familiar,Sentinel,Swarm,Decoy,Possession,Resurrection,Totem,Inheritance -> {
                    double hop=.12+.58*abs(sin(TAU*t));
                    stamp(SPRITE,hop,.126);
                    for(int s:new int[]{-1,1})for(int i=0;i<12;i++){
                        double f=i/11.;
                        dot(s*(.44+.51*f)*r,hop+f*.31*sin(6*PI*t),-.18*sin(PI*f),.055,f);
                    }
                }
                case Pierce -> {
                    double tip=1.17-2.34*ease(t*1.5);
                    for(int j=-1;j<=1;j++)for(int i=0;i<22;i++){
                        double a=TAU*i/22;
                        dot(.31*cos(a),.36+.31*sin(a),j*.54,.04,i/22.+j*.2);
                    }
                    for(int i=0;i<22;i++)dot(0,.36,tip+i*.066,.083-i*.003,i*.03);
                }
                case Bounce,Relay -> {
                    for(int i=0;i<48;i++){
                        double u=i/47.;
                        if(u>ease(t*1.6))continue;
                        double x=1.96*u-.98;
                        double z=rune==Rune.Relay?.55*sin(PI*2*u):0;
                        double y=rune==Rune.Bounce?.83*abs(sin(PI*2*u)):.25;
                        dot(x,y,z,.046+.072*pow(cos(PI*u*2),12),u);
                    }
                }
                case Size,Repel,Echo,Cleanse -> {
                    for(int j=0;j<2;j++){
                        double u=clamp((t-j*(rune==Rune.Echo?.32:.13))*1.6,0,1);
                        if(u==0)continue;
                        double d=rune==Rune.Size?ease(u)*1.28:u*1.2;
                        ring(44,d,rune==Rune.Cleanse?u:.015,j*.45,rune==Rune.Repel?6:0);
                    }
                    if(rune==Rune.Size)ring(24,.55*r,0,.5,4);
                }
                case Power,Overdrive -> {
                    ring(40,1.07*r,0,t,4);
                    if(rune==Rune.Power)ring(32,.74*r,.12*pulse,.42,4);
                    for(int i=0;i<24;i++){
                        double a=TAU*i/24,d=rune==Rune.Power?.32:.88;
                        dot(d*r*cos(a),(.15+.67*(i%3==0?1:.28))*pulse,d*r*sin(a),.087,i/12.);
                    }
                }
                case Surge,Haste -> {
                    stamp(BOLT,.04,.158);
                    if(rune==Rune.Surge)ring(48,r,.02,0,6);
                    else for(int j=-1;j<=1;j+=2)line(j*.65,.55,j*.85,-.55,13,.25*j);
                }
                case Lingering,Lasting,Stasis,OnImpact,OnKill,OnDamage,CriticalHealth,OnExpiration,Proximity,DelayedCast,Periodic -> {
                    ring(52,.95*r,0,0,0);
                    if(rune==Rune.Lasting)stamp(CLOCK,.02,.14);
                    else {
                        double a=-PI/2+TAU*ease(t*1.15);
                        line(0,0,.72*cos(a),.72*sin(a),10,t);
                        line(0,0,.45,.22,7,.25);
                        for(int i=0;i<12;i++)dot(.76*cos(i*TAU/12),0,.76*sin(i*TAU/12),.067,i/12.);
                    }
                }
                case Fork,Scatter,Split -> {
                    int n=rune==Rune.Fork?2:rune==Rune.Scatter?5:8;
                    if(n==2)line(0,1,0,0,12,.25);
                    for(int j=0;j<n;j++){
                        double a=n==8?TAU*j/n:(j-(n-1)*.5)*(n==2?1.32:.56);
                        double d=ease((t-.06)*2.8);
                        line(0,0,d*sin(a),-d*cos(a),12,j*.13);
                        dot(d*sin(a),.12*pulse,-d*cos(a),.108,t);
                    }
                }
                case Magnet -> {
                    for(int j=0;j<6;j++)for(int i=0;i<13;i++){
                        double u=(t*1.6+i*.043)%1,a=TAU*j/6+.54*u;
                        dot((1-u)*cos(a),.26*u,(1-u)*sin(a),.055,u+j*.5);
                    }
                }
                case Mercy -> stamp(HEART,.13*pulse,.149);
                case Ward,Barrier,Reflection,Fortification,Thorns,Sanctuary,Purification,Interception,SecondWind -> {ring(48,1.04*r,0,0,6);stamp(SHIELD,.12*pulse,.135);}
                case Mend -> {
                    for(int j=0;j<5;j++){
                        double a=j*TAU/5;
                        for(int i=-2;i<=2;i++){
                            double y=.67*t+.14*sin(a+TAU*t);
                            dot(.72*r*cos(a)+i*.098,y,.72*r*sin(a),.056,j*.2);
                            if(i!=0)dot(.72*r*cos(a),y+i*.098,.72*r*sin(a),.056,j*.2);
                        }
                    }
                }
                case Harvest,Excavation,Cultivation,Irrigation,Transmutation,Smelting,Illumination,Absorption,Weathercall -> {stamp(LEAF,.04,.144);ring(40,r,0,.1,4);}
                case Bloom -> {
                    for(int j=0;j<6;j++){
                        out.beginStroke();
                        for(int i=0;i<16;i++){
                            double b=TAU*i/16,a=j*TAU/6+.27*sin(b);
                            double d=(.58+.39*cos(b))*r;
                            dot(d*cos(a),d*.29*pulse,d*sin(a),.054,i/16.);
                        }
                        out.endStroke(true);
                    }
                }
                case Reservoir -> {
                    for(int j=0;j<4;j++)ring(14,(.54-.075*j)*r,.11*j,.12*j,4);
                }
                case Wellspring -> {
                    for(int j=0;j<18;j++){
                        double a=TAU*j/18,d=r*(1-t)*.64;
                        dot(d*cos(a),t*.6,d*sin(a),.045,t);
                    }
                }
                case Thrift -> {
                    for(int j=0;j<3;j++)ring(20,(.78-.16*j)*r,.12*j*pulse,.25*j,6);
                    dot(0,.34*pulse,0,.14,t);
                }
            }
        }
    }
}
