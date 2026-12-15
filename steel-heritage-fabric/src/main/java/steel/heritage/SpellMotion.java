package steel.heritage;

import java.util.Arrays;
import java.util.Set;

/** Endpoint parameters come from Steel's resolved recipe. Flight segments stay compact. */
record SpellMotion(float radius, float power, float speed, float lasting, float strength, Set<String> runes) {
    // Resample client visuals only. Round up the backing particle lifetime so
    // the final fractional frame still renders at the intended duration.
    static final double VISUAL_DURATION=1.25;
    static int visualTicks(int ticks){return (int)Math.ceil(ticks*VISUAL_DURATION);}
    static SpellMotion read(String[] fields) {
        float r=number(fields[9],.25f,20f);
        if(fields.length==10||fields.length==12)return new SpellMotion(r,1,1.25f,1,1,Set.of());
        String[] modifiers=fields[14].split(",");
        if(modifiers.length>4)throw new IllegalArgumentException("modifier count");
        return new SpellMotion(r,number(fields[10],.1f,16),number(fields[11],.1f,256),
                number(fields[12],1,2400)/20,number(fields[13],.05f,8),
                fields[14].equals("-")?Set.of():Set.copyOf(Arrays.asList(modifiers)));
    }
    private static float number(String field,float low,float high) {
        float x=Float.parseFloat(field);
        if(!Float.isFinite(x))throw new IllegalArgumentException("nonfinite cue");
        return Math.clamp(x,low,high);
    }
    boolean has(String rune) {return runes.contains(rune);}
    float force() {
        return Math.clamp((float)Math.sqrt(power*strength)*(has("Surge")?1.2f:1),.5f,2.2f);
    }
    float size() {
        // Size changes the full hit area even when a secondary burst deals less damage.
        if(has("Size"))return radius;
        // Keep the existing central flourish for other spells.
        return (radius<=5?radius:5+(radius-5)*.32f)*Math.min(1,(float)Math.sqrt(strength));
    }
    int life(int base) {
        return Math.clamp(Math.round(base*(1+.38f*(float)Math.log(lasting))*(strength<.5?.76f:1)),9,64);
    }
}
