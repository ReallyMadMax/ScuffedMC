package steel.heritage;

import com.google.gson.Gson;
import com.google.gson.JsonParseException;
import net.minecraft.core.component.DataComponents;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.resources.Identifier;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.Items;
import net.minecraft.world.item.component.CustomModelData;
import net.minecraft.world.item.component.ItemContainerContents;
import java.util.List;
import java.util.ArrayList;
import java.util.Map;
import java.util.LinkedHashMap;
import java.util.Collections;

/** Render-only interpretation of the server's spell. Never mutate the synced stack. */
public record WandAppearance(WandMaterial material,int crystal,List<WandSocket.Slot> slots,List<GemFinish> finishes) {
    private static final Gson JSON=new Gson();
    private record Spell(WandMaterial wood,String[] elements,int[] element_slots,String[] runes,String[] tiers){}
    private static final WandMaterial[] MATERIALS=WandMaterial.values();

    // Item rendering runs every frame. Bound the cache even for large creative inventories.
    // Spell JSON only contains the sum of the ranks. Two different rune
    // arrangements can share that sum and the same footprint.
    private record Key(String raw,ItemContainerContents contents,int seed){}
    private static final Map<Key,WandAppearance> CACHE=Collections.synchronizedMap(
        new LinkedHashMap<>(64,.75f,true){
            @Override protected boolean removeEldestEntry(Map.Entry<Key,WandAppearance> e){
                return size()>128;
            }
        });

    public static WandAppearance read(ItemStack stack){
        if(!stack.is(Items.STICK))return null;
        var data=stack.get(DataComponents.CUSTOM_DATA);
        if(data==null)return null;
        var tag=data.copyTag();
        String raw=tag.getStringOr("ancestry_wand_v1","");
        if(raw.isEmpty() || raw.length()>1024)return null;
        return CACHE.computeIfAbsent(new Key(raw,stack.get(DataComponents.CONTAINER),tag.getIntOr("ancestry_gem_seed_v1",raw.hashCode())),WandAppearance::decode);
    }

    private static WandAppearance decode(Key key){
        try {
            var bound=JSON.fromJson(key.raw,Spell.class);
            if(bound==null || bound.elements==null || bound.elements.length>3)return null;
            var colors=new GemPalette();
            var finishes=new ArrayList<GemFinish>();
            var inputs=key.contents==null?null:key.contents.nonEmptyItems().iterator();
            for(int i=0;i<bound.elements.length;i++){
                if(bound.elements[i]==null)return null;
                int weight=bound.element_slots!=null && i<bound.element_slots.length?bound.element_slots[i]:1;
                var tone=WandEffects.Tone.valueOf(bound.elements[i]);
                colors.add(tone.color,weight);
                while(inputs!=null && inputs.hasNext()){
                    var item=inputs.next().create();
                    if(BindingGate.tone(item)==null)continue;
                    finishes.add(GemFinish.of(tone,item,i,bound.elements.length,key.seed));
                    break;
                }
            }
            var sockets=new ArrayList<WandSocket>();
            var upgraded=new java.util.BitSet();
            if(bound.runes!=null)for(int i=0;i<bound.runes.length;i++){
                String name=bound.runes[i];
                if(sockets.size()==8)break;
                if(name==null)continue;
                try {
                    var socket=WandSocket.valueOf(name);
                    if(bound.tiers!=null && i<bound.tiers.length && !"Common".equals(bound.tiers[i]))
                        upgraded.set(sockets.size());
                    sockets.add(socket);
                }
                catch(IllegalArgumentException unknown){/* Keep the wand for newer server modifiers. */}
            }
            return new WandAppearance(bound.wood==null?WandMaterial.Oak:bound.wood,colors.color(),WandSocket.layout(sockets,upgraded),List.copyOf(finishes));
        }catch(JsonParseException | IllegalArgumentException badData){
            return null;
        }
    }

    static WandMaterial ingredient(ItemStack stack){
        if(stack.isEmpty())return null;
        String id=BuiltInRegistries.ITEM.getKey(stack.getItem()).getPath();
        if(id.endsWith("_planks")){
            for(var material:MATERIALS)if(id.equals(material.id+"_planks"))return material;
        }
        if(stack.is(Items.PAPER)){
            var data=stack.get(DataComponents.CUSTOM_DATA);
            if(data!=null){
                String sigil=data.copyTag().getStringOr("ancestry_sigil_v1","");
                if(sigil.contains("\"Wood\""))
                    for(var material:MATERIALS)if(sigil.contains("\""+material.name()+"\""))return material;
            }
        }
        return null;
    }

    public static ItemStack forRendering(ItemStack stack){
        var look=read(stack);
        if(look==null)return stack;
        int bright=net.minecraft.util.ARGB.average(look.crystal,0xffffff)&0xffffff;
        var model=stack.copy();
        var star=GemFinish.divine(look.finishes);
        model.set(DataComponents.ITEM_MODEL,Identifier.parse("steel_heritage:wand/"+look.material.id+(Staff.is(stack) && look.material.staffIndex()>=0?"_staff":"")+(GemFinish.paired(look.finishes)?"_pair_unique":GemFinish.familiar(look.finishes)!=null?"_unique":star==null?"":"_divine")));
        var colors=new ArrayList<Integer>(5);
        colors.add(look.crystal);
        long ms=net.minecraft.util.Util.getMillis();
        colors.add(star==null?bright:star.fire(ms)&0xffffff);
        for(var cut:look.finishes)colors.add(cut.color(look.crystal,ms));
        model.set(DataComponents.CUSTOM_MODEL_DATA,new CustomModelData(List.of(),List.of(),List.of(),colors));
        // Full-item enchantment foil would wash out the elemental facets and grain.
        model.set(DataComponents.ENCHANTMENT_GLINT_OVERRIDE,false);
        return model;
    }
}
