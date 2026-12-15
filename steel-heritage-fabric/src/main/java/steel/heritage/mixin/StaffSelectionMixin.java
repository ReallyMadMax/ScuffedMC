package steel.heritage.mixin;

import net.minecraft.world.entity.player.Inventory;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.ModifyVariable;
import steel.heritage.Staff;

@Mixin(Inventory.class)
abstract class StaffSelectionMixin {
    @ModifyVariable(method="setSelectedSlot",at=@At("HEAD"),argsOnly=true)
    private int ancestrySelectStaff(int index){
        return index<Inventory.getSelectionSize()?Staff.anchor((Inventory)(Object)this,index):index;
    }
}
