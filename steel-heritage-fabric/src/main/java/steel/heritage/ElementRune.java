package steel.heritage;

import com.google.gson.Gson;
import net.minecraft.client.Minecraft;
import net.minecraft.network.chat.Component;
import net.minecraft.util.Util;
import net.minecraft.client.gui.GuiGraphicsExtractor;
import net.minecraft.client.renderer.RenderPipelines;
import net.minecraft.core.component.DataComponents;
import net.minecraft.resources.Identifier;
import net.minecraft.world.entity.player.Inventory;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.Items;
import java.io.*;
import java.util.*;
import java.nio.charset.StandardCharsets;

/** A single synced paper stack owns the entire footprint in the player's grid. */
public record ElementRune(int x,int y,int w,int h,int columns,int rows) {
    private static final Identifier TEXTURE=Identifier.parse("steel_heritage:textures/gui/element_runes.png");
    private static final Identifier MOTION=Identifier.parse("steel_heritage:textures/gui/element_runes_motion.png");
    // Same row order as PackRunes, colors from the element rune recipe.
    enum Rank {
        COMMON(0xffffff,0), UNCOMMON(0x55ff55,0), RARE(0x5fa5ff,0), EPIC(0xc67bff,0),
        LEGENDARY(0xffaa00,0), MYTHIC(0xff5e99,2100), DIVINE(0x55ffff,2700), UNIQUE(0xffe19b,5140);
        final int color,period;
        Rank(int color,int period){this.color=color;this.period=period;}
    }
    private static final Rank[] RANKS=Rank.values();
    private static final int CELL=96;

    Rank rank(){return RANKS[y/CELL];}

    private static Component rainbowGlyphs(float hue){
        var glyphs=Component.empty();
        for(int i=0;i<3;i++){
            int rgb=java.awt.Color.HSBtoRGB(hue+i/6f,.69f,1f)&0xffffff;
            glyphs.append(Component.literal("A").withStyle(s->s.withColor(rgb).withObfuscated(true)));
        }
        return glyphs;
    }

    private Component rarityHeader(){
        var rank=rank();
        String text=rank==Rank.MYTHIC ? "-= MYTHIC =-" : rank.name();
        var header=Component.literal(text).withStyle(s->s.withBold(true).withColor(rank.color));
        if(rank==Rank.DIVINE){
            double phase=(Util.getMillis()%1600L)*Math.TAU/1600;
            int gray=(int)Math.round(127.5*(1-Math.cos(phase)));
            var star=Component.literal("*").withStyle(s->s.withBold(true).withColor(gray*0x010101));
            return Component.empty().append(star).append(" ").append(header).append(" ").append(star);
        }
        if(rank!=Rank.UNIQUE)return header;
        float hue=(Util.getMillis()%3200L)/3200f;
        return Component.empty().append(rainbowGlyphs(hue)).append(" ").append(header)
            .append(" ").append(rainbowGlyphs(hue+.5f));
    }

    public void styleTooltip(List<Component> lines){
        var rank=rank();
        var header=rarityHeader();
        String name=lines.getFirst().getString();
        // Only strip the server-generated rank prefix. Keep custom names intact.
        String prefix=rank.name()+" · ";
        if(name.regionMatches(true,0,prefix,0,prefix.length()))name=name.substring(prefix.length());
        var label=Component.literal(name).withColor(rank.color);
        if(rank==Rank.COMMON){lines.set(0,label);return;}
        var font=Minecraft.getInstance().font;
        int difference=font.width(header)-font.width(label);
        int spaces=Math.round(Math.abs(difference)/(2f*Math.max(1,font.width(" "))));
        var padding=Component.literal(" ".repeat(spaces));
        lines.set(0,difference<0?padding.append(header):header);
        lines.add(1,difference>0?padding.append(label):label);
    }

    private record Sheet(Map<String,ElementRune> sprites){}
    private static final Map<String,ElementRune> SPRITES=load();

    private static Map<String,ElementRune> load(){
        try(var stream=ElementRune.class.getResourceAsStream("/assets/steel_heritage/textures/gui/element_runes.json");
            var reader=new InputStreamReader(Objects.requireNonNull(stream),StandardCharsets.UTF_8)){
            return new Gson().fromJson(reader,Sheet.class).sprites();
        }catch(IOException ex){throw new UncheckedIOException(ex);}
    }

    static ElementRune common(WandEffects.Tone tone){
        return SPRITES.get("common/"+tone.name().toLowerCase(Locale.ROOT));
    }

    public static ElementRune read(ItemStack item){
        if(!item.is(Items.PAPER)||item.getCount()!=1||item.getMaxStackSize()!=1)return null;
        var data=item.get(DataComponents.CUSTOM_DATA);
        if(data==null)return null;
        var tag=data.copyTag();
        String name=tag.getStringOr("ancestry_element_v1","");
        String rank=tag.getStringOr("ancestry_element_rank_v1","");
        return SPRITES.get((rank+"/"+name).toLowerCase(Locale.ROOT));
    }

    static WandEffects.Tone tone(ItemStack stack){
        if(read(stack)==null)return null;
        String name=stack.get(DataComponents.CUSTOM_DATA).copyTag().getStringOr("ancestry_element_v1","");
        for(var tone:WandEffects.Tone.values())if(tone.name().equalsIgnoreCase(name))return tone;
        return null;
    }

    public static int anchor(Inventory bag,int index){
        if(index<0||index>=36)return index;
        if(Staff.anchor(bag,index)!=index)return index-1;
        for(int dy=0;dy<=(index>=18?1:0);dy++)for(int dx=0;dx<=(index%9==0?0:1);dx++){
            if(dx+dy==0)continue;
            int origin=index-9*dy-dx;
            var rune=read(bag.getItem(origin));
            if(rune!=null && rune.columns>dx && rune.rows>dy)return origin;
        }
        return index;
    }

    public static boolean fits(Inventory bag,int index,ItemStack stack){
        if(index==Inventory.SLOT_OFFHAND && Staff.isBound(stack))return false;
        var rune=read(stack);
        int columns=Staff.is(stack)?2:rune==null?1:rune.columns;
        int rows=rune==null?1:rune.rows;
        if(index<0 || index>=36)return columns==1;
        if(anchor(bag,index)!=index)return false;
        if(columns==1)return true;
        if(index%9==8 || rows==2 && (index<9 || index>=27))return false;
        for(int y=0;y<rows;y++)for(int x=0;x<columns;x++){
            int pos=index+9*y+x;
            if(pos==index)continue;
            int owner=anchor(bag,pos);
            if(!bag.getItem(pos).isEmpty() || owner!=index && owner!=pos)return false;
        }
        return true;
    }

    // Draw at GUI resolution so the fine points survive even on a carried icon.
    private static final int[][] STARS={{18,25},{82,75},{68,18},{15,68},{85,40},{36,83}};

    private void sparkle(GuiGraphicsExtractor g,int left,int top,int size,int frame){
        for(int i=0;i<STARS.length;i++){
            // Offset each element so neighboring runes twinkle independently.
            int age=(frame+7*(x/CELL)+6*i)%36;
            if(age>=16)continue;
            int power=Math.min(age,16-age);
            int cx=left+size*STARS[i][0]/100;
            int cy=top+size*STARS[i][1]/100+(8-age)*size/100;
            int ray=power*(size>=32?3:2)/8;
            if(ray>0){
                int gold=(power*30<<24)|0xffce59;
                g.fill(cx-ray,cy,cx+ray+1,cy+1,gold);
                g.fill(cx,cy-ray,cx+1,cy+ray+1,gold);
            }
            if(power>0)g.fill(cx,cy,cx+1,cy+1,(Math.min(255,power*60)<<24)|0xfffdeb);
        }
    }

    /** Crafting sockets and the cursor use compact icons. Inventory cells are 18px apart. */
    public void draw(GuiGraphicsExtractor g,int left,int top,int pitch){
        int width=16+(columns-1)*pitch,height=16+(rows-1)*pitch;
        if(width>16){
            g.fill(left,top,left+width,top+height,0xff21182f);
            g.outline(left,top,width,height,rows==2?0xffffd57e:0xffae80d4);
        }
        var rank=rank();
        if(rank.period>0){
            // Each 320px block has two 64px rows and a pair of 96px Unique poses.
            int poses=rank==Rank.UNIQUE?2:1;
            int frame=(int)(Util.getMillis()%rank.period*(36*poses)/rank.period);
            int block=frame/poses;
            int sw=rank==Rank.DIVINE?60:88,sh=rank==Rank.UNIQUE?96:60;
            int u=block%3*1152+x/CELL*CELL+(CELL-sw)/2;
            int v=block/3*320+(y/CELL-5)*64+(rank==Rank.UNIQUE?frame%2*CELL:2);
            float scale=Math.min((float)width/sw,(float)height/sh);
            int dw=Math.round(sw*scale),dh=Math.round(sh*scale);
            g.blit(RenderPipelines.GUI_TEXTURED,MOTION,left+(width-dw)/2,top+(height-dh)/2,u,v,dw,dh,sw,sh,3456,3840);
            if(rank==Rank.UNIQUE)sparkle(g,left,top,width,frame);
            return;
        }
        float scale=Math.min((float)width/w,(float)height/h);
        int dw=Math.round(w*scale),dh=Math.round(h*scale);
        g.blit(RenderPipelines.GUI_TEXTURED,TEXTURE,left+(width-dw)/2,top+(height-dh)/2,x,y,dw,dh,w,h,1152,768);
    }
}
