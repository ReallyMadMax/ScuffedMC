package steelheadless.mixin;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.*;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;
@Mixin(targets="steel.heritage.WandEffects",remap=false)
abstract class ProbeMixin {
 @Inject(method="receive",at=@At("RETURN"))
 private static void trace(String[] f,CallbackInfo ci){
  if(!f[1].equals("trail"))System.out.println("CUE "+System.currentTimeMillis()+" "+String.join(" ",f));
 }
}
@Mixin(net.minecraft.client.multiplayer.ClientPacketListener.class)
abstract class SoundProbe {
 @Inject(method="handleLevelEvent",at=@At("RETURN"))
 private void level(net.minecraft.network.protocol.game.ClientboundLevelEventPacket p,CallbackInfo ci){if(p.getType()==2014)System.out.println("BROKEN "+System.currentTimeMillis()+" "+p.getPos());}
 @Inject(method="handleSoundEvent",at=@At("RETURN"))
 private void trace(net.minecraft.network.protocol.game.ClientboundSoundPacket packet,CallbackInfo ci){
  System.out.println("SFX "+System.currentTimeMillis()+" "+packet.getSound().value()+" "+packet.getPitch()+" "+packet.getVolume());
 }
}
@Mixin(targets="steel.heritage.AbilitySound",remap=false)
abstract class LocalProbe {
 @Inject(method="play",at=@At("HEAD"))
 private static void trace(net.minecraft.world.phys.Vec3 pos,int tier,net.minecraft.sounds.SoundEvent event,net.minecraft.sounds.SoundSource src,float gain,float pitch,CallbackInfo ci){
  System.out.println("LOCAL "+System.currentTimeMillis()+" "+event.location()+" "+pos);
 }
}
