package steel.heritage.mixin;

import net.minecraft.world.inventory.Slot;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.gen.Accessor;

/** Creative wrappers store menu ids, while their targets store inventory indices. */
@Mixin(targets="net.minecraft.client.gui.screens.inventory.CreativeModeInventoryScreen$SlotWrapper")
public interface CreativeSlotTarget {
    @Accessor("target") Slot ancestryTarget();
}
