package steel.heritage.mixin;

import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.screens.MenuScreens;
import net.minecraft.network.chat.Component;
import net.minecraft.network.chat.contents.TranslatableContents;
import net.minecraft.world.inventory.CraftingMenu;
import net.minecraft.world.inventory.MenuType;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;
import steel.heritage.WandScreen;

/** Open the dedicated binding screen for the Ancestry bench. */
@Mixin(MenuScreens.class)
abstract class WandBenchMenuMixin {
    @Inject(method = "create", at = @At("HEAD"), cancellable = true)
    private static void openWandBench(MenuType<?> type, Minecraft client, int id,
                                      Component title, CallbackInfo ci) {
        if (type != MenuType.CRAFTING || !(title.getContents() instanceof TranslatableContents text)
                || !text.getKey().equals("block.steel_heritage.wand_crafting_bench")) return;
        var inventory = client.player.getInventory();
        var menu = new CraftingMenu(id, inventory);
        client.player.containerMenu = menu;
        client.gui.setScreen(new WandScreen(menu, inventory));
        ci.cancel();
    }
}
