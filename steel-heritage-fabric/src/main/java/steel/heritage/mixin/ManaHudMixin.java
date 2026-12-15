package steel.heritage.mixin;

import net.minecraft.client.DeltaTracker;
import net.minecraft.client.gui.GuiGraphicsExtractor;
import net.minecraft.client.gui.Hud;
import net.minecraft.client.gui.contextualbar.ContextualBar;
import org.spongepowered.asm.mixin.injection.Redirect;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;
import steel.heritage.ManaHud;

@Mixin(Hud.class)
abstract class ManaHudMixin {
    @Inject(method="extractHotbarAndDecorations",at=@At("HEAD"))
    private void ancestryPrepareMana(GuiGraphicsExtractor g,DeltaTracker time,CallbackInfo ci){
        ManaHud.prepare();
    }

    @Inject(method="extractHotbarAndDecorations",at=@At("RETURN"))
    private void ancestryMana(GuiGraphicsExtractor g,DeltaTracker time,CallbackInfo ci){
        ManaHud.drawCooldowns(g);
    }

    @Redirect(method="extractHotbarAndDecorations",at=@At(value="INVOKE",
        target="Lnet/minecraft/client/gui/contextualbar/ContextualBar;extractBackground(Lnet/minecraft/client/gui/GuiGraphicsExtractor;Lnet/minecraft/client/DeltaTracker;)V"))
    private void ancestryBar(ContextualBar bar,GuiGraphicsExtractor g,DeltaTracker time){
        if(ManaHud.active())ManaHud.drawBar(g,bar);
        else bar.extractBackground(g,time);
    }

    @Redirect(method="extractHotbarAndDecorations",at=@At(value="INVOKE",
        target="Lnet/minecraft/client/gui/contextualbar/ContextualBar;extractRenderState(Lnet/minecraft/client/gui/GuiGraphicsExtractor;Lnet/minecraft/client/DeltaTracker;)V"))
    private void ancestryBarDetails(ContextualBar bar,GuiGraphicsExtractor g,DeltaTracker time){
        if(!ManaHud.active())bar.extractRenderState(g,time);
    }
}
