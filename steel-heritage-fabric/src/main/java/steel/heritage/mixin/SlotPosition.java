package steel.heritage.mixin;

import net.minecraft.world.inventory.Slot;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.Mutable;
import org.spongepowered.asm.mixin.gen.Accessor;

/** Only adjust presentation coordinates while the same crafting menu is on screen. */
@Mixin(Slot.class)
public interface SlotPosition {
    @Mutable @Accessor("x") void ancestryX(int x);
    @Mutable @Accessor("y") void ancestryY(int y);
}
