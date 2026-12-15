package steel.heritage;

import mezz.jei.api.IModPlugin;
import mezz.jei.api.registration.ISubtypeRegistration;
import net.minecraft.core.component.DataComponents;
import net.minecraft.resources.Identifier;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.Items;

/** Creative tabs supply JEI's stacks. Mana spent and cooldown never change their identity. */
public final class WandJei implements IModPlugin {
    @Override public Identifier getPluginUid(){return Identifier.parse("steel_heritage:wandcraft");}
    @Override public void registerItemSubtypes(ISubtypeRegistration registration){
        for(var item:java.util.List.of(Items.PAPER,Items.STICK,Items.GOLD_INGOT))
            registration.registerSubtypeInterpreter(item,(stack,context)->key(stack));
    }

    static String key(ItemStack stack){
        var data=stack.get(DataComponents.CUSTOM_DATA);
        if(data==null)return null;
        var tag=data.copyTag();
        if(tag.contains("ancestry_wand_v1"))return tag.getStringOr("ancestry_wand_v1","");
        if(tag.contains("ancestry_sigil_v1"))return tag.getStringOr("ancestry_sigil_v1","");
        if(tag.contains("ancestry_element_v1"))return tag.getStringOr("ancestry_element_v1","")
                +"/"+tag.getStringOr("ancestry_element_rank_v1","Common");
        return null;
    }
}
