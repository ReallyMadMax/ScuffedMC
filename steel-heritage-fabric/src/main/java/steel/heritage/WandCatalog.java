package steel.heritage;

import java.io.*;
import java.util.*;
import net.fabricmc.fabric.api.creativetab.v1.FabricCreativeModeTab;
import net.minecraft.core.HolderLookup;
import net.minecraft.core.Registry;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.nbt.NbtIo;
import net.minecraft.nbt.NbtOps;
import net.minecraft.network.chat.Component;
import net.minecraft.resources.Identifier;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.Items;

/** The server exports full recipe outputs, including the editable ingredient slots. */
final class WandCatalog {
    private static final List<List<CompoundTag>> GROUPS=read();
    private static List<List<CompoundTag>> read(){
        var groups=new ArrayList<List<CompoundTag>>();
        try(var in=new DataInputStream(new BufferedInputStream(Objects.requireNonNull(
            WandCatalog.class.getResourceAsStream("/assets/steel_heritage/wandcraft.nbt"))))){
            for(int g=0;g<3;g++){
                int size=in.readInt();
                var entries=new ArrayList<CompoundTag>(size);
                for(int i=0;i<size;i++) entries.add(NbtIo.read(in));
                groups.add(List.copyOf(entries));
            }
            return List.copyOf(groups);
        }catch(IOException ex){throw new UncheckedIOException(ex);}
    }

    static List<ItemStack> items(int group,HolderLookup.Provider registries){
        var ops=registries.createSerializationContext(NbtOps.INSTANCE);
        return GROUPS.get(group).stream().map(tag->ItemStack.CODEC.parse(ops,tag).getOrThrow()).toList();
    }

    static void register(){
        tab(0,"wands","Ancestry • Wands and Staffs",Items.BLAZE_ROD);
        tab(1,"elements","Ancestry • Elements and Woods",Items.AMETHYST_SHARD);
        tab(2,"modifiers","Ancestry • Spell Modifiers",Items.HEART_OF_THE_SEA);
    }

    private static void tab(int group,String id,String title,net.minecraft.world.item.Item icon){
        Registry.register(BuiltInRegistries.CREATIVE_MODE_TAB,Identifier.parse("steel_heritage:"+id),
            FabricCreativeModeTab.builder().title(Component.literal(title)).icon(icon::getDefaultInstance)
                .displayItems((params,out)->{
                    if (group == 0) out.accept(WandBench.BLOCK);
                    items(group,params.holders()).forEach(out::accept);
                }).build());
    }
}
