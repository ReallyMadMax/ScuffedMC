package steel.heritage;

import java.util.LinkedHashMap;
import net.minecraft.client.Minecraft;
import net.minecraft.world.phys.Vec3;

/** Quiet looping effects stay independent of the short-lived burst queue. */
final class SustainedCast {
    private record Key(String tree, int id, int owner) {}
    private static final LinkedHashMap<Key,SustainedCast> live=new LinkedHashMap<>();
    private static final int MAX_AURAS=96;
    private static final double TAU=Math.PI*2;
    private final Key key;
    private final CastSignature style;
    private final ClassTree.Talent talent;
    private final CastParticle[] motes;
    private final int sealStart;
    private Vec3 anchor;
    private int age, remaining;

    private SustainedCast(Key key, ClassTree.Talent talent) {
        this.key=key;
        this.talent=talent;
        style=CastSignature.valueOf(key.tree);
        sealStart=style.timing(key.id).finish();
        motes=new CastParticle[talent.crown()?5:talent.major()?3:2];
    }

    static void refresh(String[] parts) {
        var tree=ClassTree.forJob(parts[1]);
        if(tree==null)return;
        var key=new Key(parts[1],Integer.parseInt(parts[2]),Integer.parseInt(parts[3]));
        Vec3 at=new Vec3(Double.parseDouble(parts[4]),Double.parseDouble(parts[5]),Double.parseDouble(parts[6]));
        int age=Integer.parseInt(parts[7]), remaining=Integer.parseInt(parts[8]);
        if(!Double.isFinite(at.lengthSqr()) || age<0 || remaining<=0)return;
        var effect=live.get(key);
        if(effect==null) {
            var talent=tree.nodes().stream().filter(n->n.id()==key.id).findFirst().orElse(null);
            if(talent==null)return;
            if(live.size()>=MAX_AURAS)live.pollFirstEntry().getValue().stop();
            effect=new SustainedCast(key,talent);
            live.put(key,effect);
        }
        effect.anchor=parts[9].equals("1") ? at : null;
        effect.age=age;
        effect.remaining=Math.min(remaining,40);
    }

    static boolean contains(String tree, int id, int owner) {
        return live.containsKey(new Key(tree,id,owner));
    }

    static void end(String tree, int id, int owner) {
        var fx=live.remove(new Key(tree,id,owner));
        if(fx!=null)fx.stop();
    }

    static void clear() {
        live.values().forEach(SustainedCast::stop);
        live.clear();
    }

    private void stop() {
        for(var mote:motes)if(mote!=null)mote.remove();
    }

    static void tick(Minecraft mc) {
        live.values().removeIf(fx->{
            if(fx.remaining--<=0) {
                fx.stop();
                return true;
            }
            fx.animate(mc);
            fx.age++;
            return false;
        });
    }

    private void animate(Minecraft mc) {
        Vec3 base=anchor;
        double height=2.6;
        if(base==null) {
            var actor=mc.level.getEntity(key.owner);
            if(actor==null || !actor.isAlive() || (actor!=mc.player && actor.isInvisibleTo(mc.player))) {
                stop();
                return;
            }
            base=actor.position();
            height=actor.getBbHeight()+.75;
        } else if(style==CastSignature.Druid)height=key.id==26 ? 15 : 10;
        else if(style==CastSignature.Survival)height=6;
        else if(style==CastSignature.Archer)height=7;
        else height=4;
        if(mc.gameRenderer.mainCamera().position().distanceToSqr(base)>64*64) {
            stop();
            return;
        }
        // Keep the opening and the sustained seal from occupying the same space.
        double phase=age*.055*(key.id%2==0 ? 1 : -1)+key.id;
        boolean major=talent.major();
        double radius=anchor!=null ? 3.2 : major ? 1.75 : 1.23;
        for(int i=0;i<motes.length;i++) {
            boolean seal=major && i==0;
            double a=phase+TAU*(major ? i-1 : i)/(major ? motes.length-1 : motes.length);
            double wave=Math.sin(2*a+age*.04);
            double y=switch(style) {
                case Fighter, Paladin -> .55+.26*wave;
                case Druid, Cleric -> .9+.68*wave;
                case Survival -> key.id==26 ? -.22+.12*wave : .6+.25*wave;
                case Enchanting, Mage -> .86+.58*wave;
                case Bard -> .62+.58*Math.abs(Math.sin(age*.16+i));
                case Assassin, Mining -> .25+.13*wave;
                case Archer -> .54+.35*wave;
            };
            if(anchor!=null && style==CastSignature.Druid)y+=height*.6;
            Vec3 at=seal ? base.add(0,height+.13*Math.sin(age*.08),0)
                    : base.add(radius*Math.cos(a),y,radius*Math.sin(a));
            if(seal && age<sealStart)continue;
            if(motes[i]==null || !motes[i].isAlive() || motes[i].worldChanged(mc.level)) {
                float size=seal ? (talent.crown()?.58f:.4f) : major?.16f:.1f;
                motes[i]=new CastParticle(mc.level,at,seal ? style.crest(key.id) : style.fragment(),
                        CastParticle.Motion.SUSTAIN,talent.tint(),size,3,0,Vec3.ZERO);
                mc.particleEngine.add(motes[i]);
            }
            motes[i].follow(at,seal ? 0 : (float)a, (float)(.76+.16*wave));
        }
    }
}
