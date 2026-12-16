package steel.heritage;

import java.util.ArrayList;
import java.util.List;
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.Font;
import net.minecraft.client.gui.GuiGraphicsExtractor;
import net.minecraft.client.gui.screens.inventory.tooltip.ClientTooltipComponent;
import net.minecraft.client.gui.screens.inventory.tooltip.DefaultTooltipPositioner;
import net.minecraft.core.component.DataComponents;
import net.minecraft.network.chat.Component;
import net.minecraft.world.item.ItemStack;
import steel.heritage.mixin.DeferredTooltip;

/** The server still supplies every bonus and cost. Only arrange the display. */
public final class WandTooltip implements ClientTooltipComponent {
    private final List<Component> cells=new ArrayList<>();
    private final List<ItemStack> icons=new ArrayList<>();
    private final List<Component> notes=new ArrayList<>();
    private final Component title,capacity,rarity;
    private final int width,used;
    private final float scale;

    public static boolean show(GuiGraphicsExtractor g,ItemStack item,List<Component> lines,int x,int y){
        var look=WandAppearance.read(item);
        if(look==null || !item.has(DataComponents.CONTAINER) || lines.isEmpty())return false;
        var font=Minecraft.getInstance().font;
        var count=lines.stream().filter(line->line.getString().matches("[0-8]/8 wand slots")).findFirst();
        if(count.isEmpty())return false;
        var tip=new WandTooltip(item,look,lines,count.get(),font,g.guiWidth(),g.guiHeight());
        ((DeferredTooltip)(Object)g).ancestryTooltip(font,List.of(tip),x,y,DefaultTooltipPositioner.INSTANCE,
            item.get(DataComponents.TOOLTIP_STYLE),false);
        return true;
    }

    private WandTooltip(ItemStack item,WandAppearance look,List<Component> lines,Component slots,Font font,int screenW,int screenH){
        var fx=RarityFx.read(item);
        rarity=fx==null?null:fx.header();
        int first=rarity!=null && lines.getFirst().equals(rarity)?1:0;
        title=lines.get(first).copy().withStyle(style->style.withBold(true).withItalic(false));
        capacity=Component.literal(slots.getString()).withColor(0x92eaff);
        used=slots.getString().charAt(0)-'0';
        if(!look.finishes().isEmpty())notes.add(Component.literal("Right-click or V to cast · Crouch to self-cast").withColor(0x92e8e2));
        int i=0;
        for(var input:item.get(DataComponents.CONTAINER).nonEmptyItems()){
            var stack=input.create();
            icons.add(stack);
            if(BindingGate.tone(stack)!=null && i<look.finishes().size()){
                cells.add(look.finishes().get(i++).label());
                continue;
            }
            cells.add(stack.getHoverName().copy().withStyle(s->s.withItalic(false).withColor(0xdbd4eb)));
        }
        for(int j=first+1;j<lines.size();j++){
            var line=lines.get(j);
            if(line==slots || cells.contains(line))continue;
            String text=line.getString();
            if(text.contains(" damage · ") || text.contains("s recovery · "))
                notes.add(Component.literal(text).withColor(0xd2b7ff));
            else if(text.contains(" mana · "))notes.add(Component.literal(text).withColor(0x84eaff));
            else notes.add(line);
        }
        int widest=0;
        for(var cell:cells)widest=Math.max(widest,font.width(cell));
        int w=Math.max(font.width(title),Math.max(200,widest*2+42));
        for(var note:notes)w=Math.max(w,font.width(note));
        width=w+4;
        scale=Math.min(1f,Math.min((screenW-24f)/width,(screenH-16f)/height()));
    }

    private int height(){return (rarity==null?38:49)+((cells.size()+1)/2)*12+notes.size()*10;}
    @Override public int getWidth(Font f){return (int)Math.ceil(width*scale);}
    @Override public int getHeight(Font f){return (int)Math.ceil(height()*scale);}
    @Override public void extractText(GuiGraphicsExtractor g,Font f,int x,int y){
        g.pose().pushMatrix();
        g.pose().translate(x,y);
        g.pose().scale(scale,scale);
        x=0;
        y=0;
        if(rarity!=null){g.text(f,rarity,x+(width-f.width(rarity))/2,y,0xffffffff);y+=11;}
        g.text(f,title,x+(width-f.width(title))/2,y,0xffffffff);
        y+=12;
        g.fill(x,y,x+width,y+1,0xff654b80);
        y+=4;
        int rows=(cells.size()+1)/2;
        for(int i=0;i<cells.size();i++){
            int left=x+3+(i%2)*(width/2+5);
            int top=y+12*(i/2);
            var stack=icons.get(i);
            g.pose().pushMatrix();
            g.pose().translate(left,top-1);
            g.pose().scale(.625f,.625f);
            var rune=ElementRune.read(stack);
            if(rune==null)g.item(stack,0,0);
            else rune.draw(g,0,0,0);
            g.pose().popMatrix();
            g.text(f,cells.get(i),left+13,top,0xffffffff);
        }
        g.fill(x+width/2,y,x+width/2+1,y+12*rows-3,0xff503967);
        y+=12*rows+2;
        int left=x+(width-f.width(capacity)-71)/2;
        for(int i=0;i<8;i++)g.fill(left+i*8,y+1,left+i*8+6,y+7,i<used?0xff73dcea:0xff4a395e);
        g.text(f,capacity,left+71,y,0xffffffff);
        g.fill(x,y+11,x+width,y+12,0xff654b80);
        y+=16;
        for(var note:notes){
            g.text(f,note,x+2,y,0xffffffff);
            y+=10;
        }
        g.pose().popMatrix();
    }
}
