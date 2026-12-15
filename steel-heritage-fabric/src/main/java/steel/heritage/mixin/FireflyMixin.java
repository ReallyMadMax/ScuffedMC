package steel.heritage.mixin;

import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.lighting.BlockLightEngine;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfoReturnable;
import steel.heritage.Fireflies;

@Mixin(BlockLightEngine.class)
abstract class FireflyMixin {
    @Inject(method = "getEmission", at = @At("RETURN"), cancellable = true)
    private void ancestryLight(long pos, BlockState state, CallbackInfoReturnable<Integer> callback) {
        int light = Fireflies.emission(this, pos);
        if (light > callback.getReturnValueI()) callback.setReturnValue(light);
    }
}
