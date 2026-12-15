package steel.heritage.mixin;

import net.minecraft.client.renderer.item.ItemStackRenderState;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.gen.Accessor;

@Mixin(ItemStackRenderState.class)
public interface WandLayers {
    @Accessor("layers") ItemStackRenderState.LayerRenderState[] ancestryLayers();
    @Accessor("activeLayerCount") int ancestryLayerCount();
}
