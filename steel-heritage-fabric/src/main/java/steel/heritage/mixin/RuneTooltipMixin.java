package steel.heritage.mixin;

import java.util.ArrayList;
import java.util.List;
import net.minecraft.network.chat.Component;
import net.minecraft.world.item.ItemStack;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.*;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfoReturnable;
import steel.heritage.ElementRune;
import steel.heritage.WandAppearance;
import net.minecraft.core.component.DataComponents;
import net.minecraft.core.component.DataComponentType;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.TooltipFlag;
import net.minecraft.world.item.component.TooltipDisplay;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;
import java.util.function.Consumer;

@Mixin(ItemStack.class)
abstract class RuneTooltipMixin {
    // Replace only vanilla's truncated container summary. Keep the name,
    // server lore, advanced tooltips and non-wand containers untouched.
    @Inject(method="addToTooltip(Lnet/minecraft/core/component/DataComponentType;Lnet/minecraft/world/item/Item$TooltipContext;Lnet/minecraft/world/item/component/TooltipDisplay;Ljava/util/function/Consumer;Lnet/minecraft/world/item/TooltipFlag;)V",
        at=@At("HEAD"),cancellable=true)
    private void ancestryElementGrades(DataComponentType<?> type,Item.TooltipContext context,
            TooltipDisplay display,Consumer<Component> lines,TooltipFlag flag,CallbackInfo ci){
        if(type!=DataComponents.CONTAINER || !display.shows(type))return;
        var look=WandAppearance.read((ItemStack)(Object)this);
        if(look==null || look.finishes().isEmpty())return;
        for(var cut:look.finishes())lines.accept(cut.label());
        ci.cancel();
    }

    @Inject(method="getTooltipLines",at=@At("RETURN"),cancellable=true)
    private void ancestryRuneTitle(Item.TooltipContext context,net.minecraft.world.entity.player.Player player,
            TooltipFlag flag,CallbackInfoReturnable<List<Component>> result){
        var lines=result.getReturnValue();
        if(lines.isEmpty())return;
        var rune=ElementRune.read((ItemStack)(Object)this);
        var fx=steel.heritage.RarityFx.read((ItemStack)(Object)this);
        var modifier=steel.heritage.ModifierHelp.tooltip((ItemStack)(Object)this);
        if(rune==null && fx==null && modifier==null)return;
        var updated=new ArrayList<>(lines);
        if(modifier!=null)modifier.describe(updated,flag.isAdvanced());
        if(rune!=null)rune.styleTooltip(updated);else if(fx!=null)fx.tooltip(updated);
        result.setReturnValue(updated);
    }
}
