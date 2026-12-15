package steel.heritage.mixin;

import net.minecraft.client.Minecraft;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.Items;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfoReturnable;
import steel.heritage.HeritageClient;

@Mixin(Player.class)
abstract class FloodMixin {
    // Match the server's virtual arrow so an empty quiver can start drawing a bow.
    @Inject(method="getProjectile", at=@At("RETURN"), cancellable=true)
    private void ancestryFlood(ItemStack weapon, CallbackInfoReturnable<ItemStack> callback) {
        if ((Object)this == Minecraft.getInstance().player && weapon.is(Items.BOW)
                && callback.getReturnValue().isEmpty() && HeritageClient.flooding()) {
            callback.setReturnValue(new ItemStack(Items.ARROW));
        }
    }
}
