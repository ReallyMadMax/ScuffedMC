package steel.heritage;

import net.minecraft.client.gui.GuiGraphicsExtractor;
import net.minecraft.client.renderer.RenderPipelines;
import net.minecraft.core.component.DataComponents;
import net.minecraft.resources.Identifier;
import net.minecraft.util.Util;
import net.minecraft.world.entity.player.Inventory;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.Items;

/** The cell on the right is only a hit target. No duplicate stack is stored. */
public final class Staff {
    static final Identifier BODIES=Identifier.parse("steel_heritage:textures/gui/wand_staffs.png");
    private Staff(){}

    public static boolean isBound(ItemStack stack){
        if(!stack.is(Items.STICK))return false;
        var data=stack.get(DataComponents.CUSTOM_DATA);
        return data!=null && data.copyTag().contains("ancestry_wand_v1");
    }

    public static boolean is(ItemStack stack){
        if(!stack.is(Items.STICK))return false;
        var data=stack.get(DataComponents.CUSTOM_DATA);
        if(data==null)return false;
        var tag=data.copyTag();
        return tag.getBooleanOr("ancestry_staff_v1",false) && tag.contains("ancestry_wand_v1");
    }

    public static int anchor(Inventory bag,int index){
        return index>0 && index<36 && index%9!=0 && bag.getItem(index).isEmpty()
            && is(bag.getItem(index-1))?index-1:index;
    }

    public static void normalize(Inventory bag){
        int selected=bag.getSelectedSlot(),owner=anchor(bag,selected);
        if(owner!=selected)bag.setSelectedSlot(owner);
    }

    public static void draw(GuiGraphicsExtractor g,ItemStack item,int x,int y,int pitch,boolean selected){
        var look=WandAppearance.read(item);
        if(look==null || look.material().staffIndex()<0)return;
        int width=16+pitch;
        if(pitch>0){
            g.fill(x-1,y-1,x+width+1,y+17,0xff241e30);
            g.outline(x-1,y-1,width+2,18,0xff886746);
            if(selected){
                g.outline(x-3,y-3,width+6,22,0xfffff5d0);
                g.outline(x-2,y-2,width+4,20,0xffd6ad65);
            }
        }
        var fx=RarityFx.read(item);
        if(fx!=null)fx.behind(g,x,y,width);
        int frame=WandMotion.frame(Util.getMillis());
        g.pose().pushMatrix();
        g.pose().translate(x+width*.5f,y+8);
        g.pose().rotate(1.29f);
        float scale=width/236f;
        g.pose().scale(scale,scale);
        if(GemFinish.paired(look.finishes()))
            g.blit(RenderPipelines.GUI_TEXTURED,GemFinish.openHandle(look.material(),true),-36,-120,0,0,72,248,144,496,144,496);
        else g.blit(RenderPipelines.GUI_TEXTURED,BODIES,-36,-120,look.material().staffIndex()*144,0,72,248,144,496,720,496);
        g.pose().translate(0,-120);
        g.pose().scale(.5f,.5f);
        var kind=GemFinish.familiar(look.finishes());
        var star=GemFinish.divine(look.finishes());
        long ms=Util.getMillis();
        GemFinish.crown(g,kind,look.finishes(),frame,0,look.crystal(),ms);
        if(kind==null && star==null)for(var cut:look.finishes())cut.facets(g,-32,frame,look.crystal(),ms,GemFinish.starCount(look.finishes()));
        g.pose().popMatrix();
        if(fx!=null)fx.front(g,x,y,width);
    }
}
