package steel.heritage;

import java.util.EnumSet;
import java.util.HashMap;
import java.util.Locale;
import java.util.Map;
import net.minecraft.resources.Identifier;
import net.minecraft.sounds.SoundEvent;
import net.minecraft.sounds.SoundSource;
import net.minecraft.world.phys.Vec3;
import steel.heritage.WandEffects.Tone;

/** Minecraft picks a sample from each event. Share volume across fused elements. */
final class WandSound {
    private static final Map<String,SoundEvent> events=new HashMap<>();

    private static SoundEvent event(String key){
        return events.computeIfAbsent(key,k->SoundEvent.createVariableRangeEvent(
                Identifier.parse("steel_heritage:wand."+k)));
    }

    static AbilitySound fieldBed(Vec3 at){
        return AbilitySound.loop(at,event("field.bed"),.115f);
    }

    static void pulse(Vec3 at){
        play(at,"field.pulse",.25f,1);
    }

    static void release(Vec3 at){
        play(at,"field.release",.26f,1);
    }

    // One second of ambience per server pulse. These spells have no client expiry packet.
    static void beat(Vec3 at){
        play(at,"field.beat",.23f,1);
    }

    private static void play(Vec3 at,String key,float gain,float pitch){
        AbilitySound.play(at,2,event(key),SoundSource.PLAYERS,gain,pitch);
    }

    private static void elements(Vec3 at,Tone[] tones,String stage,float gain,float pitch){
        var layers=EnumSet.noneOf(Tone.class);
        java.util.Collections.addAll(layers,tones);
        float level=gain/(float)Math.sqrt(layers.size());
        for(var tone:layers)play(at,stage+tone.name().toLowerCase(Locale.ROOT),level,pitch);
    }

    static void launch(Vec3 at,Tone[] tones,SpellMotion spell){
        elements(at,tones,"launch.",spell.has("Channel")?.16f:spell.has("Excavation")?.38f:.57f,Math.clamp(.9f+.09f*spell.speed(),.85f,1.35f));
    }

    static void trigger(Vec3 at,String event){
        play(at,"accent."+event,.41f,1);
    }

    static void impact(Vec3 at,Tone[] tones,SpellMotion spell,ElementFusion fusion){
        float pitch=(fusion==null?1:fusion.pitch())*Math.clamp(1.12f-.048f*spell.radius(),.72f,1.08f);
        float gain=fusion==null?.83f*Math.min(1,spell.force()):fusion.gain();
        // Keep the actual block material audible underneath the spell.
        if(spell.has("Excavation"))gain*=.18f;
        elements(at,tones,"impact.",gain,pitch);
        // Play at most one accent. Excavation's server cue depends on actual block breaks.
        String accent=accent(spell);
        if(accent!=null)play(at,"accent."+accent,.46f*gain,pitch);
    }

    private static String accent(SpellMotion s){
        if(s.has("Excavation"))return null;
        if(s.has("Familiar")||s.has("Swarm")||s.has("Resurrection")||s.has("Totem"))return "summon";
        if(s.has("Ward")||s.has("Sanctuary")||s.has("Fortification"))return "ward";
        if(s.has("Mend")||s.has("Cleanse")||s.has("Bloom")||s.has("Purification"))return "mend";
        if(s.has("Wall")||s.has("Dome")||s.has("Bridge")||s.has("Pillar")||s.has("Staircase")||s.has("Platform"))return "build";
        if(s.has("Stasis")||s.has("Cage"))return "trap";
        if(s.has("Surge")||s.has("Overdrive"))return "surge";
        return s.has("Power")?"power":null;
    }
}
