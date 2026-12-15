package steel.heritage.mixin;

import net.minecraft.client.gui.components.Button;
import net.minecraft.client.gui.screens.inventory.AbstractContainerScreen;
import net.minecraft.client.gui.screens.inventory.CraftingScreen;
import net.minecraft.network.chat.Component;
import net.minecraft.world.entity.player.Inventory;
import net.minecraft.world.inventory.CraftingMenu;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;
import steel.heritage.HeritageClient;
import steel.heritage.WandScreen;

@Mixin(CraftingScreen.class)
abstract class BenchMixin extends AbstractContainerScreen<CraftingMenu> {
    protected BenchMixin(CraftingMenu menu, Inventory inventory, Component title) {
        super(menu,inventory,title);
    }

    @Inject(method="init", at=@At("TAIL"))
    private void ancestryBench(CallbackInfo ci) {
        if (!HeritageClient.hasCharacter() && !title.equals(Component.translatable("block.steel_heritage.wand_crafting_bench"))) return;
        addRenderableWidget(Button.builder(Component.literal("✦ Wandcraft").withColor(0xEAB9FF), b -> {
            if (minecraft.player != null && menu.getCarried().isEmpty())
                minecraft.gui.setScreen(new WandScreen(menu,minecraft.player.getInventory()));
        }).bounds((width-92)/2,Math.max(0,topPos-21),92,18).build());
    }
}
