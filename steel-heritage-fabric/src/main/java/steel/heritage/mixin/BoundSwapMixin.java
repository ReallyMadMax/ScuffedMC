package steel.heritage.mixin;

import net.minecraft.client.gui.screens.inventory.AbstractContainerScreen;
import net.minecraft.client.gui.screens.inventory.CreativeModeInventoryScreen;
import net.minecraft.world.entity.player.Inventory;
import net.minecraft.world.inventory.ContainerInput;
import net.minecraft.world.inventory.Slot;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;
import net.minecraft.client.Minecraft;
import steel.heritage.ElementRune;

// Swapping a hovered item into the hotbar or offhand bypasses Slot.mayPlace, including
// when the creative catalog copies an item directly into the inventory.
@Mixin({AbstractContainerScreen.class, CreativeModeInventoryScreen.class})
abstract class BoundSwapMixin {
    @Inject(method="slotClicked(Lnet/minecraft/world/inventory/Slot;IILnet/minecraft/world/inventory/ContainerInput;)V",
            at=@At("HEAD"),cancellable=true)
    private void ancestryCheckSwap(Slot slot,int index,int button,ContainerInput input,CallbackInfo ci){
        if(input!=ContainerInput.SWAP || slot==null)return;
        if(!Inventory.isHotbarSlot(button) && button!=Inventory.SLOT_OFFHAND)return;
        var player=Minecraft.getInstance().player;
        // In creative mode the two changes are sent separately. A rejected
        // destination cannot undo a source removal that already went out.
        if(player!=null && !ElementRune.fits(player.getInventory(),button,slot.getItem()))ci.cancel();
    }
}
