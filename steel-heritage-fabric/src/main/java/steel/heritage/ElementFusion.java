package steel.heritage;

import java.util.Arrays;
import java.util.EnumSet;
import static java.lang.Math.*;
import static steel.heritage.ElementMotion.Shape.*;
import static steel.heritage.WandEffects.Tone.*;
import steel.heritage.WandEffects.Tone;
import steel.heritage.ElementMotion.Plot;

/** One continuous structure. Each strand inherits the previous one's path and
 * charges the next junction. Local shapes grow out of those junctions. */
final class ElementFusion {
    private static final double TAU=2*PI;
    private final Tone[] tones;
    private final EnumSet<Tone> kinds=EnumSet.noneOf(Tone.class);
    private final double spin,twist,offset;
    private final long visualSeed;
    private final int arms,life;
    private final SpellMotion spell;
    private final int core;
    private enum Form {
        ARC(16,1,.98), CLOUD(44,.34,1.17), BUBBLE(38,.45,1.34),
        FLAME(27,.84,1.09), FIRESTORM(41,.84,1.09), QUAKE(23,.97,.68), RAYS(19,.72,1.42),
        CANOPY(42,.52,.96), ECLIPSE(31,.57,.64), HALO(36,.68,1.2),
        LATTICE(37,.73,1), VORTEX(30,.61,1.12);
        final int ticks;
        final float gain,pitch;
        Form(int ticks,double gain,double pitch){
            this.ticks=ticks;this.gain=(float)gain;this.pitch=(float)pitch;
        }
    }
    private final Form form;
    private final PairMotion pair;
    boolean doubled(){return tones.length==2 && tones[0]==tones[1];}
    boolean dedicated(){return pair!=null;}
    boolean rigidFormation(){return pair!=null && !pair.followsTerrain();}
    boolean isPair(Tone a,Tone b){return tones.length==2 && kinds.contains(a) && kinds.contains(b);}
    private Form form() {
        if(kinds.contains(Lightning))return Form.ARC;
        if(kinds.contains(Water)&&kinds.contains(Fire))return Form.CLOUD;
        if(kinds.size()==2 && kinds.contains(Fire) && kinds.contains(Air))return Form.FIRESTORM;
        if(kinds.contains(Fire))return Form.FLAME;
        if(kinds.contains(Water))return Form.BUBBLE;
        if(kinds.contains(Venom)||kinds.contains(Air)&&kinds.contains(Ice))return Form.CLOUD;
        if(kinds.contains(Void)||kinds.contains(Dark)&&kinds.contains(Light))return Form.ECLIPSE;
        if(kinds.contains(Nature))return Form.CANOPY;
        if(kinds.contains(Earth)||kinds.contains(Ice))return Form.QUAKE;
        if(kinds.contains(Divine))return Form.HALO;
        if(kinds.contains(Cosmic))return Form.LATTICE;
        if(kinds.contains(Light))return Form.RAYS;
        return Form.VORTEX;
    }

    float gain(){return Math.min(1,form.gain*(tones.length==3?1.09f:1)*spell.force());}
    float pitch(){return form.pitch;}
    boolean spins(){return spin!=0||form==Form.FIRESTORM;}

    // Put material foundations first, then flowing elements, then energy.
    private static int rank(Tone tone) {
        return switch(tone) {
            case Earth -> 0; case Ice -> 1; case Nature -> 2; case Water -> 3;
            case Venom -> 4; case Dark -> 5; case Fire -> 6; case Air -> 7;
            case Cosmic -> 8; case Void -> 9; case Lightning -> 10;
            case Light -> 11; case Divine -> 12;
        };
    }

    ElementFusion(Tone[] recipe,SpellMotion spell) {
        this(recipe,spell,0);
    }
    ElementFusion(Tone[] recipe,SpellMotion spell,long visualSeed) {
        if(recipe.length<2 || recipe.length>3)throw new IllegalArgumentException("fusion requires two or three elements");
        this.spell=spell;
        this.visualSeed=visualSeed;
        tones=recipe.clone();
        Arrays.sort(tones,java.util.Comparator.comparingInt(ElementFusion::rank));
        int seed=1, duration=0, light=tones[0].color;
        for(int i=0;i<tones.length;i++) {
            Tone tone=tones[i];
            kinds.add(tone);
            seed=seed*17+rank(tone)+1;
            duration+=ElementMotion.ticks(tone);
            light=mix(light,tone.color,1./(i+1));
        }
        core=mix(light,0xffffff,.38);
        form=form();
        pair=tones.length==2?PairMotion.choose(tones[0],tones[1],visualSeed):null;
        arms=kinds.contains(Ice)?6:kinds.contains(Earth)?4:3+seed%3;
        offset=seed*2.399963229728653%TAU+PI*ElementMotion.sample(visualSeed,0);
        spin=(seed%2==0?1:-1)*switch(form){
            case VORTEX -> 5.6;
            case LATTICE -> 3.3;
            case HALO -> 1.2;
            default -> 0;
        };
        twist=.7+(seed%11)*.17+.15*ElementMotion.sample(visualSeed,1);
        int ticks=doubled()?ElementMotion.ticks(tones[0]):pair!=null?pair.ticks():
                form.ticks+(duration/tones.length-25)/3+(tones.length-2)*2;
        life=spell.life(ticks);
    }

    int ticks(){return life;}
    private static double smooth(double x){x=clamp(x,0,1);return x*x*(3-2*x);}
    private static double pop(double x){double u=1-clamp(x,0,1);return 1-u*u*u;}
    static int mix(int a,int b,double f) {
        int r=(int)round((a>>16&255)*(1-f)+(b>>16&255)*f);
        int g=(int)round((a>>8&255)*(1-f)+(b>>8&255)*f);
        int blue=(int)round((a&255)*(1-f)+(b&255)*f);
        return r<<16|g<<8|blue;
    }

    void draw(Plot out,double t) {
        if(doubled()){
            new ElementMotion(out,tones[0],t,visualSeed,true).draw(tones[0]);
            return;
        }
        if(pair!=null){pair.draw(out,t);return;}
        if(form==Form.FIRESTORM){
            firestorm(out,t);
            return;
        }
        if(!spins() && form!=Form.CANOPY && form!=Form.ECLIPSE) {
            drawFront(out,t);
            return;
        }
        double bloom=tones.length==2?.43:.53;
        double join=smooth((t-bloom+.17)/.17);
        double release=pop((t-bloom)/.34);
        double tail=smooth((1-t)/.23);
        double entry=pop(t*9);
        int count=tones.length;
        if(kinds.contains(Divine)) {
            out.shape(RING,0,1.24*entry,0,(.54+.28*release)*entry,offset,.12*sin(t*6),Divine.color);
            out.shape(ARC,0,1.31*entry,0,.86*entry,t*7,.12*sin(t*6),0xfff8b0);
        }
        if(kinds.contains(Void)){
            double size=(.14+.19*release)*entry*tail;
            out.sprite(DISC,0,.54*entry,0,size,0,0x0c0020);
            out.sprite(RING,0,.54*entry,0,size*1.12,0,0x60ffff);
        }
        int steps=arms>=5?15:20;
        double shaft=clamp(1+(spell.has("Focus")?.21:0)-(spell.has("Bloom")?.15:0),.7,1.3);
        // Rotating radial frame shared by the trunk, braids and terminal details.
        for(int arm=0;arm<arms;arm++) {
            double base=offset+TAU*arm/arms+spin*t;
            double stagger=.02*(arm%3);
            double front=pop((t-stagger)/(bloom+.04));
            double retreat=smooth((t-.65)/.35);
            for(int j=0;j<=steps;j++) {
                double f=j/(double)steps;
                if(f>front+.06 || f<retreat-.05)continue;
                double visibility=smooth((front-f+.08)*9)*smooth((f-retreat+.08)*9)*tail*entry;
                if(visibility<.001)continue;
                double r=.08+.65*sin(f*PI*.89), y=.06+1.12*f;
                double a=base+twist*f;
                // Each ingredient deforms the whole structure, including its partners.
                for(Tone tone:tones)switch(tone) {
                    case Earth -> {r=.55*r+.41*f+.13; y*=.76; a-=.48*f;}
                    case Ice -> {r=.42*r+.55*f; y+=.19*f*cos(arm*PI); a-=.54*f;}
                    case Nature -> {r+=.12*sin(f*TAU+t*4); y+=.13*f; a+=.52*sin(PI*f);}
                    case Venom -> {r+=.09*sin(11*f-9*t); y+=.14*f*sin(arm*5+t*4);}
                    case Water -> {r=.48*r+.58*f; y=.54*y+.56*sin(PI*f); a+=.36*f;}
                    case Fire -> {r*=1-.38*f; y+=f*(.21+.12*sin(arm*7+t*11));}
                    case Air -> {r=.53*r+.42*f; a+=2.3*f; y+=.13*f;}
                    case Cosmic -> {r+=.18*sin(TAU*f); y+=.17*sin(a)*f; a+=1.9*f;}
                    case Dark -> {r*=1-.58*f*f; a-=1.6*f; y+=.12*sin(f*PI);}
                    case Void -> {r=.12+.95*r*(1-f*f); y=.78*y+.09; a+=2.7*f;}
                    case Lightning -> {r+=.09*sin(arm*7+f*23+9*t); a+=.12*cos(27*f-8*t);}
                    case Light -> {r+=.28*f*f; y+=.18*f; a-=.35*f;}
                    case Divine -> {r=.28+.48*r; y+=.14*f; a-=.42*f;}
                }
                // The partners constrain each other's growth before the tips meet.
                double arch=sin(PI*f),fold=smooth((f-.35)/.65);
                switch(form) {
                    case CANOPY -> {r*=.32+1.28*fold; y=.5*y+.68*pop(f); a+=.4*fold;}
                    case ECLIPSE -> {r=(.42*r+.34*arch)*(1-.93*release); y=(.43*y+.39*f)*(1-.55*release); a+=TAU*f*.23;}
                    case HALO -> {r=.52*r+.5*pop(f*2); y=.68*y+.38*arch; a+=1.15*fold;}
                    case LATTICE -> {r=.4*r+.57*arch; y=.68*y+.31*(1-cos(PI*f)); a+=.76*arm*f;}
                    case VORTEX -> {r*=.7+.55*f; a+=1.7*f;}
                }
                // The leading ends meet at one point before the full structure springs open.
                double meet=join*(1-release)*smooth((f-.48)*2);
                r=(r*(1-meet)+(form==Form.ECLIPSE?0:release*f*.26))*entry;
                y=(y*(1-meet)+1.14*meet+.13*release*f)*shaft;
                double ca=cos(a),sa=sin(a);
                double x=r*ca,z=r*sa;
                for(int k=0;k<count;k++) {
                    Tone tone=tones[k];
                    double charge=pop((t-stagger-k*.095-f*.15)*8);
                    if(charge<=0)continue;
                    double phase=TAU*k/count+f*(TAU+twist*2)-(spins()?t*7:0);
                    double braid=(.044+.072*sin(PI*f))*(1-.88*meet);
                    double side=braid*cos(phase),lift=braid*sin(phase);
                    double cx=x-side*sa+lift*ca,cz=z+side*ca+lift*sa,cy=y+.52*lift;
                    double size=visibility*charge*(.062-.018*f)*(count==3?.88:1);
                    double pulse=exp(-pow((t-.08*k-f*.32)*12,2));
                    int tint=mix(tone.color,core,.42*pulse+.32*meet);
                    if(tone==Earth)out.block(cx,cy,cz,size*(1+.36*pulse),phase,tint);
                    else {
                        var shape=switch(tone){
                            case Cosmic,Light,Divine -> STAR;
                            case Air -> ARC;
                            case Nature -> LEAF;
                            case Venom,Water -> BUBBLE;
                            case Dark -> MIST;
                            default -> DISC;
                        };
                        out.sprite(shape,cx,cy,cz,size*(tone==Dark?3.2:1.65)*(1+.36*pulse),phase,tint);
                    }
                    int joint=(int)round(steps*(k+1.)/count);
                    if(j==joint) {
                        double bud=charge*visibility*pop((t-.085*k-.105*f)*9);
                        detail(out,tone,cx,cy,cz,a,phase,bud,t,arm);
                    }
                }
            }
        }
        // The shared center breaks into a spiral carrying alternating colors.
        double beat=sin(PI*release);
        if(t>bloom-.12) {
            double height=1.14*shaft;
            out.block(0,height,0,.145*join*(1-release),t*6,core);
            for(int i=0;i<32 && beat>.001;i++) {
                double a=TAU*i/32+offset+(spins()?release*.75:0);
                double r=release*(.9+.11*sin(a*arms));
                double h=height+.14*sin(arms*a)*beat-.44*release;
                switch(form) {
                    case CANOPY -> {r*=.79+.28*cos(arms*a);h+=.25*beat;}
                    case ECLIPSE -> {r=1-release;h+=.45*sin(a)*r;}
                    case HALO -> h+=.45*release;
                    case LATTICE -> h+=.52*sin(2*a)*beat;
                    case VORTEX -> a+=release*2;
                }
                int tint=mix(tones[i%count].color,core,1-release);
                out.block(r*cos(a),h,r*sin(a),.045*beat,a,tint);
            }
        }
    }

    private double patchAngle(int i){
        return offset+i*2.39996323+.16*ElementMotion.sample(visualSeed,2+i);
    }
    private double patchRadius(int i,int count){
        return (.79+.06*ElementMotion.sample(visualSeed,16+i))*sqrt(i/(count-1.));
    }

    private void firestorm(Plot out,double t) {
        boolean twin=ElementMotion.twinFunnels(visualSeed);
        fireColumn(out,t,twin,0);
        if(twin)fireColumn(out,t,true,1);
    }

    private void fireColumn(Plot out,double t,boolean twin,int side){
        boolean extraFire=tones[1]==Fire;
        double spread=(spell.has("Focus")?.72:1)*(spell.has("Bloom")?1.23:1);
        double height=(spell.has("Focus")?1.16:1)*(tones.length==3&&!extraFire?1.17:1);
        if(twin)height*=.77+.09*ElementMotion.sample(visualSeed,30+side);
        double wind=clamp((t-.10)/.90,0,1),fade=smooth((1-t)/.19);
        double lift=smooth((t-.80)/.20),ignition=1.34*smooth((t-.26)/.41);
        double axis=offset+1.2*wind;
        double gap=twin?(side==0?.48:-.48)*spread*pop(wind*5):0;
        double cx=gap*cos(axis),cz=gap*sin(axis);
        double phase=offset+side*PI;
        double width=twin?.52:1, scale=twin?.72:1;
        ElementMotion.funnel(out,phase,wind,lift,fade,spread*width,height,ignition,cx,cz,scale);

        // Pull each existing flame inward before it climbs and fans out.
        int patches=extraFire?12:9;
        for(int i=0;i<patches;i++){
            double start=patchAngle(i),r0=patchRadius(i,patches);
            // Assign each original patch once, before the two axes begin to turn.
            if(twin && (cos(start-offset)<0?1:0)!=side)continue;
            double age=t-.14-.16*r0;
            if(age<=0){
                ElementMotion.firePatch(out,t,i,start,spread*r0,1);
                continue;
            }
            double pull=smooth(age/.21),rise=smooth((age-.045)/.38);
            double v=rise*(.17+.79*((i*5)%patches)/(patches-1.));
            double a=start-15*age*pop(age/.27)+3*v;
            double r=(1-pull)*r0+width*(pull*(.14+.60*v*v+.055*sin(2*a+6*wind))+.2*lift);
            double x=cx*pull+spread*(r*cos(a)+width*.15*v*sin(7*wind));
            double z=cz*pull+spread*(r*sin(a)+width*.13*v*cos(7*wind));
            double base=height*(1.18*v+.35*lift);
            ElementMotion.flame(out,t,i,a,x,base,z,(1-(twin?.55:.35)*pull)*fade);
        }

        // A tighter helix follows the ignition front, feeding fire up from
        // the foot of the vortex until the whole funnel lifts away.
        // Shorter twin cores need fewer samples to stay continuous.
        int steps=twin?39:61;
        for(int strand=0;strand<2;strand++)for(int j=0;j<=steps;j++){
            double v=j/(double)steps,strength=fade*smooth((ignition-v)*4);
            if(strength<.001)continue;
            double a=phase+PI*strand+v*9-16*wind;
            double r=.078+.45*v*v+.034*sin(v*16-23*t);
            double x=cx+spread*width*(r*cos(a)+.15*v*sin(7*wind));
            double z=cz+spread*width*(r*sin(a)+.13*v*cos(7*wind));
            double y=height*(.06+1.29*v+.35*lift);
            double pulse=.5+.5*sin(v*23-32*t+strand*PI);
            out.block(x,y,z,(.062+.032*pulse)*strength*scale,a,heat(.24+.65*pulse));
            if(j==steps-3){
                out.sprite(flameFrame((int)(t*40)+j+strand),x,y+.09*strength,z,
                        (.12+.045*pulse)*strength*scale,a,0xffffff);
            }
        }

        // Ember trails climb through the center and escape over the rim.
        for(int i=side;i<44;i+=twin?2:1){
            double u=(wind*1.73+i*.618)%1;
            if(u>ignition)continue;
            double a=phase+i*2.4-16*wind,r=spread*width*(.16+.72*u*u);
            out.block(cx+r*cos(a),height*(.08+1.68*u+.35*lift),cz+r*sin(a),
                    (.018+.022*sin(PI*u))*fade,a,i%3==0?0xff5109:0xffdc4a);
        }
    }

    private static int heat(double f) {
        return f<.22?0xfff4a0:f<.43?0xffc21e:f<.66?0xff700a:f<.84?0xff3908:0xd52008;
    }

    private static void fireRibbon(Plot out,int i,double a,double reach,double lift,double age,double power) {
        double w=age*13+i*6.94,h=lift*power;
        for(int band=0;band<2;band++){
            for(int j=0;j<25;j++){
                double f=j/24.;
                double b=a+age*6.7+f*2.42+band*.28;
                double r=reach*(1.18-.49*f+.1*sin(f*6+w*.4)-.14*band);
                double y=.08+h*(.09+.99*f-.19*band*f);
                double s=(.013+.073*sin(PI*f))*power;
                out.sprite(DISC,r*cos(b),y,r*sin(b),s,b,heat(1-f*.82+band*.14));
                if(j%3==0)out.sprite(MIST,r*cos(b),y,r*sin(b),s*3.8,b,0xff5306);
            }
        }
        if(i==0)out.shape(ARC,0,.14,0,1.03*power,w,.12,0xffbc17);
        for(int j=0;j<7;j++){
            double q=j*2.4+i*3.72,u=(age*1.29+j*.289)%1;
            double r=reach*(1+.34*sin(q)*u),b=a+.34*sin(4*q)*u+age*2;
            out.block(r*cos(b),.19+h*u*(1.44+.38*sin(q)),r*sin(b),
                      .024*power*(1-.54*u),w+q,j%2==0?0xffac13:0xffed83);
        }
    }

    // The drop, splash, and steam share a landing time and ground position.
    private void quench(Plot out,double t,double spread,double height,double fade) {
        int patches=tones.length==3&&kinds.size()==2?12:9;
        for(int i=0;i<patches;i++){
            double a=patchAngle(i),r=spread*patchRadius(i,patches);
            double x=r*cos(a),z=r*sin(a);
            double hit=.33+.35*i/(patches-1.),elapsed=t-hit;
            ElementMotion.firePatch(out,t,i,a,r,1-smooth(elapsed/.065));
            ElementMotion.rainDrop(out,i,a,x,z,height,elapsed);
            if(elapsed<0)continue;
            for(int j=0;j<3;j++){
                double u=(elapsed-.032*j)/.32;
                if(u<0||u>=1)continue;
                double b=a+j*2.4,d=.255*u+.051*j;
                double y=.085+u*(.82+.16*sin(i+j))*height;
                out.sprite(u<.36?PUFF:u<.71?WISP:FLECK,x+d*cos(b),y,z+d*sin(b),
                        (.1575+.12*u)*pop(u*8)*fade,(i+j)%4*PI/2,0xffffff);
            }
        }
    }

    // One moving crown of contact points. Every ingredient acts on those same
    // points: e.g. a wave lifts the spires and the discharge tracks their tips.
    private void drawFront(Plot out,double t) {
        double spread=(spell.has("Focus")?.72:1)*(spell.has("Bloom")?1.23:1);
        double height=spell.has("Focus")?1.24:1;
        double rise=pop(t*5),fade=smooth((1-t)/.26);
        boolean steam=kinds.contains(Fire)&&kinds.contains(Water);
        if(kinds.contains(Void))spread*=1-.86*smooth((t-.33)/.61);
        if(kinds.contains(Air))spread*=1.16;
        if(kinds.contains(Earth))height*=.82;
        if(kinds.contains(Divine))height*=1.2;
        if(steam){
            quench(out,t,spread,height,fade);
            if(kinds.size()==2)return;
        }
        double top=height*rise*(.85+.13*sin(PI*t));
        int paths=arms+(kinds.contains(Ice)?0:1);
        // Limit nested discharges to the same particle budget as a single storm.
        int bolts=0,fires=0;
        for(Tone tone:tones){
            if(tone==Lightning)bolts++;
            if(tone==Fire)fires++;
        }
        if(steam)paths=min(paths,4);
        else if(fires>0)paths=min(paths,600/(76*fires+50*bolts+12*(tones.length-fires-bolts)));
        if(bolts>1)paths=min(paths,bolts==3?4:5);
        for(int k=0;k<tones.length;k++) {
            Tone tone=tones[k];
            if(steam&&(tone==Fire||tone==Water))continue;
            double strength=pop((t-.04*k)*9)*fade;
            if(strength<=.001)continue;
            double a=offset+k*2.4, r=spread*rise;
            switch(tone) {
                case Divine -> {
                    out.shape(RING,0,top*1.35,0,.68*r,a,.11*sin(5*t),tone.color);
                    out.shape(RING,0,top*1.35+.06,0,.55*r,a,0,0xfff9b0);
                }
                case Water -> out.shape(RING,0,.065+k*.03,0,r*(.65+.42*t),a,0,0x63eaff);
                case Cosmic -> {
                    for(int sign:new int[]{-1,1}) {
                        double orbit=a+sign*t*3;
                        out.shape(RING,0,.72*top,0,.92*r,orbit,sign*.67,sign==1?0xfe87ff:0x8497ff);
                        out.sprite(STAR,.85*r*cos(orbit),.72*top,-.85*r*sin(orbit),.16*strength,orbit,0xffffff);
                    }
                }
                case Void -> {
                    double size=(.11+.25*t)*strength;
                    out.sprite(DISC,0,.59*top,0,size,0,0x100720);
                    out.sprite(RING,0,.59*top,0,size*1.12,0,0x99fff9);
                }
                case Air -> {
                    for(int j=0;j<3;j++)
                        out.shape(ARC,0,top*(.22+.36*j),0,r*(.68+.14*j),a+11*t+j*2,.17,0xcafff7);
                }
                case Light -> out.sprite(STAR,0,top*.7,0,(.48+.21*cos(t*14))*strength,a+t,0xfffddd);
                default -> {}
            }
        }
        for(int i=0;i<paths;i++) {
            double a=offset+TAU*i/paths;
            double age=clamp((t-.022*(i%4))/.93,0,1);
            if(age<=0)continue;
            double seed=sin(i*17+offset);
            double reach=spread*(.72+.13*seed)*pop(age*4);
            double lift=height*(.81+.19*cos(i*5+offset))*pop(age*5);
            if(kinds.contains(Water))lift*=.45+.67*sin(PI*age);
            if(kinds.contains(Nature))reach*=.45+.55*pop(age*2);
            if(kinds.contains(Air))a+=2.7*age;
            if(kinds.contains(Dark))reach*=1-.52*age;
            double ca=cos(a),sa=sin(a),x=reach*ca,z=reach*sa;
            double y=.08+lift;
            for(int k=0;k<tones.length;k++){
                Tone tone=tones[k];
                if(steam&&(tone==Fire||tone==Water))continue;
                double power=pop((age-.035*k)*10)*fade;
                if(power<.001)continue;
                double wave=age*13+i*3+k*2;
                int tint=tone.color;
                double side=.15*(k-(tones.length-1)*.5)*power;
                double px=x-sa*side,pz=z+ca*side;
                switch(tone){
                    case Earth -> {
                        for(int j=0;j<4;j++){
                            double f=j/3.;
                            out.block(px*(.7+.3*f),.05+lift*f,pz*(.7+.3*f),
                                    (.18-.055*f)*power,a*.17,j==3?0xffbd65:j==2?tint:0x793c24);
                        }
                    }
                    case Ice -> {
                        double h=.6*lift*power;
                        out.sprite(SHARD,px,.04+h,pz,h,.15*sin(a),tint);
                        out.sprite(SHARD,px,.035+.65*h,pz,.67*h,.15*sin(a),0xe2ffff);
                        out.sprite(SHARD,px,.05+.54*h,pz,.61*h,(i%2==0?1:-1)*.63,0x439af9);
                    }
                    case Lightning -> {
                        // Strike the contact point from above, then arc back to the hub.
                        double beat=floor(age*5);
                        for(int j=0;j<=48;j++){
                            double f=j/48.;
                            if(f>pop(age*6))break;
                            double d=.19*ElementMotion.zigzag(f,i+beat*5+k);
                            double u=min(1,2*f);
                            double h=f<.5?y+.75*(1-u):y*(2-2*f)+.24*sin(PI*(2*f-1));
                            double s=min(1,2-2*f);
                            out.block(x*s-sa*d,.06+h,z*s+ca*d,(j<24?.033:.027)*power,a,
                                    j%4==0||cos(age*31)>.6?0xffffff:tint);
                        }
                        out.sprite(STAR,x,y,z,.18*power,wave,0xffffff);
                    }
                    case Fire -> fireRibbon(out,i,a+(k>0&&tones[k-1]==Fire?.26*k:0),reach,lift,age,power);
                    case Water -> {
                        for(int j=0;j<10;j++){
                            double f=j/9.;
                            out.sprite(DISC,x*f,.065+lift*sin(f*PI*.64),z*f,
                                    (.073-.032*f)*power,a,mix(tint,0xacfaff,f));
                        }
                        out.sprite(BUBBLE,px,y,pz,(.16+.06*sin(wave))*power,0,0x80eaff);
                    }
                    case Nature -> {
                        for(int j=0;j<=10;j++){
                            double f=j/10.,d=.093*sin(PI*f);
                            out.sprite(LEAF,px*f-sa*d,y*f,pz*f+ca*d,
                                    (j%3==1?.175:.081)*power,(j%2==0?1:-1)*.87,j%3==1?tint:0x28893c);
                        }
                        out.sprite(STAR,px,y,pz,.17*power,wave*.2,0xff92bc);
                    }
                    case Venom -> {
                        for(int j=0;j<4;j++){
                            double u=(age*1.8+.25*j)%1;
                            double d=.16*sin(5*u+i);
                            out.sprite(BUBBLE,px-sa*d,.07+y*u,pz+ca*d,
                                    (.09+.12*sin(PI*u))*power*(1-u*u),0,tint);
                        }
                        out.sprite(MIST,px,.18,pz,.39*power,0,0x75d51d);
                    }
                    case Dark -> {
                        for(int j=0;j<7;j++){
                            double f=j/6.,b=a-f*1.7,r=reach*(1-.61*f);
                            out.sprite(MIST,r*cos(b),.09+y*f,r*sin(b),(.37-.15*f)*power,b,
                                    j==6?tint:0x240738);
                        }
                        out.sprite(ARC,px,y,pz,.23*power,a-age*5,0xac58ff);
                    }
                    case Light -> {
                        out.sprite(STAR,px,y,pz,.27*power,wave*.16,0xffffff);
                        out.sprite(SHARD,px,y*.63,pz,y*.46*power,0,0xffdc57);
                    }
                    case Divine -> out.sprite(STAR,px,top*1.35,pz,.17*power,0,0xfff3a5);
                    case Cosmic -> out.sprite(STAR,px,y,pz,.15*power,wave*.24,0xfbbaff);
                    case Air -> out.sprite(ARC,px,y,pz,.25*power,wave,tint);
                    case Void -> out.sprite(DISC,px,y,pz,.115*power,0,0x180627);
                }
            }
        }
    }

    private void detail(Plot out,Tone tone,double x,double y,double z,double a,double phase,
                        double bud,double t,int arm) {
        if(bud<.01)return;
        double ca=cos(a),sa=sin(a);
        int accent=tones[(arm+1)%tones.length].color;
        if(tone==Divine || tone==Cosmic || tone==Air) {
            out.shape(tone==Air?ARC:RING,x,y,z,.29*bud,a+phase,tone==Cosmic?.83:.11,tone.color);
            out.sprite(STAR,x,y,z,.11*bud,phase,0xffffff);
            return;
        }
        if(tone==Void) {
            out.sprite(DISC,x,y,z,.19*bud,0,0x090219);
            out.sprite(RING,x,y,z,.22*bud,0,0x62f0f7);
            return;
        }
        for(int j=0;j<7;j++) {
            double u=j/6.,b=TAU*j/7+phase;
            double side=0,h=0,r=0,size=.045;
            int tint=tone.color;
            switch(tone) {
                case Earth -> {side=(j%3-1)*.135; h=.11*(j/3); size=.082; tint=j<3?0x995132:0xffbf65;}
                case Ice -> {side=(j%2==0?1:-1)*u*.17; h=u*.35; size=.066-.04*u; tint=j%2==0?0xc9ffff:0x4cbcff;}
                case Nature -> {side=.13*cos(b); r=.13*sin(b); h=.09*sin(PI*u); size=.062; tint=j%2==0?0xa4ff58:mix(0xff92bb,accent,.26);}
                case Fire -> {side=.065*sin(u*6+t*13); h=.43*u; size=.083-.06*u; tint=mix(0xffee73,0xff3814,u);}
                case Lightning -> {side=.085*sin(j*4+t*14); r=.28*u; h=.28*u; tint=j%2==0?0xffffff:tone.color;}
                case Water -> {side=.21*(u-.5); r=.23*u; h=.21*sin(PI*u); tint=j<4?0x7deaff:tone.color;}
                case Venom -> {side=.1*cos(b); h=.1*sin(b)+.18*t; size=.041; tint=j==1?0xfaffba:tone.color;}
                case Light -> {r=.3*u; h=.27*u; size=.07-.05*u; tint=j<3?0xffffff:tone.color;}
                case Dark -> {side=.16*cos(b); h=.25*u; r=.12*sin(b); tint=j==6?0xf6a1ff:0x381553;}
            }
            out.sprite(tone==Nature?LEAF:STAR,x+bud*(ca*r-sa*side),y+bud*h,z+bud*(sa*r+ca*side),size*bud*1.65,phase+u,tint);
        }
    }
}
