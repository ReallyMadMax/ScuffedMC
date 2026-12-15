package steel.heritage.mixin;

import net.minecraft.client.renderer.entity.BeeRenderer;
import net.minecraft.client.renderer.entity.state.BeeRenderState;
import net.minecraft.world.entity.animal.bee.Bee;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfoReturnable;
import steel.heritage.FamiliarState;

@Mixin(BeeRenderer.class)
abstract class FamiliarExtract {
    @Inject(method="createRenderState()Lnet/minecraft/client/renderer/entity/state/BeeRenderState;",at=@At("HEAD"),cancellable=true)
    private void ancestryState(CallbackInfoReturnable<BeeRenderState> callback){
        callback.setReturnValue(new FamiliarState());
    }

    @Inject(method="extractRenderState(Lnet/minecraft/world/entity/animal/bee/Bee;Lnet/minecraft/client/renderer/entity/state/BeeRenderState;F)V",at=@At("TAIL"))
    private void ancestryExtract(Bee entity,BeeRenderState state,float tick,CallbackInfo callback){
        if(state instanceof FamiliarState familiar)familiar.extract(entity,tick);
    }
}
