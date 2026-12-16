package steel.heritage;

import com.google.gson.Gson;
import com.google.gson.JsonParseException;
import java.util.List;
import net.minecraft.world.item.Items;
import net.minecraft.ChatFormatting;
import net.minecraft.client.gui.GuiGraphicsExtractor;
import net.minecraft.core.component.DataComponents;
import net.minecraft.network.chat.Component;
import net.minecraft.world.inventory.CraftingMenu;
import net.minecraft.world.item.ItemStack;

/** The result carries the server's resolved stats, in occupied recipe order. */
final class WandLinks {
    private static final Gson JSON=new Gson();
    private record Link(int source,int target,String from,String to,String stat,String before,String after){}
    private static final Link[] NONE=new Link[0];
    private ItemStack previous=ItemStack.EMPTY;
    private Link[] rows=NONE;
    private List<Component> tooltip;

    private void refresh(ItemStack result){
        if(ItemStack.isSameItemSameComponents(previous,result))return;
        previous=result.copy();
        rows=NONE;
        var data=result.get(DataComponents.CUSTOM_DATA);
        if(data==null)return;
        String raw=data.copyTag().getStringOr("ancestry_links_v1","");
        if(raw.isEmpty() || raw.length()>2048)return;
        try {
            var parsed=JSON.fromJson(raw,Link[].class);
            if(parsed!=null && parsed.length<=8)rows=parsed;
        } catch(JsonParseException ignored) {}
    }

    List<Component> tooltip(){return tooltip;}

    void draw(GuiGraphicsExtractor g,CraftingMenu menu,SocketLayout sockets,int mx,int my){
        tooltip=null;
        refresh(menu.getSlot(0).getItem());
        if(rows.length==0 && menu.getSlot(0).hasItem())return;
        int[] ids=new int[8];
        int count=0;
        for(int id=1;id<=9;id++)if(id!=5 && menu.getSlot(id).hasItem()){
            var item=menu.getSlot(id).getItem();
            if(BindingGate.tone(item)==null && WandAppearance.ingredient(item)==null)ids[count++]=id;
        }
        int modifiers=count,lastElement=-1;
        for(int id=1;id<=9;id++)if(id!=5 && BindingGate.tone(menu.getSlot(id).getItem())!=null){
            var n=sockets.node(id);
            if(n!=null)lastElement=count;
            ids[count++]=id;
        }
        for(int k=0;k<(rows.length==0?modifiers:rows.length);k++){
            Link row;
            if(rows.length==0){
                int target=k+1<modifiers?k+1:lastElement;
                if(target<0)continue;
                String source=booster(menu.getSlot(ids[k]).getItem());
                if(source==null)continue;
                row=new Link(k,target,source,menu.getSlot(ids[target]).getItem().getHoverName().getString(),"","","");
            } else row=rows[k];
            if(row==null || row.from==null || row.to==null || row.stat==null || row.before==null || row.after==null)continue;
            int i=row.source,j=row.target;
            if(i<0 || i>=count || j<0 || j==i || j>=count || i>=modifiers)continue;
            var a=sockets.node(ids[i]);
            var b=sockets.node(ids[j]);
            if(a==null || b==null || sockets.moving(ids[i]) || sockets.moving(ids[j]))continue;
            boolean left=a.x()<WandScreen.CENTER;
            boolean across=left!=(b.x()<WandScreen.CENTER);
            int x=across?a.x()+(left?1:-1)*(a.width()/2+11)
                :left?Math.min(a.left(),b.left())-10:Math.max(a.left()+a.width(),b.left()+b.width())+10;
            int y=across?a.y():(a.y()+b.y())/2;
            boolean hover=Math.abs(x-mx)<=8 && Math.abs(y-my)<=8;
            boolean active=!row.stat.isEmpty() && !row.before.equals(row.after);
            int color=hover?0xffffefad:rows.length==0?0xffccb2ee:active?0xff79ffe4:0xffd59c9e;
            if(!across){
                int ax=left?a.left():a.left()+a.width();
                int bx=left?b.left():b.left()+b.width();
                g.fill(Math.min(ax,x),a.y(),Math.max(ax,x)+1,a.y()+1,color);
                g.fill(x,Math.min(a.y(),b.y()),x+1,Math.max(a.y(),b.y())+1,color);
                g.fill(Math.min(bx,x),b.y(),Math.max(bx,x)+1,b.y()+1,color);
            }else{
                int edge=left?a.left()+a.width():a.left();
                g.fill(Math.min(x,edge),y,Math.max(x,edge)+1,y+1,color);
            }
            arrow(g,x,y,across,across?(left?1:-1):Integer.signum(b.y()-a.y()),color);
            if(!hover)continue;
            g.outline(b.left()-1,b.top()-1,b.width()+2,b.height()+2,color);
            Component title=Component.literal(row.from+" → "+row.to).withStyle(ChatFormatting.GOLD);
            if(rows.length==0){
                tooltip=List.of(title,Component.literal("Complete the recipe to see stats").withStyle(ChatFormatting.GRAY));
            }else if(!active){
                tooltip=List.of(title,Component.literal("No applicable bonus").withStyle(ChatFormatting.RED));
            }else{
                Component delta=Component.empty()
                    .append(Component.literal(row.before).withStyle(ChatFormatting.GRAY,ChatFormatting.STRIKETHROUGH))
                    .append(Component.literal(" → "+row.after).withStyle(ChatFormatting.GREEN));
                Component stat=Component.literal(row.stat).withStyle(ChatFormatting.AQUA);
                tooltip=row.from.equals("Size")
                    ?List.of(title,stat,delta,Component.literal("Also boosts all compatible areas in any slot.").withStyle(ChatFormatting.GRAY))
                    :List.of(title,stat,delta);
            }
        }
    }

    private static void arrow(GuiGraphicsExtractor g,int x,int y,boolean horizontal,int direction,int color){
        for(int i=-7;i<=7;i++){
            int w=7-Math.abs(i);
            g.fill(x-w,y+i,x+w+1,y+i+1,0xff231630);
            if(w>0)g.fill(x-w+1,y+i,x+w,y+i+1,0xff492e60);
        }
        if(horizontal)g.fill(x-3,y-1,x+4,y+2,color);
        else g.fill(x-1,y-4,x+2,y+3,color);
        for(int i=0;i<4;i++){
            int d=(3-i)*direction;
            if(horizontal)g.fill(x+d-1,y-i,x+d+1,y+i+1,color);
            else g.fill(x-i,y+d,x+i+1,y+d+2,color);
        }
    }

    private static String booster(ItemStack stack){
        if(stack.is(Items.ARROW))return "Reach";
        if(stack.is(Items.DIAMOND))return "Power";
        if(stack.is(Items.GUNPOWDER))return "Size";
        if(stack.is(Items.LAPIS_LAZULI))return "Lasting";
        var data=stack.get(DataComponents.CUSTOM_DATA);
        if(data==null)return null;
        String sigil=data.copyTag().getStringOr("ancestry_sigil_v1","");
        for(String kind:List.of("Power","Reach","Size","Lasting"))
            if(sigil.contains("\""+kind+"\""))return kind;
        return null;
    }
}
