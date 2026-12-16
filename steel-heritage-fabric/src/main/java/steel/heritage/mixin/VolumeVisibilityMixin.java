package steel.heritage.mixin;

import com.llamalad7.mixinextras.injector.ModifyExpressionValue;
import com.llamalad7.mixinextras.sugar.Local;
import net.minecraft.client.particle.QuadParticleGroup;
import net.minecraft.client.particle.SingleQuadParticle;
import net.minecraft.client.renderer.culling.Frustum;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import steel.heritage.WandVolume;

@Mixin(QuadParticleGroup.class)
abstract class VolumeVisibilityMixin {
    // The caster can be behind the spectator while the beam crosses their view.
    @ModifyExpressionValue(method="extractRenderState",at=@At(value="INVOKE",
        target="Lnet/minecraft/client/renderer/culling/Frustum;pointInFrustum(DDD)Z"))
    private boolean ancestryVisible(boolean visible, @Local(argsOnly=true) Frustum frustum,
                                    @Local SingleQuadParticle particle){
        return visible || particle instanceof WandVolume && frustum.isVisible(particle.getBoundingBox());
    }
}
