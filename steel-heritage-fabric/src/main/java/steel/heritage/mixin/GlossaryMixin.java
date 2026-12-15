package steel.heritage.mixin;

import net.minecraft.client.gui.GuiGraphicsExtractor;
import net.minecraft.client.gui.screens.inventory.AbstractContainerScreen;
import net.minecraft.client.gui.screens.inventory.MerchantScreen;
import net.minecraft.network.chat.Component;
import net.minecraft.tags.EnchantmentTags;
import net.minecraft.world.entity.player.Inventory;
import net.minecraft.world.inventory.MerchantMenu;
import net.minecraft.world.item.enchantment.EnchantmentHelper;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.Shadow;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;
import steel.heritage.HeritageClient;

@Mixin(MerchantScreen.class)
abstract class GlossaryMixin extends AbstractContainerScreen<MerchantMenu> {
    @Shadow private int scrollOff;
    @Shadow private int shopItem;

    protected GlossaryMixin(MerchantMenu menu, Inventory inventory, Component title) {
        super(menu, inventory, title, 276, 166);
    }

    @Inject(method = "extractContents", at = @At("TAIL"))
    private void ancestryWarnings(GuiGraphicsExtractor g, int mouseX, int mouseY, float delta, CallbackInfo ci) {
        if (!HeritageClient.glossaryEquipped()) return;
        var offers = menu.getOffers();
        int x = (width - imageWidth) / 2, y = (height - imageHeight) / 2;
        int first = offers.size() > 7 ? scrollOff : 0;
        int focus = mouseX >= x+5 && mouseX < x+93 && mouseY >= y+17 && mouseY < y+157
            ? first + (mouseY-y-17)/20 : shopItem;
        for (int i=first; i<Math.min(first+7,offers.size()); i++) {
            var result = offers.get(i).getResult();
            int top = y+17+(i-first)*20;
            int line=0;
            for (var enchantment : EnchantmentHelper.getEnchantmentsForCrafting(result).keySet()) {
                if (!enchantment.is(EnchantmentTags.CURSE)) continue;
                if (line == 0) {
                    g.fill(x+89,top+2,x+92,top+18,0xffa41736);
                    g.text(font, "!", x+65,top+6,0xffff3856);
                }
                if (i == focus) {
                    var name = enchantment.value().description();
                    int left = (width-font.width(name))/2;
                    int baseline = y>=26 ? y-13-line*11 : y+imageHeight+3+line*11;
                    g.fill(left-4,baseline-2,width-left+4,baseline+10,0xff3c0d22);
                    g.text(font,name,left,baseline,0xffff919e);
                }
                line++;
            }
        }
    }
}
