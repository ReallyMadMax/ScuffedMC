package steel.heritage.mixin;

import net.minecraft.client.DeltaTracker;
import net.minecraft.client.gui.GuiGraphicsExtractor;
import net.minecraft.client.gui.Hud;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.item.ItemStack;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.Unique;
import org.spongepowered.asm.mixin.injection.*;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;
import steel.heritage.ElementRune;
import steel.heritage.Staff;

@Mixin(Hud.class)
abstract class RuneHudMixin {
    @Unique
    private static int ancestryPitch(Player player,ItemStack item){
        var bag=player.getInventory();
        for(int i=0;i<9;i++)if(bag.getItem(i)==item)return ElementRune.fits(bag,i,item)?20:0;
        return 0;
    }

    @Inject(method="extractSlot",at=@At("HEAD"),cancellable=true)
    private void ancestryHotbar(GuiGraphicsExtractor g,int x,int y,DeltaTracker time,Player player,ItemStack item,int seed,CallbackInfo ci){
        if(Staff.is(item)){
            Staff.draw(g,item,x,y,ancestryPitch(player,item),player.getInventory().getSelectedItem()==item);
            ci.cancel();
            return;
        }
        var rune=ElementRune.read(item);
        if(rune==null)return;
        rune.draw(g,x,y,ancestryPitch(player,item));
        ci.cancel();
    }
}
