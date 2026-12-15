package steel.heritage.mixin;

import net.minecraft.client.Minecraft;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfoReturnable;
import steel.heritage.HeritageClient;

@Mixin(Minecraft.class)
abstract class FootworkMixin {
    // Only the MISS branch resets the local attack timer here.
    @Inject(method = "startAttack", at = @At(value = "INVOKE",
        target = "Lnet/minecraft/client/player/LocalPlayer;resetAttackStrengthTicker()V"))
    private void ancestryMiss(CallbackInfoReturnable<Boolean> callback) {
        HeritageClient.missedAttack();
    }
}
