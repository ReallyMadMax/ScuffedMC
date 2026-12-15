package steel.heritage;

import net.minecraft.client.Minecraft;
import net.minecraft.client.resources.sounds.SimpleSoundInstance;
import net.minecraft.client.resources.sounds.Sound;
import net.minecraft.client.resources.sounds.SoundInstance;
import net.minecraft.client.sounds.SoundManager;
import net.minecraft.client.sounds.WeighedSoundEvents;
import net.minecraft.sounds.SoundEvent;
import net.minecraft.sounds.SoundSource;
import net.minecraft.world.phys.Vec3;

/** Give vanilla accents the same linear rolloff as the original mono cast audio. */
final class AbilitySound extends SimpleSoundInstance {
    private final int range;

    private AbilitySound(SoundEvent event, SoundSource category, Vec3 pos, int range, float gain, float pitch) {
        super(event,category,Math.min(1f,gain),pitch,SoundInstance.createUnseededRandom(),pos.x,pos.y,pos.z);
        this.range=range;
    }

    static AbilitySound loop(Vec3 pos, SoundEvent event, float gain) {
        var sound=new AbilitySound(event,SoundSource.PLAYERS,pos,48,gain,1);
        sound.looping=true;
        Minecraft.getInstance().getSoundManager().play(sound);
        return sound;
    }

    static void play(Vec3 pos, int tier, SoundEvent event, SoundSource category, float gain, float pitch) {
        var mc=Minecraft.getInstance();
        int range=24+12*tier;
        if(mc.gameRenderer.mainCamera().position().distanceToSqr(pos)<range*range)
            mc.getSoundManager().play(new AbilitySound(event,category,pos,range,gain,pitch));
    }

    @Override public WeighedSoundEvents getOrResolve(SoundManager manager) {
        var resolved=super.getOrResolve(manager);
        if(resolved!=null && sound!=null && sound.getAttenuationDistance()!=range) {
            sound=new Sound(sound.getLocation(),sound.getVolume(),sound.getPitch(),sound.getWeight(),
                    sound.getType(),sound.shouldStream(),sound.shouldPreload(),range);
        }
        return resolved;
    }
}
