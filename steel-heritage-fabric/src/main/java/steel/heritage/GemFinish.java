package steel.heritage;

import java.util.Locale;
import net.minecraft.client.gui.GuiGraphicsExtractor;
import net.minecraft.client.renderer.RenderPipelines;
import net.minecraft.network.chat.Component;
import net.minecraft.resources.Identifier;
import net.minecraft.world.item.ItemStack;

import static java.lang.Math.*;

/** One section of the cut crystal, in recipe order from tip to grip. */
public record GemFinish(WandEffects.Tone tone,ElementRune.Rank rank,int index,int count) {
    private static final Identifier SHEET=Identifier.parse("steel_heritage:textures/gui/gem_cuts.png");
    private static final Identifier DETAIL=Identifier.parse("steel_heritage:textures/gui/gem_detail.png");
    private static final Identifier DIAL=Identifier.parse("steel_heritage:textures/item/gem_dial.png");
    private static final Identifier HALO=Identifier.parse("steel_heritage:textures/item/gem_halo.png");
    private static final Identifier GLINT=Identifier.parse("steel_heritage:textures/item/gem_star.png");

    static GemFinish of(WandEffects.Tone tone,ItemStack stack,int index,int count){
        var rune=ElementRune.read(stack);
        return new GemFinish(tone,rune==null?ElementRune.Rank.COMMON:rune.rank(),index,count);
    }

    public Component label(){
        String name=rank.name().charAt(0)+rank.name().substring(1).toLowerCase(Locale.ROOT);
        return Component.literal(name).withColor(rank.color)
            .append(Component.literal("  ·  ").withColor(0x94899e))
            .append(Component.literal(tone.name()).withColor(ElementFusion.mix(tone.color,0xffffff,.28)));
    }

    private int region(){return count*(count-1)/2+index;}
    public Identifier model(){return Identifier.parse("steel_heritage:gem_cut/"+region()+"_"+rank.ordinal());}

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

    public static FamiliarMotion familiar(java.util.List<GemFinish> cuts){
        for(var cut:cuts)if(cut.rank==ElementRune.Rank.UNIQUE && cut.tone!=WandEffects.Tone.Divine)return FamiliarMotion.valueOf(cut.tone.name());
        return null;
    }

    public static GemFinish divine(java.util.List<GemFinish> cuts){
        for(var cut:cuts)if(cut.rank==ElementRune.Rank.DIVINE)return cut;
        return null;
    }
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
        int stars=rank==ElementRune.Rank.LEGENDARY?3:1;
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
        if(luminous())radiance(g,x,y,ms,true);
    }

    private static final Identifier STAR=Identifier.parse("steel_heritage:textures/gui/wand_stars.png");
    private static final Identifier GEM=Identifier.parse("steel_heritage:textures/gui/wand_gems.png");

    private static final Identifier FAMILIARS=Identifier.parse("steel_heritage:textures/gui/familiars.png");
    static void crown(GuiGraphicsExtractor g,FamiliarMotion kind,GemFinish star,int frame,int handle,int tint,long ms){
        g.blit(RenderPipelines.GUI_TEXTURED,GEM,-32,96,handle*64,96,64,224,3072,640,0xff000000|tint);
        if(star==null && kind==null)
            g.blit(RenderPipelines.GUI_TEXTURED,GEM,-32,0,frame*64,0,64,96,3072,640,0xff000000|tint);
        if(kind!=null){
            int f=(int)(floorMod(ms,FamiliarMotion.PERIOD)*FamiliarMotion.FRAMES/FamiliarMotion.PERIOD);
            g.blit(RenderPipelines.GUI_TEXTURED,FAMILIARS,-40,-4,f%36*80,(kind.ordinal()*2+f/36)*80,80,80,2880,1920);
            return;
        }
        if(star==null){
            g.blit(RenderPipelines.GUI_TEXTURED,GEM,-32,0,frame*64,320,64,320,3072,640);
            return;
        }
        g.blit(RenderPipelines.GUI_TEXTURED,STAR,-40,0,frame*80,0,80,96,3840,192,0xff000000|tint);
        g.blit(RenderPipelines.GUI_TEXTURED,STAR,-40,0,frame*80,96,80,96,3840,192,star.fire(ms));
    }

    void draw(GuiGraphicsExtractor g,int x,int y,int frame,int blend,long ms,boolean star){
        if(star){
            radiance(g,x,y,ms,false);
            return;
        }
        int row=region()*8+rank.ordinal();
        g.pose().pushMatrix();
        g.pose().translate(x-10,y-24);
        g.pose().scale(20f/144,44f/320);
        g.blit(RenderPipelines.GUI_TEXTURED,SHEET,40,16,frame*64,row*80,64,80,3072,3840,
            0xff000000|color(blend,ms));
        g.blit(RenderPipelines.GUI_TEXTURED,DETAIL,40,16,frame*64,row*80,64,80,3072,3840,fire(ms));
        g.pose().popMatrix();
        radiance(g,x,y,ms,false);
    }
}
