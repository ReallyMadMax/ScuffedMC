package steel.heritage.mixin;

import com.mojang.blaze3d.vertex.PoseStack;
import net.minecraft.client.renderer.SubmitNodeCollector;
import net.minecraft.client.renderer.entity.LivingEntityRenderer;
import net.minecraft.client.renderer.entity.state.LivingEntityRenderState;
import net.minecraft.client.renderer.state.level.CameraRenderState;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;
import steel.heritage.FamiliarState;
import steel.heritage.FamiliarBar;
import net.minecraft.world.entity.LivingEntity;

@Mixin(LivingEntityRenderer.class)
abstract class FamiliarSubmit {
    @Inject(method="extractRenderState(Lnet/minecraft/world/entity/LivingEntity;Lnet/minecraft/client/renderer/entity/state/LivingEntityRenderState;F)V",at=@At("TAIL"))
    private void ancestryVitals(LivingEntity entity,LivingEntityRenderState state,float tick,CallbackInfo callback){
        ((FamiliarBar.Carrier)state).ancestrySetBar(FamiliarBar.read(entity,state));
    }

    @Inject(method="submit(Lnet/minecraft/client/renderer/entity/state/LivingEntityRenderState;Lcom/mojang/blaze3d/vertex/PoseStack;Lnet/minecraft/client/renderer/SubmitNodeCollector;Lnet/minecraft/client/renderer/state/level/CameraRenderState;)V",at=@At("HEAD"),cancellable=true)
    private void ancestrySubmit(LivingEntityRenderState state,PoseStack pose,SubmitNodeCollector collector,
                                CameraRenderState camera,CallbackInfo callback){
        var bar=((FamiliarBar.Carrier)state).ancestryBar();
        if(bar!=null)bar.submit(state,pose,collector,camera);
        if(state instanceof FamiliarState familiar && familiar.submitFamiliar(pose,collector))callback.cancel();
    }
}
