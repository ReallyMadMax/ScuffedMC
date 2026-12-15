package steel.heritage.mixin;

import net.minecraft.client.gui.GuiGraphicsExtractor;
import net.minecraft.client.gui.screens.inventory.AbstractContainerScreen;
import net.minecraft.world.entity.player.Inventory;
import net.minecraft.world.inventory.AbstractContainerMenu;
import net.minecraft.world.inventory.Slot;
import net.minecraft.world.item.ItemStack;
import org.spongepowered.asm.mixin.*;
import org.spongepowered.asm.mixin.injection.*;
import org.spongepowered.asm.mixin.injection.callback.*;
import steel.heritage.ElementRune;
import steel.heritage.Staff;
import steel.heritage.WandTooltip;

@Mixin(AbstractContainerScreen.class)
abstract class RuneInventoryMixin {
    @Shadow @Final protected AbstractContainerMenu menu;

    @Shadow protected Slot hoveredSlot;
    @Shadow protected abstract java.util.List<net.minecraft.network.chat.Component> getTooltipFromContainerItem(ItemStack item);

    @Inject(method="extractTooltip",at=@At("HEAD"),cancellable=true)
    private void ancestryWandInfo(GuiGraphicsExtractor g,int mx,int my,CallbackInfo ci){
        if(hoveredSlot==null || !menu.getCarried().isEmpty())return;
        var item=hoveredSlot.getItem();
        if(item.is(net.minecraft.world.item.Items.STICK) && item.has(net.minecraft.core.component.DataComponents.CONTAINER)
                && WandTooltip.show(g,item,getTooltipFromContainerItem(item),mx,my))ci.cancel();
    }

    // Creative's inventory tab wraps slots using menu ids 36..44 for the hotbar.
    @Unique private int ancestryBagIndex(Slot slot){
        return (slot instanceof CreativeSlotTarget wrapper?wrapper.ancestryTarget():slot).getContainerSlot();
    }

    @Unique private int ancestryPitch(Slot slot){
        // Keep both icons reachable if a save already has a conflicting stack.
        return slot.container instanceof Inventory bag
                && ElementRune.fits(bag,ancestryBagIndex(slot),slot.getItem())?18:0;
    }

    @Inject(method="extractSlot",at=@At("HEAD"),cancellable=true)
    private void ancestryRune(GuiGraphicsExtractor g,Slot slot,int mx,int my,CallbackInfo ci){
        if(Staff.is(slot.getItem())){
            Staff.draw(g,slot.getItem(),slot.x,slot.y,ancestryPitch(slot),false);
            ci.cancel();
            return;
        }
        var rune=ElementRune.read(slot.getItem());
        if(rune==null)return;
        rune.draw(g,slot.x,slot.y,ancestryPitch(slot));
        ci.cancel();
    }

    @Inject(method="extractFloatingItem",at=@At("HEAD"),cancellable=true)
    private void ancestryCarried(GuiGraphicsExtractor g,ItemStack stack,int x,int y,String count,CallbackInfo ci){
        if(Staff.is(stack)){
            Staff.draw(g,stack,x,y,18,false);
            ci.cancel();
            return;
        }
        var rune=ElementRune.read(stack);
        if(rune==null)return;
        rune.draw(g,x,y,0);
        ci.cancel();
    }

    @Inject(method="getHoveredSlot",at=@At("RETURN"),cancellable=true)
    private void ancestryAnchor(double x,double y,CallbackInfoReturnable<Slot> result){
        if((Object)this instanceof steel.heritage.WandScreen wand){
            Slot wide=wand.staffAt(x,y);
            if(wide!=null){result.setReturnValue(wide);return;}
            Slot socket=wand.socketAt(x,y);
            if(socket!=null){result.setReturnValue(socket);return;}
        }
        Slot hovered=result.getReturnValue();
        if(hovered==null || !(hovered.container instanceof Inventory bag) || hovered.hasItem())return;
        // Only an empty hand may pick up a wide item through a secondary cell.
        // Redirecting a carried stack would replace the anchor instead.
        if(!menu.getCarried().isEmpty())return;
        int origin=ElementRune.anchor(bag,ancestryBagIndex(hovered));
        if(origin==ancestryBagIndex(hovered))return;
        for(Slot slot:menu.slots)if(slot.container==bag && ancestryBagIndex(slot)==origin && slot.isActive()){
            result.setReturnValue(slot);
            return;
        }
    }
}
