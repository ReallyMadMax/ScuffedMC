package steel.heritage.mixin;

import net.minecraft.client.gui.GuiGraphicsExtractor;
import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.level.Level;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.*;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;
import steel.heritage.RarityFx;

/** One shared drawing path for slots, carried stacks, hotbar and miniature tooltip icons. */
@Mixin(GuiGraphicsExtractor.class)
abstract class RarityItemMixin {
    private static final String DRAW="item(Lnet/minecraft/world/entity/LivingEntity;Lnet/minecraft/world/level/Level;Lnet/minecraft/world/item/ItemStack;III)V";
    @Inject(method=DRAW,at=@At("HEAD"))
    private void ancestryBehind(LivingEntity owner,Level level,ItemStack stack,int x,int y,int seed,CallbackInfo ci){
        var fx=RarityFx.read(stack);
        if(fx!=null)fx.behind((GuiGraphicsExtractor)(Object)this,x,y,16);
    }
    @Inject(method=DRAW,at=@At("RETURN"))
    private void ancestryInFront(LivingEntity owner,Level level,ItemStack stack,int x,int y,int seed,CallbackInfo ci){
        var fx=RarityFx.read(stack);
        if(fx!=null)fx.front((GuiGraphicsExtractor)(Object)this,x,y,16);
    }
}
