package steel.heritage.mixin;

import net.minecraft.world.entity.player.Inventory;
import net.minecraft.world.inventory.Slot;
import net.minecraft.world.item.ItemStack;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.*;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfoReturnable;
import steel.heritage.ElementRune;

@Mixin(Slot.class)
abstract class RuneSlotMixin {
    @Inject(method="mayPlace",at=@At("HEAD"),cancellable=true)
    private void ancestryFits(ItemStack item,CallbackInfoReturnable<Boolean> result){
        Slot slot=(Slot)(Object)this;
        if(slot.container instanceof Inventory bag && !ElementRune.fits(bag,slot.getContainerSlot(),item))
            result.setReturnValue(false);
    }
}
