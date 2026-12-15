package steel.heritage.mixin;

import java.util.List;
import net.minecraft.client.gui.Font;
import net.minecraft.client.gui.GuiGraphicsExtractor;
import net.minecraft.client.gui.screens.inventory.tooltip.ClientTooltipComponent;
import net.minecraft.client.gui.screens.inventory.tooltip.ClientTooltipPositioner;
import net.minecraft.resources.Identifier;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.gen.Invoker;

@Mixin(GuiGraphicsExtractor.class)
public interface DeferredTooltip {
    @Invoker("setTooltipForNextFrameInternal")
    void ancestryTooltip(Font font,List<ClientTooltipComponent> lines,int x,int y,
                         ClientTooltipPositioner position,Identifier style,boolean replace);
}
