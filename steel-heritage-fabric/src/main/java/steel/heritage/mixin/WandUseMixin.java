package steel.heritage.mixin;

import net.minecraft.client.multiplayer.MultiPlayerGameMode;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.InteractionResult;
import net.minecraft.world.entity.player.Player;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfoReturnable;
import steel.heritage.HeritageClient;

@Mixin(MultiPlayerGameMode.class)
abstract class WandUseMixin {
    // Let blocks and entities handle use first. Sync the selected slot before casting.
    @Inject(method="useItem",at=@At(value="INVOKE",
        target="Lnet/minecraft/client/multiplayer/MultiPlayerGameMode;ensureHasSentCarriedItem()V",
        shift=At.Shift.AFTER),cancellable=true)
    private void ancestryUse(Player player, InteractionHand hand, CallbackInfoReturnable<InteractionResult> result) {
        if(hand==InteractionHand.MAIN_HAND && HeritageClient.useWand(player.getMainHandItem()))
            result.setReturnValue(InteractionResult.SUCCESS);
    }
}
