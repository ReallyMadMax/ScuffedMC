package steel.heritage.mixin;

import net.minecraft.client.renderer.entity.player.AvatarRenderer;
import net.minecraft.client.renderer.entity.state.AvatarRenderState;
import net.minecraft.network.chat.Component;
import net.minecraft.world.entity.Avatar;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;
import steel.heritage.HeritageClient;

@Mixin(AvatarRenderer.class)
abstract class NameTagMixin {
    @Inject(method = "extractRenderState(Lnet/minecraft/world/entity/Avatar;Lnet/minecraft/client/renderer/entity/state/AvatarRenderState;F)V",
            at = @At("TAIL"))
    private void heritageLabel(Avatar entity, AvatarRenderState state, float tick, CallbackInfo callback) {
        if (state.nameTag == null) return;
        Component label = HeritageClient.label(entity.getUUID());
        if (label == null) return;
        state.scoreText = state.scoreText == null ? label : label.copy().append(" · ").append(state.scoreText);
    }
}
