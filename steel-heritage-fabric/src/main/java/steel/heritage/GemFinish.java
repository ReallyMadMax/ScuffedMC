package steel.heritage;

import java.util.Locale;
import net.minecraft.client.gui.GuiGraphicsExtractor;
import net.minecraft.client.renderer.RenderPipelines;
import net.minecraft.network.chat.Component;
import net.minecraft.resources.Identifier;
import net.minecraft.world.item.ItemStack;

import static java.lang.Math.*;

/** One section of the cut crystal, in recipe order from tip to grip. */
public record GemFinish(WandEffects.Tone tone,ElementRune.Rank rank,int index,int count,int pattern) {
    public static final int PATTERNS=8;
    private static final Identifier WEAR=Identifier.parse("steel_heritage:textures/gui/gem_wear.png");
    private static final Identifier SHEET=Identifier.parse("steel_heritage:textures/gui/gem_cuts.png");
    private static final Identifier DETAIL=Identifier.parse("steel_heritage:textures/gui/gem_detail.png");
    private static final Identifier DIAL=Identifier.parse("steel_heritage:textures/item/gem_dial.png");
    private static final Identifier HALO=Identifier.parse("steel_heritage:textures/item/gem_halo.png");
    private static final Identifier GLINT=Identifier.parse("steel_heritage:textures/item/gem_star.png");

    static GemFinish of(WandEffects.Tone tone,ItemStack stack,int index,int count,int seed){
        var rune=ElementRune.read(stack);
        var rank=rune==null?ElementRune.Rank.COMMON:rune.rank();
        int pattern=rank==ElementRune.Rank.COMMON && count<=2?(seed >>> (3*index)) & (PATTERNS-1):0;
        return new GemFinish(tone,rank,index,count,pattern);
    }

    public Component label(){
        String name=rank.name().charAt(0)+rank.name().substring(1).toLowerCase(Locale.ROOT);
        return Component.literal(name).withColor(rank.color)
            .append(Component.literal("  ·  ").withColor(0x94899e))
            .append(Component.literal(tone.name()).withColor(ElementFusion.mix(tone.color,0xffffff,.28)));
    }

    private int region(){return count*(count-1)/2+index;}
    public Identifier model(int stars){
        String suffix=stars==2?"_pair":stars==1 && !splitStar()?"_seat":"";
        return Identifier.parse("steel_heritage:gem_cut/"+region()+"_"+rank.ordinal()+suffix+(pattern==0?"":"_v"+pattern));
    }
    public static int starCount(java.util.List<GemFinish> cuts){
        return cuts.size()==2?(cuts.get(0).splitStar()?1:0)+(cuts.get(1).splitStar()?1:0):0;
    }

    private double phase(long ms){
        return TAU*(ms%(3500-240*rank.ordinal()))/(3500-240*rank.ordinal())+index*2.31;
    }
    int color(int blend,long ms){
        int level=rank.ordinal();
        int body=ElementFusion.mix(blend,tone.color,.67);
        if(luminous())return ElementFusion.mix(body,0xffffff,.04+.27*pulse(ms));
        double flash=pow(max(0,cos(phase(ms))),8);
        return ElementFusion.mix(body,0xffffff,.014*level+flash*.034*level);
    }

    public FamiliarMotion rig(){return FamiliarMotion.valueOf(tone.name());}
    public static boolean paired(java.util.List<GemFinish> cuts){
        return cuts.size()==2 && cuts.stream().allMatch(c->c.rank==ElementRune.Rank.UNIQUE && c.tone!=WandEffects.Tone.Divine);
    }
    public static Identifier openHandle(WandMaterial material,boolean staff){
        return Identifier.parse("steel_heritage:textures/gui/turn/"+material.id+(staff?"_staff":"")+"_open.png");
    }

    public static FamiliarMotion familiar(java.util.List<GemFinish> cuts){
        for(var cut:cuts)if(cut.rank==ElementRune.Rank.UNIQUE && cut.tone!=WandEffects.Tone.Divine)return cut.rig();
        return null;
    }

    public static GemFinish divine(java.util.List<GemFinish> cuts){
        if(cuts.size()==2)return null;
        for(var cut:cuts)if(cut.rank==ElementRune.Rank.DIVINE)return cut;
        return null;
    }
    public boolean replacesBody(){return rank==ElementRune.Rank.COMMON || splitStar();}
    public boolean splitStar(){return count==2 && rank==ElementRune.Rank.DIVINE;}
    public boolean luminous(){return rank==ElementRune.Rank.MYTHIC || rank==ElementRune.Rank.DIVINE;}
    // Short ignition, slow falloff. Offset multiple elements within one wand.
    private double pulse(long ms){
        double t=((ms%1780)/1780.+index*.29)%1;
        return exp(-pow((t-.24)/(t<.24?.115:.265),2));
    }
    public int fire(long ms){
        if(!luminous())return 0xffffffff;
        double p=pulse(ms);
        int base=tone.color;
        // Lift the dominant channels towards a hot core without bleaching the hue.
        int hot=0;
        for(int shift=0;shift<=16;shift+=8){
            int v=(base>>shift)&255;
            hot|=min(255,(int)(v*1.9+14))<<shift;
        }
        return 0xff000000|ElementFusion.mix(base,hot,p);
    }

    public record Light(String sprite,float x,float y,float z,float width,float height,int argb,float rotation){
        Light(String sprite,float x,float y,float z,float width,float height,int argb){
            this(sprite,x,y,z,width,height,argb,0);
        }
    }

    private void sunburst(long ms,java.util.function.Consumer<Light> draw){
        double p=pulse(ms),a=TAU*(ms%7200)/7200.;
        float span=(float)(7.36+.62*p);
        int gold=ElementFusion.mix(fire(ms),0xfff9df,.28+.34*p);
        draw.accept(new Light("dial",0,16.5f,-.32f,span,span,0xff000000|gold,(float)a));
        for(int i=0;i<3;i++){
            double b=2*a+i*TAU/3;
            float x=(float)(3.32*cos(b)),y=(float)(16.5+1.38*sin(b)+.88*cos(b));
            float z=(float)(3.32*sin(b));
            float size=(float)(.62+.68*pow(.5+.5*cos(4*b),3)+.23*p);
            draw.accept(new Light("star",x,y,z,size,size,0xffffffff));
        }
    }
    public void lights(long ms,java.util.function.Consumer<Light> draw){
        if(rank.ordinal()<2)return;
        float y=count==1?15.95f:count==2?17.1f-2.5f*index:17.52f-1.7f*index;
        if(rank==ElementRune.Rank.DIVINE)sunburst(ms,draw);
        if(luminous()){
            double p=pulse(ms);
            float radius=(float)(8.4+3.5*p);
            float height=(float)(radius*(count==1?1.19:.67));
            draw.accept(new Light("halo",0,y,0,radius,height,((int)(186+69*p)<<24)|tone.color));
            draw.accept(new Light("halo",0,y,1.96f,radius*.79f,height*.79f,((int)(64+80*p)<<24)|tone.color));
            for(int i=0;i<(count==1?6:3);i++){
                double t=((ms%1450)/1450.+i*.618+index*.19)%1;
                float x=(float)((i%2==0?1:-1)*(1.32+1.38*t+.29*sin(6*t+i)));
                float h=(float)((t-.34)*(count==1?6.2:3.4));
                float size=(float)(sin(PI*t)*(.12+.11*p+.06*cos(12*t+i)));
                if(size>.045f)draw.accept(new Light("ember",x,y+h,1.75f,size,size*1.65f,
                    0xff000000|ElementFusion.mix(fire(ms),0xffffff,.42*(1-t))));
            }
        }
        if(rank==ElementRune.Rank.LEGENDARY && index==0){
            draw.accept(new Light("halo",0,18,0,6,4,((int)(66+30*pulse(ms))<<24)|0xffb837));
            for(int i=0;i<2;i++){
                float s=(float)(.86*pow(max(0,cos(phase(ms)+i*PI)),4));
                if(s>.06)draw.accept(new Light("star",i==0?-.92f:.92f,18.13f,2.08f,s,s,0xfffff3c2));
            }
        }
        int stars=1;
        for(int i=0;i<stars;i++){
            double f=phase(ms)+i*TAU/3;
            float size=(float)((.26+.17*rank.ordinal())*pow(max(0,cos(f)),stars>1?5:3));
            if(size<.1f)continue;
            float x=(index%2==0?-1:1)*(i==1?-1.33f:i==2?.63f:1.3f);
            float dy=(i==0?1.46f:i==1?-.84f:.12f)/count;
            draw.accept(new Light("star",x,y+dy,1.88f,size,size,0xffffffff));
        }
    }

    private void radiance(GuiGraphicsExtractor g,int x,int y,long ms,boolean behind){
        lights(ms,light->{
            if((light.z()<=0)!=behind)return;
            g.pose().pushMatrix();
            g.pose().translate(x+light.x()*1.83f,y-2-(light.y()-8)*1.815f);
            g.pose().rotate(-light.rotation());
            g.pose().scale(light.width()*1.83f/32,light.height()*1.815f/32);
            if(light.sprite().equals("ember"))g.fill(-16,-16,16,16,light.argb());
            else if(light.sprite().equals("halo")||light.sprite().equals("dial"))
                g.blit(RenderPipelines.GUI_TEXTURED,light.sprite().equals("halo")?HALO:DIAL,-16,-16,0,0,32,32,128,128,128,128,light.argb());
            else g.blit(RenderPipelines.GUI_TEXTURED,GLINT,-16,-16,0,0,32,32,32,32);
            g.pose().popMatrix();
        });
    }

    void behind(GuiGraphicsExtractor g,int x,int y,long ms){
        if(luminous() || rank==ElementRune.Rank.LEGENDARY)radiance(g,x,y,ms,true);
    }

    private static final Identifier STAR=Identifier.parse("steel_heritage:textures/gui/wand_stars.png");
    private static final Identifier GEM=Identifier.parse("steel_heritage:textures/gui/wand_gems.png");

    private static final Identifier FAMILIARS=Identifier.parse("steel_heritage:textures/gui/familiars.png");
    static void crown(GuiGraphicsExtractor g,FamiliarMotion kind,java.util.List<GemFinish> cuts,int frame,int handle,int tint,long ms){
        var star=divine(cuts);
        boolean splitStar=cuts.stream().anyMatch(GemFinish::splitStar);
        g.blit(RenderPipelines.GUI_TEXTURED,GEM,-32,96,handle*64,96,64,224,3072,640,0xff000000|tint);
        if(star==null && kind==null && !splitStar)
            g.blit(RenderPipelines.GUI_TEXTURED,GEM,-32,0,frame*64,0,64,96,3072,640,0xff000000|tint);
        if(kind!=null){
            int f=(int)(floorMod(ms,FamiliarMotion.PERIOD)*FamiliarMotion.FRAMES/FamiliarMotion.PERIOD);
            if(paired(cuts)){
                int rear=FamiliarMotion.mount(0,true,ms).z()>0?1:0;
                for(int i:new int[]{rear,1-rear}){
                    var p=FamiliarMotion.mount(i,true,ms);
                    var rig=cuts.get(i).rig();
                    int size=round(80*p.span()/FamiliarMotion.SPAN);
                    int x=round(p.x()*13.2f)-size/2,y=round(36+(FamiliarMotion.CENTER-p.y()+.21f*p.z())*13.2f)-size/2;
                    g.blit(RenderPipelines.GUI_TEXTURED,FAMILIARS,x,y,f%36*80,(rig.ordinal()*2+f/36)*80,size,size,80,80,2880,1920);
                }
                return;
            }
            g.blit(RenderPipelines.GUI_TEXTURED,FAMILIARS,-40,-4,f%36*80,(kind.ordinal()*2+f/36)*80,80,80,2880,1920);
            return;
        }
        if(star==null){
            if(!splitStar || cuts.getFirst().rank!=ElementRune.Rank.DIVINE)g.blit(RenderPipelines.GUI_TEXTURED,GEM,-32,0,frame*64,320,64,320,3072,640);
            return;
        }
        g.blit(RenderPipelines.GUI_TEXTURED,STAR,-40,0,frame*80,0,80,96,3840,576,0xff000000|tint);
        g.blit(RenderPipelines.GUI_TEXTURED,STAR,-40,0,frame*80,96,80,96,3840,576,star.fire(ms));
    }

    void draw(GuiGraphicsExtractor g,int x,int y,int frame,int blend,long ms,boolean star,int stars){
        if(star){
            radiance(g,x,y,ms,false);
            return;
        }
        g.pose().pushMatrix();
        g.pose().translate(x-10,y-24);
        g.pose().scale(20f/144,44f/320);
        facets(g,40,frame,blend,ms,stars);
        g.pose().popMatrix();
        radiance(g,x,y,ms,false);
    }

    void facets(GuiGraphicsExtractor g,int left,int frame,int blend,long ms,int stars){
        if(splitStar()){
            int atlas=stars==2?192*(1+index):0;
            int y=stars==2 || index==0?0:42;
            int h=stars==2?96:index==0?60:54;
            for(int pass=0;pass<2;pass++)
                g.blit(RenderPipelines.GUI_TEXTURED,STAR,left-8,10+y,frame*80,atlas+96*pass+y,80,h,3840,576,
                    pass==0?0xff000000|color(blend,ms):fire(ms));
            return;
        }
        if(stars==1){
            g.pose().pushMatrix();
            float anchor=index==0?26:90;
            g.pose().translate(left+32,anchor);
            g.pose().scale(.804f,index==0?.7752f:.75833f);
            g.pose().translate(-left-32,-anchor);
        }
        int tint=0xff000000|color(blend,ms);
        if(rank==ElementRune.Rank.COMMON && count<=2){
            int row=region()*PATTERNS+pattern;
            g.blit(RenderPipelines.GUI_TEXTURED,WEAR,left,16,frame*64,row*80,64,80,3072,3*PATTERNS*80,tint);
        }else{
            int row=region()*8+rank.ordinal();
            g.blit(RenderPipelines.GUI_TEXTURED,SHEET,left,16,frame*64,row*80,64,80,3072,3840,tint);
            g.blit(RenderPipelines.GUI_TEXTURED,DETAIL,left,16,frame*64,row*80,64,80,3072,3840,fire(ms));
        }
        if(stars==1)g.pose().popMatrix();
    }
}
