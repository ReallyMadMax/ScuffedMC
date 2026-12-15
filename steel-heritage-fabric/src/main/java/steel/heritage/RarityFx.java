package steel.heritage;

import com.google.gson.JsonParser;
import java.util.*;
import steel.heritage.ElementRune.Rank;
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.GuiGraphicsExtractor;
import net.minecraft.client.renderer.RenderPipelines;
import net.minecraft.client.renderer.texture.SpriteContents;
import net.minecraft.core.component.DataComponents;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.data.AtlasIds;
import net.minecraft.network.chat.Component;
import net.minecraft.resources.Identifier;
import net.minecraft.util.Util;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.Items;
import static java.lang.Math.*;

/** GUI-only layers. Neither the item nor its server-side recipe changes. */
public final class RarityFx {
    private static final Identifier LAYERS=Identifier.parse("steel_heritage:textures/gui/rarity_layers.png");
    private static final Map<String,RarityFx> CACHE=new LinkedHashMap<>(64,.75f,true){
        @Override protected boolean removeEldestEntry(Map.Entry<String,RarityFx> e){return size()>256;}
    };
    private final Rank grade;
    private final ItemStack icon;
    private final Identifier texture;
    private final boolean wood;
    private RarityFx(Rank grade, String id,boolean wood){
        this.grade=grade;
        this.wood=wood;
        String sprite=switch(id==null?"stick":id){
            case "clock","compass","recovery_compass" -> id+"_00";
            default -> id==null?"stick":id;
        };
        if(sprite.startsWith("modifier/")){
            texture=Identifier.parse("steel_heritage:item/"+sprite);
            icon=new ItemStack(Items.PAPER);
            icon.set(DataComponents.ITEM_MODEL,Identifier.parse("steel_heritage:"+sprite));
            icon.set(DataComponents.ENCHANTMENT_GLINT_OVERRIDE,false);
            return;
        }
        texture=Identifier.withDefaultNamespace("item/"+sprite);
        icon=id==null?null:BuiltInRegistries.ITEM.getOptional(Identifier.withDefaultNamespace(id))
            .orElse(Items.PAPER).getDefaultInstance();
        if(icon!=null)icon.set(DataComponents.ENCHANTMENT_GLINT_OVERRIDE,false);
    }

    public static RarityFx read(ItemStack stack){
        if(!stack.is(Items.PAPER)&&!stack.is(Items.STICK))return null;
        var data=stack.get(DataComponents.CUSTOM_DATA);
        if(data==null)return null;
        boolean wand=stack.is(Items.STICK);
        String raw=data.copyTag().getStringOr(wand?"ancestry_wand_v1":"ancestry_sigil_v1","");
        if(raw.isEmpty()||raw.length()>(wand?4096:128))return null;
        synchronized(CACHE){return CACHE.computeIfAbsent((wand?"W":"S")+raw,RarityFx::parse);}
    }
    private static RarityFx parse(String key){
        try{
            String raw=key.substring(1);
            var json=JsonParser.parseString(raw);
            if(key.charAt(0)=='W'){
                var tier=json.getAsJsonObject().get("wood_tier");
                if(tier==null)return null;
                var grade=Rank.valueOf(tier.getAsString().toUpperCase(Locale.ROOT));
                return new RarityFx(grade,null,false);
            }
            var pair=json.getAsJsonArray();
            if(pair.size()!=2)return null;
            var material=pair.get(0).getAsJsonObject();
            Rank grade=Rank.valueOf(pair.get(1).getAsString().toUpperCase(Locale.ROOT));
            if(material.has("Rune")){
                var socket=WandSocket.valueOf(material.get("Rune").getAsString());
                return new RarityFx(grade,socket.ingredient==null?"modifier/"+socket.id():socket.ingredient,false);
            }
            if(material.has("Wood")){
                String id=WandMaterial.valueOf(material.get("Wood").getAsString()).id;
                return new RarityFx(grade,id+"_planks",true);
            }
        }catch(IllegalArgumentException|IllegalStateException|UnsupportedOperationException|com.google.gson.JsonParseException ignored){}
        return null;
    }

    public static ItemStack model(ItemStack stack){
        if(!stack.is(Items.PAPER))return stack;
        var fx=read(stack);
        return fx==null||fx.icon==null?stack:fx.icon;
    }
    int color(){return grade.color;}
    public Component header(){
        return grade==Rank.COMMON?null:Component.literal(grade.name().toUpperCase(Locale.ROOT))
            .withStyle(s->s.withBold(true).withItalic(false).withColor(grade.color));
    }
    public void tooltip(List<Component> lines){
        String name=lines.getFirst().getString(),prefix=grade.name().charAt(0)+grade.name().substring(1).toLowerCase(Locale.ROOT)+" · ";
        if(icon!=null && name.startsWith(prefix))lines.set(0,Component.literal(name.substring(prefix.length())).withColor(grade.color));
        var tag=header();
        if(tag!=null)lines.addFirst(tag);
    }
    private static void layer(GuiGraphicsExtractor g,int x,int y,int width,int row,long ms){
        int period=row>=2?2080:1600;
        int frame=(int)(ms%period*32/period);
        g.blit(RenderPipelines.GUI_TEXTURED,LAYERS,x-1,y-1,36*frame,36*row,
            width+2,18,36,36,36*32,216);
    }
    public void behind(GuiGraphicsExtractor g,int x,int y,int width){
        if(grade==Rank.DIVINE)layer(g,x,y,width,4,Util.getMillis());
        if(grade==Rank.MYTHIC||grade==Rank.UNIQUE)
            layer(g,x,y,width,grade==Rank.UNIQUE?2:0,Util.getMillis());
    }
    private SpriteContents source;
    private int[] pixels;
    // Sample the active resource pack once per sprite. A reload replaces SpriteContents.
    // Staff.draw rotates the shaft 1.29 radians from vertical.
    private static final int[] STAFF_PIXELS=java.util.stream.IntStream.range(2,14)
        .map(x->16*(int)round(7.5-(x-7.5)*.58)+x).sorted().toArray();
    private int[] mask(){
        var sprite=Minecraft.getInstance().getAtlasManager().getAtlasOrThrow(AtlasIds.ITEMS)
            .getSprite(texture).contents();
        if(source==sprite && pixels!=null)return pixels;
        source=sprite;
        int[] result=new int[256];
        int count=0;
        for(int y=0;y<16;y++)for(int x=0;x<16;x++){
            boolean opaque;
            if(icon==null)opaque=abs(x+y-15)<=1&&x>1&&x<14;
            else if(wood||!sprite.name().equals(texture)){
                double dx=abs(x-7.5),dy=abs(y-7.5);
                opaque=switch(texture.getPath()){
                    case "item/shield","item/wither_skeleton_skull" -> dx<3&&dy<3;
                    case "item/smooth_stone_slab","item/sculk_sensor" -> dx<5&&y>=8&&y<13;
                    case "item/glass","item/scaffolding" -> dx==5.5&&dy<3;
                    case "item/glass_pane","item/iron_bars","item/redstone_torch" -> dx<1&&dy<4;
                    default -> dx<6&&dy+dx*.5<6.7;
                };
            }
            else opaque=!sprite.isTransparent(0,(2*x+1)*sprite.width()/32,(2*y+1)*sprite.height()/32);
            if(opaque)result[count++]=16*y+x;
        }
        return pixels=Arrays.copyOf(result,count);
    }
    private static void point(GuiGraphicsExtractor g,double x,double y,int color,double a){
        int u=(int)round(x),v=(int)round(y);
        if(a>.02)g.fill(u,v,u+1,v+1,((int)(255*min(1.,a))<<24)|color);
    }
    public void front(GuiGraphicsExtractor g,int x,int y,int width){
        if(grade==Rank.COMMON)return;
        long ms=Util.getMillis();
        int color=grade.color;
        if(grade==Rank.UNCOMMON||grade==Rank.RARE){
            int[] mask=width>16&&icon==null?STAFF_PIXELS:mask();
            if(mask.length==0)return;
            boolean rare=grade==Rank.RARE;
            int life=rare?820:1160;
            int count=min(rare?7:4,max(rare?4:3,mask.length/10));
            for(int i=0;i<count;i++){
                long clock=ms+(long)i*life/count;
                double phase=(clock%life)/(double)life;
                long seed=(clock/life)*987613L+39641L*i+texture.hashCode();
                int pixel=mask[Math.floorMod(seed^(seed>>>17),mask.length)];
                int px=x+(pixel%16)*width/16,py=y+pixel/16;
                double alpha=sin(PI*phase);
                point(g,px,py,phase>.4&&phase<.56?0xffffff:color,alpha);
                if(rare && alpha>.84){
                    for(int d:new int[]{-16,-1,1,16}){
                        int q=pixel+d;
                        if(abs(q%16-pixel%16)<=1 && Arrays.binarySearch(mask,q)>=0)
                            point(g,x+q%16*width/16,y+q/16,0xb8ebff,alpha*.53);
                    }
                }
            }
            return;
        }
        if(grade==Rank.DIVINE){
            layer(g,x,y,width,5,ms);
            return;
        }
        if(grade==Rank.LEGENDARY){
            int[] mask=width>16&&icon==null?STAFF_PIXELS:mask();
            double sweep=(ms%1950)/1950.*48-8;
            for(int pixel:mask){
                double d=abs(pixel%16+pixel/16*.65-sweep);
                if(d<2)point(g,x+pixel%16*width/16,y+pixel/16,d<.65?0xfffbd1:color,.85*(1-d/2));
            }
            for(int i=0;i<3;i++){
                double a=pow(max(0,cos(TAU*(ms%1950)/1950.+i*TAU/3)),4);
                int px=x+(i==0?2:i==1?width-3:width/2),py=y+(i==0?4:i==1?10:2);
                point(g,px,py,0xffffff,a);
                for(int sign:new int[]{-1,1}){
                    point(g,px+sign,py,color,a);
                    point(g,px,py+sign,color,a);
                }
            }
            return;
        }
        if(grade==Rank.MYTHIC)layer(g,x,y,width,1,ms);
        if(grade==Rank.UNIQUE)layer(g,x+(width-16)/2,y,16,3,ms);
        // Work in half GUI pixels so highlights remain legible at normal GUI scales.
        g.pose().pushMatrix();
        g.pose().translate(x+width*.5f,y+8);
        g.pose().scale(.5f,.5f);
        double t=ms%3000/3000.*TAU;
        if(grade==Rank.MYTHIC||grade==Rank.UNIQUE){
            for(int i=0;i<16;i++){
                double q=(ms%1500/1500.+i*.618034)%1;
                double u=(i%2==0?-1:1)*(width*(.55+.36*sin(i*7.3+q*2)));
                double v=14-29*q,opacity=sin(PI*q);
                point(g,u,v,color,opacity);
                point(g,u,v+1,color,.48*opacity);
                if(opacity>.93)point(g,u,v-1,0xffffd8,opacity);
            }
            if(grade==Rank.UNIQUE){
                for(int i=0;i<3;i++){
                    double u=width*.72*cos(t+i*TAU/3),v=11*sin(t+i*TAU/3);
                    point(g,u,v,0xfff7cc,1);
                    for(int j:new int[]{-1,1}){point(g,u+j,v,0xffb987,.9);point(g,u,v+j,0xffb987,.9);}
                }
            }
        }else{
            for(int i=0;i<3;i++){
                for(int j=0;j<9;j++){
                    double b=t+i*TAU/3-j*.085;
                    double u=(width-2)*cos(b),v=14*sin(b);
                    point(g,u,v,j==0?0xffffff:color,j==0?1:.9-j*.09);
                    if(j==0){point(g,u+1,v,color,1);point(g,u,v-1,color,1);point(g,u-1,v,color,1);point(g,u,v+1,color,1);}
                }
            }
        }
        g.pose().popMatrix();
    }
}
