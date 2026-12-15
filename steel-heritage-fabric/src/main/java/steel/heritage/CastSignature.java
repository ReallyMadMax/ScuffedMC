package steel.heritage;

import com.google.gson.Gson;
import com.google.gson.reflect.TypeToken;
import java.io.IOException;
import java.io.InputStreamReader;
import java.nio.charset.StandardCharsets;
import java.util.Map;
import java.util.Locale;
import net.minecraft.resources.Identifier;
import net.minecraft.sounds.SoundEvent;
import net.minecraft.world.phys.Vec3;

/** Short opening gesture shared by ordinary and ultimate casts. */
enum CastSignature {
    Archer(3), Fighter(6), Mage(3), Assassin(4), Cleric(6), Paladin(5),
    Druid(5), Bard(4), Mining(6), Survival(3), Enchanting(4);

    // Shared with tools/cast_audio.py. Each tree lists regular casts, then IDs 23–26.
    record Timing(int hit, int pulse, int finish) {}
    private static final Map<String,int[][]> TIMINGS = loadTimings();
    private static Map<String,int[][]> loadTimings() {
        try (var reader=new InputStreamReader(CastSignature.class.getResourceAsStream(
                "/assets/steel_heritage/cast_timing.json"), StandardCharsets.UTF_8)) {
            return new Gson().fromJson(reader,new TypeToken<Map<String,int[][]>>() {});
        } catch(IOException e) {
            throw new java.io.UncheckedIOException(e);
        }
    }

    Timing timing(int id) {
        int[] beats=TIMINGS.get(name().toLowerCase(Locale.ROOT))[id>=23 && id<=26 ? id-22 : 0];
        return new Timing(beats[0],beats[1],beats[2]);
    }

    private final int arms;
    private final SoundEvent[] sounds = new SoundEvent[5];
    private final Identifier[] crests = new Identifier[2];
    private static final Identifier HEX=mask("hex"), ORBIT=mask("orbit"),
            TILE=mask("tile"), GLINT=mask("glint"), SPLINTER=mask("splinter");

    private static Identifier mask(String path) { return Identifier.parse("steel_heritage:"+path); }

    CastSignature(int arms) {
        this.arms = arms;
        String prefix = "steel_heritage:cast." + name().toLowerCase(Locale.ROOT);
        String[] tiers = {"_cast","_major","_crown","_major_alt","_crown_alt"};
        for (int i=0;i<2;i++)crests[i]=mask("crest_"+name().toLowerCase(Locale.ROOT)+"_"+i);
        for (int i=0; i<tiers.length; i++)
            sounds[i] = SoundEvent.createVariableRangeEvent(Identifier.parse(prefix + tiers[i]));
    }

    SoundEvent cue(int tier, int id) { return sounds[tier>0 && id%2==0 ? tier+2 : tier]; }
    Identifier crest(int id) { return crests[id%2==0 ? 1 : 0]; }
    Identifier rim(int id) {
        boolean angular=switch(this) {
            case Fighter, Paladin, Mining, Enchanting, Assassin -> true;
            default -> false;
        };
        return angular != (id%2==0) ? HEX : ORBIT;
    }
    Identifier fragment() {
        return switch(this) {
            case Fighter, Mining, Enchanting -> TILE;
            case Archer, Assassin, Paladin, Druid -> SPLINTER;
            default -> GLINT;
        };
    }

    interface Trail {
        void emit(Vec3 position, boolean highlight);
    }

    void draw(Vec3 origin, int id, int tier, int age, int duration, Timing timing, Trail trail) {
        int last = Math.min(duration-1, timing.finish());
        if (age > last) return;
        int hit = Math.min(timing.hit(),last);
        int strands = arms + tier;
        double phase = id * .618;
        double direction = id%2==0 ? 1 : -1;
        double scale = 1 + .42*tier;
        for (int j=0; j<strands; j++) {
            double base = phase + j*2*Math.PI/strands;
            for (int k=0; k<4; k++) {
                double t = (age-hit-k*.27)/Math.max(1,last-hit);
                if (t<0 && age>=hit) continue;
                double u = Math.max(0,t);
                double travel = 1-(1-u)*(1-u);
                double arc = Math.sin(Math.PI*u);
                double r = .84 + (age<hit ? (hit-age+k*.25)*Math.min(.4,2.2/Math.max(1,hit)) : travel*2);
                double y = .12;
                double a = base;
                switch (this) {
                    case Archer -> { r += travel; y += 1.4*arc; }
                    case Fighter -> y += .52*Math.abs(Math.sin(u*Math.PI*2))*(1-u);
                    case Mage -> { a += direction*3.7*u; y += u*2.6; }
                    case Assassin -> { a -= direction*2*travel; r -= 1.6*u*u; y += arc*.8; }
                    case Cleric -> { r -= 1.4*travel; y += 3*u*u; }
                    case Paladin -> { y += 2.1*arc; a += .095*Math.sin(u*22+j); }
                    case Druid -> { a += direction*2.4*u; r += .38*Math.sin(6*u); y += u*(1.5+j%2); }
                    case Bard -> { a += direction*1.6*u; y += .68*(1+Math.sin(8*u+base)); }
                    case Mining -> { r += .55*travel; y += (.45+j%3*.47)*arc; }
                    case Survival -> { a += direction*4*travel; y += 1.45*u; }
                    case Enchanting -> { a -= direction*3.14*u; y += .4+arc*(1+j%2); r -= travel; }
                }
                trail.emit(origin.add(scale*r*Math.sin(a),scale*y,scale*r*Math.cos(a)), k==0 && age>=hit);
            }
        }
    }
}
