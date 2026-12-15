package steel.heritage;

import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.GuiGraphicsExtractor;
import net.minecraft.client.gui.contextualbar.ContextualBar;
import net.minecraft.core.component.DataComponents;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.Items;

/** The item is authoritative. Only extrapolate whole regen ticks between server updates. */
public final class ManaHud {
    private static long now,session;
    private static int regen,wandCap,staffCap;
    private static Gauge held;
    private static final Gauge[] bar=new Gauge[9];

    private record Gauge(int value,int max,int cost,int cooldown,boolean staff){}
    private ManaHud(){}

    static void sync(String[] args){
        long id=Long.parseLong(args[1]),tick=Long.parseLong(args[2]);
        int rate=Integer.parseInt(args[3]),wand=Integer.parseInt(args[4]),staff=Integer.parseInt(args[5]);
        if(rate<=0 || wand<=0 || staff<=0)return;
        session=id;
        now=tick;
        regen=rate;
        wandCap=wand;
        staffCap=staff;
    }

    static void clear(){regen=0;held=null;}
    static void tick(){now++;}

    // Bindings made before the numeric cost tag already have the resolved cost in their lore.
    private static int oldCost(ItemStack stack){
        var lore=stack.get(DataComponents.LORE);
        if(lore!=null)for(var line:lore.lines()){
            String text=line.getString();
            int end=text.indexOf(" mana · ");
            if(end>0 && end<=3 && text.substring(0,end).chars().allMatch(Character::isDigit))
                return Integer.parseInt(text.substring(0,end));
        }
        return 0;
    }

    private static Gauge read(ItemStack stack){
        if(!stack.is(Items.STICK))return null;
        var data=stack.get(DataComponents.CUSTOM_DATA);
        if(data==null)return null;
        var tag=data.copyTag();
        if(!tag.contains("ancestry_wand_v1"))return null;
        boolean staff=tag.getBooleanOr("ancestry_staff_v1",false);
        int max=Math.max(1,tag.getIntOr("ancestry_mana_max",staff?staffCap:wandCap));
        int rate=Math.max(1,tag.getIntOr("ancestry_mana_rate",20/regen));
        int cost=tag.getIntOr("ancestry_mana_cost",0);
        if(cost==0)cost=oldCost(stack);
        int value=max,cooldown=0;
        if(tag.contains("ancestry_mana_session") && tag.getLongOr("ancestry_mana_session",0)==session){
            long elapsed=Math.max(0,now-tag.getLongOr("ancestry_mana_tick",now));
            int fraction=Math.clamp(tag.getIntOr("ancestry_mana_fraction",0),0,19);
            long gained=(Math.min(elapsed,20L*max)*rate+fraction)/20;
            value=Math.clamp(tag.getIntOr("ancestry_mana_left",max)+gained,0,max);
            cooldown=Math.clamp(tag.getLongOr("ancestry_mana_ready",0)-now,0,Integer.MAX_VALUE);
        }
        return new Gauge(value,max,Math.clamp(cost,0,max),cooldown,staff);
    }

    public static void prepare(){
        var player=Minecraft.getInstance().player;
        held=null;
        if(player==null || player.isSpectator() || regen==0)return;
        var bag=player.getInventory();
        for(int i=0;i<bar.length;i++)bar[i]=read(bag.getItem(i));
        held=bar[bag.getSelectedSlot()];
    }

    public static boolean active(){return held!=null;}

    public static void drawCooldowns(GuiGraphicsExtractor g){
        var client=Minecraft.getInstance();
        if(regen==0 || client.player==null || client.player.isSpectator())return;
        int mid=g.guiWidth()/2, bottom=g.guiHeight();
        g.nextStratum();
        for(int i=0;i<bar.length;i++){
            var gauge=bar[i];
            if(gauge==null || gauge.cooldown<=0)continue;
            int tenths=(gauge.cooldown+1)/2;
            String seconds=tenths/10+"."+tenths%10;
            int x=mid-80+20*i+(gauge.staff?10:0);
            int half=(client.font.width(seconds)+1)/2;
            g.fill(x-half-1,bottom-17,x+half+1,bottom-6,0xda071125);
            g.text(client.font,seconds,x-half,bottom-15,0xffffffff,true);
        }
    }

    // Use the exact XP bounds. Vanilla draws the green level text after this pass.
    public static void drawBar(GuiGraphicsExtractor g,ContextualBar track){
        var window=Minecraft.getInstance().getWindow();
        int left=track.left(window),top=track.top(window);
        int width=ContextualBar.WIDTH-2,x=left+1;
        int filled=Math.round((float)width*held.value/held.max);
        int after=Math.round((float)width*Math.max(0,held.value-held.cost)/held.max);
        g.fill(left,top,left+ContextualBar.WIDTH,top+ContextualBar.HEIGHT,0xff061022);
        g.fill(x,top+1,x+width,top+4,0xff142746);
        if(after>0){
            g.fill(x,top+1,x+after,top+4,0xff154ac8);
            g.fill(x,top+1,x+after,top+3,0xff287dfa);
        }
        if(filled>after){
            g.fill(x+after,top+1,x+filled,top+4,0xff117ad9);
            g.fill(x+after,top+1,x+filled,top+3,0xff4acbff);
        }
        // When short, show the gap up to the minimum needed instead of a negative balance.
        int marker=after;
        boolean shortfall=held.value<held.cost;
        if(shortfall){
            marker=Math.round((float)width*held.cost/held.max);
            g.fill(x+filled,top+1,x+marker,top+4,0xff433c77);
        }
        for(int i=1;i<10;i++){
            int tick=x+i*width/10;
            g.fill(tick,top+1,tick+1,top+4,0x60031640);
        }
        if(held.cost>0){
            int tick=x+Math.min(marker,width-1);
            g.fill(tick,top,tick+1,top+5,shortfall?0xffff879e:0xffdeffff);
        }
    }
}
