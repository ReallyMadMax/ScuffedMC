package steel.heritage.mixin;

import net.minecraft.client.MouseHandler;
import net.minecraft.world.entity.player.Inventory;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Redirect;
import steel.heritage.Staff;

@Mixin(MouseHandler.class)
abstract class StaffScrollMixin {
    @Redirect(method="onScroll",at=@At(value="INVOKE",target="Lnet/minecraft/world/entity/player/Inventory;setSelectedSlot(I)V"))
    private void ancestryScroll(Inventory bag,int next){
        int owner=Staff.anchor(bag,next);
        // Crossing the second half going forward consumes no extra wheel step.
        if(owner!=next && owner==bag.getSelectedSlot())owner=(next+1)%Inventory.getSelectionSize();
        bag.setSelectedSlot(owner);
    }
}
