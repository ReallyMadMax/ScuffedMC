package steel.heritage.mixin;

import net.minecraft.client.renderer.entity.state.LivingEntityRenderState;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.Unique;
import steel.heritage.FamiliarBar;

@Mixin(LivingEntityRenderState.class)
abstract class FamiliarBarState implements FamiliarBar.Carrier {
    @Unique private FamiliarBar ancestryHealth;
    @Override public void ancestrySetBar(FamiliarBar bar){ancestryHealth=bar;}
    @Override public FamiliarBar ancestryBar(){return ancestryHealth;}
}
