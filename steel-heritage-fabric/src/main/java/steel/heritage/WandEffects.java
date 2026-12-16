package steel.heritage;

import net.minecraft.client.Minecraft;
import net.minecraft.core.particles.ParticleTypes;
import net.minecraft.resources.Identifier;
import net.minecraft.sounds.SoundEvent;
import net.minecraft.sounds.SoundEvents;
import net.minecraft.world.phys.Vec3;
import static steel.heritage.CastParticle.Motion.*;
import steel.heritage.ModifierMotion.Phase;
import net.minecraft.world.level.ClipContext;

/** Weave each ingredient around the actual server sweep, including reflected segments. */
final class WandEffects {
    private static final double TAU = Math.PI * 2;
    private static final Identifier GLINT = mask("glint");
    private static Identifier mask(String name) { return Identifier.parse("steel_heritage:" + name); }

    enum Tone {
        Fire(0xff6017, "splinter", SoundEvents.BLAZE_SHOOT),
        Ice(0x82faff, "splinter", SoundEvents.GLASS_BREAK),
        Earth(0xd8964f, "tile", SoundEvents.STONE_BREAK),
        Lightning(0xffed37, "glint", SoundEvents.TRIDENT_THUNDER.value()),
        Cosmic(0xb060ff, "glint", SoundEvents.ENDERMAN_TELEPORT),
        Void(0xaf49ff, "glint", SoundEvents.ENDERMAN_TELEPORT),
        Dark(0x5724b8, "splinter", SoundEvents.SOUL_ESCAPE.value()),
        Light(0xfffbc4, "glint", SoundEvents.AMETHYST_BLOCK_CHIME),
        Divine(0xffb932, "tile", SoundEvents.BELL_RESONATE),
        Water(0x209cff, "glint", SoundEvents.GENERIC_SPLASH),
        Air(0xd4ffed, "splinter", SoundEvents.PHANTOM_FLAP),
        Nature(0x57e442, "tile", SoundEvents.GRASS_PLACE),
        Venom(0xc0ff24, "glint", SoundEvents.BEE_STING);

        final int color;
        final Identifier shape;
        final SoundEvent accent;
        Tone(int color, String shape, SoundEvent accent) {
            this.color = color;
            this.shape = mask(shape);
            this.accent = accent;
        }
    }

    static void receive(String[] fields) {
        if(fields.length<10 || Minecraft.getInstance().level==null)return;
        boolean valid=switch(fields[1]){
            case "aura" -> fields.length==17 || fields.length==18;
            case "circle" -> fields.length==13;
            case "panel","guard","raise" -> fields.length==16;
            case "burst" -> fields.length==15 || fields.length==16 || fields.length==18;
            case "trail","reflect","mirror","beam" -> fields.length==10 || fields.length==12 || fields.length==15;
            default -> fields.length==10 || fields.length==15;
        };
        if(!valid)return;
        String[] names = fields[2].split(",");
        if (names.length < 1 || names.length > 2) return;
        Tone[] tones = new Tone[names.length];
        try {
            for (int i=0; i<tones.length; i++) tones[i] = Tone.valueOf(names[i]);
            if(tones.length>1 && java.util.Arrays.asList(tones).contains(Tone.Divine))return;
            java.util.Arrays.sort(tones);
            Vec3 at = vector(fields,3), delta = vector(fields,6);
            if(!Double.isFinite(at.lengthSqr()) || !Double.isFinite(delta.lengthSqr()))return;
            if(fields[1].equals("aura")||fields[1].equals("circle")){
                GuardAura.receive(fields,tones,at,delta);
                return;
            }
            if(fields[1].equals("reflect")||fields[1].equals("mirror")){
                if(fields.length==12 && delta.lengthSqr()<=256*256)
                    ReflectionMotion.receive(Integer.parseInt(fields[10]),Integer.parseInt(fields[11]),tones,at,delta,fields[1].equals("mirror"));
                return;
            }
            if(fields[1].equals("panel")||fields[1].equals("guard")||fields[1].equals("raise")){
                GuardMotion.receive(fields,tones,at,delta);
                return;
            }
            SpellMotion spell=SpellMotion.read(fields);
            switch (fields[1]) {
                case "sun" -> {
                    if(delta.lengthSqr()<=256*256)
                        WandVolume.path(at,new SolarMotion(delta,Math.clamp(spell.radius()/2.5,.5,8.),Minecraft.getInstance().level.getGameTime()));
                }
                case "beam" -> {
                    if(delta.lengthSqr()>.0001 && delta.lengthSqr()<=256*256)
                        WandVolume.path(at,new ChannelMotion(tones,delta,spell.radius(),Minecraft.getInstance().level.getGameTime(),fields.length==12 && fields[11].equals("continuation")));
                }
                case "trail", "arc" -> {
                    if(delta.lengthSqr()>256*256)return;
                    braid(at,delta,tones,fields[1].equals("arc"),spell.radius());
                    if(fields.length==12){
                        double start=Double.parseDouble(fields[10]);
                        if(start>=0 && start<10000 && delta.lengthSqr()>.00001)
                            WandVolume.path(at,new PathMotion("trail",delta,start,fields[11]));
                    }
                }
                case "cast", "selfcast" -> {
                    // Barrier's separate raise cue owns the only launch animation.
                    WandSound.launch(at,tones,spell);
                }
                case "bounce","pierce","relay","echo","split" -> {
                    WandSound.trigger(at,fields[1]);
                    WandVolume.path(at,new PathMotion(fields[1],delta,0,""));
                }
                case "utility" -> {
                    if(spell.has("Totem") && spell.strength()==.4f && delta.lengthSqr()==0)WandSound.beat(at);
                    var marks=new ModifierMotion(spell,Phase.UTILITY);
                    if(marks.ticks>0)WandVolume.path(at,new WandVolume.Motion(){
                        public int ticks(){return marks.ticks;}
                        public void draw(ElementMotion.Plot plot,double t,float partial){
                            marks.draw(plot,t*marks.ticks);
                        }
                    });
                }
                case "burst" -> {
                    long field=0;
                    int duration=0;
                    if(fields.length==18){
                        field=Long.parseLong(fields[16]);
                        duration=Integer.parseInt(fields[17]);
                        if(!spell.has("Lingering")||field<=0||duration<1||duration>20000)return;
                        if(WandVolume.refresh(field,duration))return;
                    }
                    ImpactFace facing=ImpactFace.UP;
                    if(fields.length>=16 && fields[15].startsWith("face=")){
                        facing=ImpactFace.valueOf(fields[15].substring(5).toUpperCase(java.util.Locale.ROOT));
                    } else if(fields.length>=16 && !fields[15].equals("-")){
                        int id=Integer.parseInt(fields[15]);
                        boolean guarded=GuardMotion.contact(id,tones,at,delta);
                        boolean reflected=ReflectionMotion.contact(id,tones,at);
                        if(field==0 && (guarded||reflected)&&!spell.has("Ward"))return;
                    }
                    if(facing==ImpactFace.UP && spell.has("Ward") && Minecraft.getInstance().level.getChunkSource().getChunk((int)Math.floor(at.x)>>4,(int)Math.floor(at.z)>>4,net.minecraft.world.level.chunk.status.ChunkStatus.FULL,false)!=null){
                        var mc=Minecraft.getInstance();
                        var hit=mc.level.clip(new ClipContext(at.add(0,.05,0),at.add(0,-4,0),
                            ClipContext.Block.COLLIDER,ClipContext.Fluid.NONE,mc.player));
                        if(hit.getType()==net.minecraft.world.phys.HitResult.Type.BLOCK)at=hit.getLocation();
                    }
                    if(spell.has("Power"))WandVolume.path(at,new PathMotion("power",fields.length>=16&&fields[15].startsWith("face=")?facing.normal:delta,0,""));
                    flare(at,tones,spell,delta.lengthSqr()>.001?Phase.HIT:Phase.BURST,facing,field,duration,delta);
                }
            }
        } catch (IllegalArgumentException invalid) {
            // Ignore cues for elements introduced by a newer server.
        }
    }

    private static void accent(Vec3 at,Tone tone,float radius,ImpactFace facing) {
        var type=switch(tone) {
            case Fire -> ParticleTypes.FLAME;
            case Water -> ParticleTypes.SPLASH;
            case Dark, Void -> ParticleTypes.REVERSE_PORTAL;
            case Lightning -> ParticleTypes.ELECTRIC_SPARK;
            case Air -> ParticleTypes.CLOUD;
            default -> null;
        };
        if(type==null)return;
        int count=tone==Tone.Air?7:18;
        for(int i=0;i<count;i++){
            double a=i*TAU/count, dx=Math.cos(a), dz=Math.sin(a);
            double r=radius*(.12+.08*(i%4));
            var level=Minecraft.getInstance().level;
            double lift=tone==Tone.Fire?.08+.035*(i%4):.06;
            var point=at.add(facing.orient(new Vec3(dx*r,.09,dz*r)));
            var velocity=facing.orient(new Vec3(tone==Tone.Air?-dz*.13:dx*.055,lift,tone==Tone.Air?dx*.13:dz*.055));
            level.addParticle(type,point.x,point.y,point.z,velocity.x,velocity.y,velocity.z);
        }
    }

    private static Vec3 vector(String[] f,int i) {
        return new Vec3(Double.parseDouble(f[i]),Double.parseDouble(f[i+1]),Double.parseDouble(f[i+2]));
    }

    private static void braid(Vec3 at, Vec3 delta, Tone[] tones, boolean arc,float radius) {
        if(delta.lengthSqr()<.00001)return;
        float width=Math.clamp((float)Math.sqrt(radius/2.5),.65f,1.8f);
        int life=Math.clamp(5+(int)(delta.length()*1.3),5,10);
        Vec3 axis = delta.normalize();
        Vec3 right = axis.cross(Math.abs(axis.y)>.95 ? new Vec3(1,0,0) : new Vec3(0,1,0)).normalize();
        Vec3 up = axis.cross(right);
        int steps = Math.clamp((int)Math.ceil(delta.length()*4),1,48);
        for (int i=0; i<steps; i++) {
            Vec3 p = at.add(delta.scale((double)i/steps));
            double phase = p.dot(axis)*3;
            if (arc) p = p.add(right.scale(.14*Math.sin(i*2.7)));
            spark(p,GLINT,HALO,0xffffff,.10f,4,Vec3.ZERO);
            for (int j=0; j<tones.length; j++) {
                Tone t = tones[j];
                double a = phase + TAU*j/tones.length;
                double c=Math.cos(a),s=Math.sin(a);
                Vec3 radial=right.scale(c).add(up.scale(s));
                Vec3 offset=switch(t) {
                    case Fire -> radial.scale(.09).add(0,.1+.08*s,0);
                    case Ice -> right.scale(.16*Math.signum(c)).add(up.scale(.08*s));
                    case Earth -> up.scale(-.13).add(right.scale(.13*Math.signum(s)));
                    case Lightning -> right.scale(.22*Math.sin(a*4.3)).add(up.scale(.18*Math.cos(a*3.1)));
                    case Cosmic -> right.scale(.31*c).add(up.scale(.13*s));
                    case Void -> radial.scale(.29);
                    case Dark -> radial.scale(.24+.07*Math.sin(a*3));
                    case Light -> up.scale(.06*s);
                    case Divine -> right.scale(.19*c).add(up.scale(.14*Math.abs(s)));
                    case Water -> up.scale(.2*s).add(right.scale(.08*c));
                    case Air -> radial.scale(.18+.1*c);
                    case Nature -> right.scale(.15*s).add(up.scale(.18*Math.sin(2*a)));
                    case Venom -> radial.scale(.1).add(0,.12*Math.abs(s),0);
                };
                if(tones.length>1) {
                    // Wind the ingredients about the same axis and pinch them together
                    // at intervals along the projectile's actual flight path.
                    double pinch=.5+.5*Math.sin(phase*.72);
                    offset=radial.scale(.22*pinch).add(offset.scale(.38*pinch));
                }
                Vec3 velocity=switch(t) {
                    case Fire, Venom -> new Vec3(.012*c,.035+.02*Math.abs(s),.012*s);
                    case Earth, Water -> new Vec3(0,-.028,0);
                    case Void -> offset.scale(-.14);
                    case Air, Cosmic -> axis.cross(offset).scale(.2);
                    default -> offset.scale(.055);
                };
                if(tones.length>1)velocity=velocity.scale(.35).subtract(offset.scale(.08));
                spark(p.add(offset.scale(width)),t.shape,HALO,t.color,
                        (float)(.115+.038*c)*width,t==Tone.Lightning?3:life,velocity);
            }
        }
    }

    private static void flare(Vec3 at,Tone[] tones,SpellMotion spell,Phase phase,ImpactFace facing,long field,int duration,Vec3 delta) {
        if(field==0 && spell.has("Weathercall") && spell.strength()==.4f && phase==Phase.HIT)WandSound.beat(at);
        if(field==0 && spell.has("Channel") && !spell.has("Ward") && !spell.has("Familiar") && phase==Phase.HIT){
            // A short contact flare replaces stacks of overlapping full-duration bursts.
            if(tones.length==2 && channelContact(at,tones,spell,facing))return;
            for(var tone:tones)accent(at,tone,Math.min(1,spell.size()),facing);
            return;
        }
        var fusion=WandVolume.emit(tones,at,spell,phase,facing,field,duration,delta);
        WandSound.impact(at,tones,spell,fusion);
        if(tones.length==1 && tones[0]==Tone.Void)return;
        if(tones.length==1&&!spell.has("Ward"))accent(at,tones[0],spell.size(),facing);
        if(tones.length>1||spell.has("Ward"))return;
        int count=Math.clamp(Math.round(12*spell.force()),6,24);
        for(int i=0;i<count;i++) {
            Tone tone=tones[i%tones.length];
            double a=i*2.399963, y=(i+.5)/count, r=Math.sqrt(1-y*y);
            Vec3 v=facing.orient(new Vec3(Math.cos(a)*r,y,Math.sin(a)*r)).scale(spell.size()*.105);
            if(tone==Tone.Dark)
                spark(at.add(v.scale(7)),tone.shape,HALO,tone.color,.12f,8,v.scale(-1));
            else spark(at,tone.shape,SHARD,tone.color,.125f,10+i%6,v);
        }
    }

    private static boolean channelContact(Vec3 at,Tone[] tones,SpellMotion spell,ImpactFace facing){
        Tone other=tones[1];
        int color,count=5;
        if(tones[0]==Tone.Fire){
            switch(other){
                case Ice,Water -> {color=0xffffff;count=10;}
                case Earth -> {color=0xff8714;count=4;}
                case Lightning -> color=0xff1625;
                case Light -> {color=0xffe147;count=14;}
                case Venom -> color=0x80ff18;
                case Nature -> color=0x33292a;
                case Void -> {color=0xe32312;count=3;}
                default -> {return false;}
            }
        }else if((tones[0]==Tone.Earth && other==Tone.Water)||(tones[0]==Tone.Water && other==Tone.Earth)){
            color=0x93572e;count=8;
        }else{
            Tone first=tones[0];
            if(first==other || first==Tone.Divine || other==Tone.Divine)return false;
            if(FusionBeam.rank(first)>FusionBeam.rank(other)){
                other=first;
                first=tones[1];
            }
            // Keep the approved waterspout, frozen rain and conductive rain contacts.
            if(first==Tone.Water && FusionBeam.rank(other)<=FusionBeam.rank(Tone.Lightning))return false;
            color=PairChannel.contact(first,other);
            count=other==Tone.Void || other==Tone.Dark?3:5;
        }
        double phase=Minecraft.getInstance().level.getGameTime()*.8;
        for(int i=0;i<count;i++){
            double a=phase+i*2.4;
            Vec3 v=facing.orient(new Vec3(Math.cos(a),.45+.23*(i%4),Math.sin(a))).scale(.065*spell.size());
            spark(at.add(v.scale(1.4)),Tone.Earth.shape,SHARD,color,.085f,5+i%3,v);
        }
        return true;
    }

    private static void spark(Vec3 at,Identifier mask,CastParticle.Motion motion,int color,float size,int life,Vec3 velocity) {
        var mc=Minecraft.getInstance();
        mc.particleEngine.add(new CastParticle(mc.level,at,mask,motion,color,size,SpellMotion.visualTicks(life),
                (float)(.14/SpellMotion.VISUAL_DURATION),velocity.scale(1/SpellMotion.VISUAL_DURATION)));
    }
}
