package steel.heritage.mixin;

import net.minecraft.core.BlockPos;
import net.minecraft.util.LightCoordsUtil;
import net.minecraft.world.level.BlockAndLightGetter;
import net.minecraft.world.level.block.state.BlockState;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfoReturnable;
import steel.heritage.DarkFields;

@Mixin(LightCoordsUtil.class)
abstract class DarkFieldMixin {
    @Inject(method="getLightCoords(Lnet/minecraft/util/LightCoordsUtil$BrightnessGetter;Lnet/minecraft/world/level/BlockAndLightGetter;Lnet/minecraft/world/level/block/state/BlockState;Lnet/minecraft/core/BlockPos;)I",
            at=@At("RETURN"),cancellable=true)
    private static void ancestryDarkness(LightCoordsUtil.BrightnessGetter getter, BlockAndLightGetter level,
                                         BlockState state, BlockPos pos, CallbackInfoReturnable<Integer> cir){
        int light=cir.getReturnValueI();
        int shaded=DarkFields.shade(level,pos,light);
        if(shaded!=light)cir.setReturnValue(shaded);
    }
}
