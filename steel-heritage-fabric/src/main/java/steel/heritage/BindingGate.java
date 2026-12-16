package steel.heritage;

import net.minecraft.client.gui.GuiGraphicsExtractor;
import net.minecraft.client.renderer.RenderPipelines;
import net.minecraft.core.component.DataComponents;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.resources.Identifier;
import net.minecraft.world.inventory.CraftingMenu;
import net.minecraft.world.item.ItemStack;
import java.util.Arrays;
import java.util.ArrayList;
import java.util.List;
import static java.lang.Math.*;

/** Pixel paths, tilted orbits and a 3D wand. Copy the recipe before the
 * server consumes it so that the binding keeps its colors after pickup. */
final class BindingGate {
    private static final Identifier FLARES=Identifier.parse("steel_heritage:textures/item/wand_flares.png");
    private static final Identifier PROJECTILE=Identifier.parse("minecraft:textures/entity/projectiles/arrow.png");
    private static final Identifier REPEATER=Identifier.parse("minecraft:textures/block/repeater_on.png");
    private static final Identifier SOCKETS=Identifier.parse("steel_heritage:textures/item/wand_sockets.png");
    private List<WandSocket.Slot> slots=List.of();
    private boolean staff;
    private WandMaterial material=WandMaterial.Oak;
    private static final int X=WandScreen.CENTER,Y=WandScreen.WAND_Y;
    private static final double TAU=2*PI;
    private final ItemStack[] cache=new ItemStack[10];
    private final int[] colors=new int[10];
    private final WandEffects.Tone[] elements=new WandEffects.Tone[10];
    private List<GemFinish> finishes=List.of();
    private int crystal=GemPalette.UNBOUND;
    private long started=-1;
    private static final int BIND_MS=3200;
    private boolean preview;

    BindingGate(){ Arrays.fill(cache,ItemStack.EMPTY); }

    void start(CraftingMenu menu,long now,boolean preview) {
        update(menu);
        this.preview=preview;
        started=now;
    }
    void stop(){started=-1;}
    boolean active(long now){return started>=0 && now-started<BIND_MS;}
    static boolean handle(ItemStack stack){
        return stack.is(net.minecraft.world.item.Items.STICK) || WandAppearance.ingredient(stack)!=null;
    }
    boolean showWand(){return handle(cache[5]);}
    private static int mix(int a,int b,double t){
        int rgb=0;
        for(int shift=0;shift<=16;shift+=8)
            rgb|=(int)round(((a>>shift)&255)*(1-t)+((b>>shift)&255)*t)<<shift;
        return rgb;
    }
    static WandEffects.Tone element(ItemStack stack,String name){
        return switch(name){
            case "blaze_powder" -> WandEffects.Tone.Fire;
            case "snowball" -> WandEffects.Tone.Ice;
            case "flint" -> WandEffects.Tone.Earth;
            case "copper_ingot" -> WandEffects.Tone.Lightning;
            case "amethyst_shard" -> WandEffects.Tone.Cosmic;
            case "obsidian" -> WandEffects.Tone.Void;
            case "paper" -> ElementRune.tone(stack);
            case "ink_sac" -> WandEffects.Tone.Dark;
            case "glowstone_dust" -> WandEffects.Tone.Light;
            case "gold_ingot" -> WandEffects.Tone.Divine;
            case "prismarine_crystals" -> WandEffects.Tone.Water;
            case "feather" -> WandEffects.Tone.Air;
            case "wheat_seeds" -> WandEffects.Tone.Nature;
            case "spider_eye" -> WandEffects.Tone.Venom;
            default -> null;
        };
    }
    static WandEffects.Tone tone(ItemStack stack){
        return stack.isEmpty()?null:element(stack,BuiltInRegistries.ITEM.getKey(stack.getItem()).getPath());
    }
    void update(CraftingMenu menu){
        var result=menu.getSlot(0).getItem();
        boolean changed=!ItemStack.isSameItemSameComponents(cache[0],result);
        if(changed)cache[0]=result.copy();
        for(int i=1;i<=9;i++){
            var stack=menu.getSlot(i).getItem();
            if(!ItemStack.isSameItemSameComponents(cache[i],stack)){
                changed=true;
                cache[i]=stack.copy();
                var name=BuiltInRegistries.ITEM.getKey(stack.getItem()).getPath();
                elements[i]=i==5?null:element(stack,name);
                colors[i]=elements[i]!=null?elements[i].color:ingredient(stack,name);
            }
        }
        if(changed){
            var bound=WandAppearance.read(cache[5]);
            material=WandAppearance.ingredient(cache[5]);
            if(material==null)material=WandAppearance.ingredient(cache[4]);
            staff=material!=null?material.staffIndex()>=0:bound!=null && Staff.is(cache[5]) && bound.material().staffIndex()>=0;
            if(material==null)material=bound==null?WandMaterial.Oak:bound.material();
            crystal=gemColor(bound);
            var preview=WandAppearance.read(cache[0]);
            var cuts=new ArrayList<GemFinish>();
            int count=0;
            for(int i=1;i<=9;i++)if(elements[i]!=null)count++;
            for(int i=1;i<=9;i++)if(elements[i]!=null)
                cuts.add(GemFinish.of(elements[i],cache[i],cuts.size(),count,0));
            finishes=count==0 && bound!=null?bound.finishes():
                preview!=null && preview.finishes().size()==count?preview.finishes():cuts;
            var mods=new ArrayList<WandSocket>();
            var upgraded=new java.util.BitSet();
            boolean editing=false;
            for(int i=1;i<=9;i++){
                if(i==5 || cache[i].isEmpty())continue;
                editing=true;
                if(elements[i]!=null)continue;
                var stack=cache[i];
                var data=stack.get(DataComponents.CUSTOM_DATA);
                String sigil=data==null?"":data.copyTag().getStringOr("ancestry_sigil_v1","");
                String item=BuiltInRegistries.ITEM.getKey(stack.getItem()).getPath();
                var mod=WandSocket.ingredient(item,sigil);
                if(mod!=null){
                    if(!sigil.isEmpty() && !sigil.contains("\"Common\""))upgraded.set(mods.size());
                    mods.add(mod);
                }
            }
            slots=!editing && bound!=null?bound.slots():WandSocket.layout(mods,upgraded);
        }
    }

    private int gemColor(WandAppearance bound){
        var palette=new GemPalette();
        boolean live=false;
        for(int i=1;i<=9;i++){
            if(elements[i]==null)continue;
            var rune=ElementRune.read(cache[i]);
            palette.add(elements[i].color,rune==null?1:rune.columns()*rune.rows());
            live=true;
        }
        // An existing wand previews its previous spell until the first new element is added.
        return live || bound==null ? palette.color() : bound.crystal();
    }

    private static int ingredient(ItemStack stack,String name){
        var data=stack.get(DataComponents.CUSTOM_DATA);
        if(data!=null){
            var tag=data.copyTag();
            if(tag.contains("ancestry_sigil_v1")){
                var fx=RarityFx.read(stack);
                if(fx!=null)return fx.color();
            }
            if(tag.contains("ancestry_wand_v1"))return 0xe2a6ff;
        }
        return switch(name){
            case "crimson_planks","redstone","repeater" -> 0xf44754;
            case "warped_planks","ender_pearl","glow_ink_sac","prismarine_shard" -> 0x24e6c1;
            case "cherry_planks","glistering_melon_slice" -> 0xff91bc;
            case "jungle_planks","bamboo_planks","slime_ball","ender_eye" -> 0x9ada50;
            case "birch_planks","pale_oak_planks","bone_meal","milk_bucket","sugar","quartz" -> 0xfff6d6;
            case "acacia_planks","blaze_rod","fire_charge","mangrove_planks" -> 0xff7626;
            case "diamond","breeze_rod","phantom_membrane" -> 0x73dfff;
            case "lapis_lazuli","compass" -> 0x507aff;
            case "honeycomb","clock","oak_planks","stick","rabbit_foot" -> 0xffbd60;
            case "spruce_planks","dark_oak_planks","shield","piston" -> 0xba7844;
            case "arrow","gunpowder","iron_ingot" -> 0xb8c8df;
            default -> 0xe69cff;
        };
    }

    void current(GuiGraphicsExtractor g,int i,int sx,int sy,long ms){
        ElementStream.draw(g,sx,sy,i,!cache[i].isEmpty(),colors[i],elements[i],ms,progress(ms));
    }

    double progress(long ms){return active(ms)?(ms-started)/(double)BIND_MS:0;}

    private static void pixel(GuiGraphicsExtractor g,double x,double y,int size,int c){
        int u=(int)round(x)-size/2,v=(int)round(y)-size/2;
        g.fill(u,v,u+size,v+size,c|0xff000000);
    }
    // Use BakeWands' orthographic view. Far-side charms pass behind the crown.
    private void drawSockets(GuiGraphicsExtractor g,long ms,boolean behind,double turn){
        for(var slot:slots){
            var p=slot.pose(ms);
            double view=.32+(slot.onShaft()?turn:0);
            double x=cos(view)*p.x()+sin(view)*p.z();
            double depth=cos(view)*p.z()-sin(view)*p.x();
            if((depth<0)!=behind)continue;
            double y=(p.y()-8)*cos(.21)-depth*sin(.21);
            double width=slot.onShaft()?abs(cos(slot.direction()+view)):
                slot.socket().mount==WandSocket.Mount.CRYSTAL?abs(cos(p.yaw()+view)):1;
            int tile=slot.socket().ordinal();
            g.pose().pushMatrix();
            g.pose().translate(X+(float)(x*6.6*20/72),Y-2-(float)(y*6.6*44/160));
            float size=(float)p.size()*.16f;
            g.pose().scale(size,size);
            long age=preview && active(ms)?ms-started:-1;
            int frame=SocketFlare.frame(slot,ms,age);
            if(frame>=0){
                int radius=(int)round(32*slot.flareScale());
                g.blit(RenderPipelines.GUI_TEXTURED,FLARES,-radius,-radius,SocketFlare.u(tile,frame),SocketFlare.v(tile),
                    radius*2,radius*2,64,64,SocketFlare.WIDTH,SocketFlare.HEIGHT);
            }
            if(slot.socket()!=WandSocket.Reach)g.pose().scale((float)max(.045,width),1);
            if(slot.socket()==WandSocket.Reach){
                g.pose().scale((float)(-.71*sin(view+slot.direction())),.71f);
                g.pose().rotate((float)WandSocket.ARROW_TILT);
                g.blit(RenderPipelines.GUI_TEXTURED,PROJECTILE,-8,-2,0,0,16,5,32,32);
            }else if(slot.socket()==WandSocket.Echo){
                g.pose().scale(.71f,.71f);
                g.blit(RenderPipelines.GUI_TEXTURED,REPEATER,-8,-8,0,0,16,16,16,16);
                for(int v:new int[]{-5,1}){
                    g.fill(-1,v,2,v+3,0xff9c2411);
                    g.fill(0,v,2,v+2,0xffffd355);
                }
            }else if(slot.socket().charmTexture()!=null){
                var texture=Identifier.parse(slot.socket().charmTexture()).withPath(path->"textures/"+path+".png");
                g.pose().scale(.71f,.71f);
                g.blit(RenderPipelines.GUI_TEXTURED,texture,-8,-8,0,0,16,16,16,16);
            }else if(slot.vanilla()){
                var texture=Identifier.parse("minecraft:textures/item/"+slot.socket().vanillaItem()+".png");
                g.blit(RenderPipelines.GUI_TEXTURED,texture,-8,-8,0,0,16,16,16,16);
            }else g.blit(RenderPipelines.GUI_TEXTURED,SOCKETS,-8,-8,tile%8*16,tile/8*16,16,16,128,256);
            g.pose().popMatrix();
            if(age>=0 && age<500){
                // Draw the charge from the moving mount to the crystal tip.
                for(int i=0;i<9;i++){
                    double f=(age-i*14)/385.;
                    if(f<0||f>1)continue;
                    double u=x*1.833*(1-f)+sin(PI*f)*signum(x)*2;
                    double v=(-2-y*1.815)*(1-f)-20*f;
                    pixel(g,X+u,Y+v,1,mix(slot.socket().ink(),slot.socket().shine(),1-i/9.));
                }
            }
        }
    }

    void draw(GuiGraphicsExtractor g,long ms,int topMargin){
        if(!showWand() && !active(ms))return;
        double t=progress(ms);
        double phase=ms*.00135+TAU*t;
        double focus=sin(PI*.5*Math.clamp(min(t/.17,(1-t)/.18),0.,1.));
        float zoom=(float)(1+.39*focus);
        // Anchor the handle at the dial. Leave space for the bobbing crystal
        // even when Minecraft's GUI scale leaves little room above the table.
        float wandScale=min(3f,(topMargin+WandScreen.HUB_Y-5)/(staff?69f:46f));
        double pull=Math.clamp((t-.59)*4,0.,1.)*Math.clamp((1-t)*9,0.,1.);
        double scale=(1-.88*pull)*(active(ms)?1.04:1);
        int frame=WandMotion.frame(ms);
        for(int pass=0;pass<2;pass++){
            if(pass==1){
                g.nextStratum();
                int tint=mix(crystal,0xffffff,.26*pull);
                g.pose().pushMatrix();
                g.pose().translate(X,WandScreen.HUB_Y);
                g.pose().scale(wandScale,wandScale);
                g.pose().translate(-X,-Y-(staff?42:20)-2*WandMotion.lift(ms));
                var kind=GemFinish.familiar(finishes);
                if(kind==null)for(var cut:finishes)cut.behind(g,X,Y,ms);
                int handle=slots.stream().anyMatch(WandSocket.Slot::onShaft)?WandMotion.frame(ms/2):0;
                double turn=TAU*handle/WandMotion.FRAMES;
                drawSockets(g,ms,true,turn);
                int h=staff?496:320;
                var body=Identifier.parse("steel_heritage:textures/gui/turn/"+material.id+(staff?"_staff":"")+".png");
                if(GemFinish.paired(finishes))
                    g.blit(RenderPipelines.GUI_TEXTURED,GemFinish.openHandle(material,staff),X-10,Y-24,0,0,20,staff?68:44,144,h,144,h);
                else g.blit(RenderPipelines.GUI_TEXTURED,body,X-10,Y-24,handle%24*144,handle/24*h,
                    20,staff?68:44,144,h,24*144,2*h);
                g.pose().pushMatrix();
                g.pose().translate(X,Y-24);
                g.pose().scale(20f/144,44f/320);
                var star=GemFinish.divine(finishes);
                GemFinish.crown(g,kind,finishes,frame,handle,tint,ms);
                g.pose().popMatrix();
                if(kind==null)for(var cut:finishes)cut.draw(g,X,Y,frame,tint,ms,star!=null,GemFinish.starCount(finishes));
                drawSockets(g,ms,false,turn);
                g.pose().popMatrix();
                g.nextStratum();
            }
            // The rings expand independently of the full-height wand.
            g.pose().pushMatrix();
            g.pose().translate(X,Y-(float)(focus*1.5));
            g.pose().scale(zoom,zoom);
            g.pose().translate(-X,-Y);
            for(int ring=0;ring<3;ring++){
                double tilt=phase*.37+ring*PI/3;
                int c=cache[ring+1].isEmpty()?crystal:colors[ring+1];
                for(int j=0;j<92;j++){
                    double a=TAU*j/92+phase*(ring==1?-.65:.65);
                    boolean front=sin(a)>0;
                    if(front!=(pass==1))continue;
                    double u=25*cos(a)*scale,v=(7+ring)*sin(a)*scale;
                    double px=X+u*cos(tilt)-v*sin(tilt),py=Y+u*sin(tilt)+v*cos(tilt);
                    if(j%23<19){
                        int shade=front?mix(c,0xffffff,.28):mix(c,0x412853,.52);
                        if(focus>.3 && j%2==0)g.fill((int)px-1,(int)py-1,(int)px+2,(int)py+2,0x24000000|shade);
                        pixel(g,px,py,j%23==0?2:1,shade);
                    }
                }
            }
            for(int i=1;i<=9;i++){
                if(i==5 || cache[i].isEmpty())continue;
                double a=phase+(elements[i]!=null?i*TAU/9:i*2.399963);
                if((sin(a)>0)!=(pass==1))continue;
                double x=X+cos(a)*(elements[i]!=null?32:21)*scale;
                double y=Y+sin(a)*(elements[i]!=null?20:13)*scale;
                if(focus>.3) {
                    for(int j=1;j<=8;j++){
                        double b=a-j*.045;
                        int x0=(int)(X+cos(b)*(elements[i]!=null?32:21)*scale);
                        int y0=(int)(Y+sin(b)*(elements[i]!=null?20:13)*scale);
                        g.fill(x0-1,y0-1,x0+1,y0+1,((9-j)*16<<24)|colors[i]);
                    }
                }
                if(elements[i]!=null)pixel(g,x,y,2,colors[i]);
                else {
                    for(int j=0;j<4;j++){
                        double b=a+j*PI/2;
                        pixel(g,x+cos(b)*1.7,y+sin(b)*1.7,2,colors[i]);
                    }
                    pixel(g,x,y,2,0xfff7e0);
                }
            }
            g.pose().popMatrix();
        }
        if(t>.74 && t<.97){
            for(int i=0;i<26;i++){
                double r=Math.clamp((t-.74)*5,0.,1.)*(22+i%13);
                pixel(g,X+cos(i*2.4)*r,Y+sin(i*2.4)*r*.76,t<.9?2:1,mix(crystal,0xffffff,i%3*.35));
            }
        }
    }
}
