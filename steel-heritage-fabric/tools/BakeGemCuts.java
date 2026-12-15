import java.awt.image.BufferedImage;
import java.nio.file.Path;
import java.util.*;
import javax.imageio.ImageIO;
import static java.lang.Math.*;

/** Project the same enamel and fracture masks through the existing wand camera.
 * Six regions cover all possible sections of one-, two- and three-element gems. */
final class BakeGemCuts {
    static final double[] TOP={18.38,18.38,15.8,18.38,16.75,14.85};
    static final double[] BASE={13.4,15.8,13.4,16.75,14.85,13.4};
    static final int[] INDEX={0,0,1,0,1,2};
    static final int[] INK={0x403448,0x55ff55,0x5fa5ff,0xc67bff,0xffaa00,0xffffff,0x55ffff,0xffe19b};
    static final BufferedImage surface=BakeWands.image(64,1024);
    static final BufferedImage body=BakeWands.image(3072,3840),detail=BakeWands.image(3072,3840);

    static void texture(){
        for(int rank=0;rank<8;rank++)for(int y=0;y<64;y++)for(int x=0;x<64;x++){
            double d=abs(x-31.5),edge=31.5-d;
            double light=(.66+.059*rank)*(edge<5?.56:x<20?.97:x>44?.74:.86);
            if(x+y<38 || abs(x+y-64)<4+rank*.6)light*=1.3;
            if(y>48 && x>26)light*=.68;
            if(abs(x+y-52)<1.5)light+=.13;
            int color=0;
            if(rank<3){
                double crack=22+y/3.+abs(y%20-10)*.65;
                if(abs(x-crack)<(rank==0?2.2:1.2) && y<58-16*rank || rank==0 && abs(x+y-64)<1.6 && y>28)
                    color=0x372f46;
            }
            if(rank==5){
                // White mask takes the bound element's emissive tint at render time.
                double dy=abs(y-31.5);
                double diamond=abs(d+dy*.72-12);
                double vein=abs(dy-9.5-d*.42);
                if(vein<2.2 || edge<1.6 || diamond<1.9)color=0xffffff;
                if(d<1.5 && dy<25 || d<7 && dy<1.5 || d+dy*.65<5)color=0xffffff;
                if(vein<5 || diamond<4)light*=1.32;
            }else if(rank>0 && rank!=4){
                double seam=y-44+edge/3;
                if(seam>=0 && seam<3+rank*.7)color=INK[rank];
                if(rank>=2 && edge<3)color=INK[rank];
                if(rank>=3 && abs(y-14-edge/3)<2.6)color=INK[rank];
                if(rank>=4 && abs(d+abs(y-31.5)-14)<=1.7)color=0xfff1bf;
                if(rank>=5 && (d<3 && abs(y-32)<12 || d<9 && abs(y-32)<3))color=0xffffff;
                if(rank>=6 && (y<3 || y>60 || abs(edge-8)<1))color=0xf2ffff;
                if(rank==7 && abs(y-10-edge/2)<3)color=java.awt.Color.HSBtoRGB(x/64f,.65f,1)&0xffffff;
            }
            surface.setRGB(x,rank*128+y,BakeWands.shade(0xffffff,light));
            if(color!=0)surface.setRGB(x,rank*128+64+y,0xff000000|color);
        }
    }

    static void project(int frame,int px,int py,double s,double height,double light,boolean bevel){
        if(height<13.4 || height>=18.38)return;
        // Crop empty space so all 48 regions fit below the 4096 texture limit.
        if(py<16 || py>=96)throw new IllegalStateException("Gem outside preview tile");
        for(int region=0;region<6;region++){
            if(height>=TOP[region] || height<BASE[region])continue;
            int u=clamp((int)(64*s),0,63);
            int v=clamp((int)(64*(TOP[region]-height)/(TOP[region]-BASE[region])),0,63);
            for(int rank=0;rank<8;rank++){
                if(bevel && rank!=5)continue;
                int x=frame*64+px,y=(region*8+rank)*80+py-16;
                body.setRGB(x,y,BakeWands.shade(surface.getRGB(u,rank*128+v),light));
                detail.setRGB(x,y,surface.getRGB(u,rank*128+64+v));
            }
        }
    }

    static void model(Path root,Object display,String name,List<Object> parts,String texture,int index)throws Exception{
        String path="gem_cut/"+name;
        BakeWands.write(root.resolve("models/item/"+path+".json"),Map.of("display",display,
            "textures",Map.of("cut","steel_heritage:item/"+texture,"particle","#cut"),"elements",parts));
        var tints=List.of(Map.of("type","minecraft:custom_model_data","index",index+2,"default",0xffffff),
            Map.of("type","minecraft:custom_model_data","index",5,"default",0xffffff));
        BakeWands.write(root.resolve("items/"+path+".json"),Map.of("model",Map.of(
            "type","minecraft:model","model","steel_heritage:item/"+path,"tints",tints)));
    }

    static void bake(Path root,Object display,List<BakeWands.Box> boxes)throws Exception{
        texture();
        for(int region=0;region<6;region++)for(int rank=0;rank<8;rank++){
            var parts=new ArrayList<Object>();
            double height=TOP[region]-BASE[region];
            for(var box:boxes){
                if(!box.rotating() || box.paint()==BakeWands.TIP || (box.x()!=0 && rank!=5))continue;
                double low=max(box.bottom(),BASE[region]),high=min(box.top(),TOP[region]);
                if(high<=low)continue;
                for(int pass=0;pass<2;pass++){
                    double size=box.width()/2+.012+.012*pass;
                    double v=2*rank+pass;
                    if(box.x()!=0){
                        // Continue the main face's engraving across each raised bevel.
                        double x=8+box.x()+copySign(size,box.x());
                        double span=7.9*box.depth()/2.6;
                        var uv=List.of(8-span,v+(TOP[region]-high)/height,8+span,v+(TOP[region]-low)/height);
                        var face=Map.of("texture","#cut","uv",uv,"tintindex",pass);
                        parts.add(Map.of("from",List.of(x,low,8-box.depth()/2),"to",List.of(x,high,8+box.depth()/2),
                            "faces",Map.of(box.x()>0?"east":"west",face),"light_emission",15,"shade",false));
                        continue;
                    }
                    var uv=List.of(.1,v+(TOP[region]-high)/height,15.9,v+(TOP[region]-low)/height);
                    var faces=new LinkedHashMap<String,Object>();
                    for(String side:List.of("north","south","east","west"))
                        faces.put(side,pass==0 || rank==5?Map.of("texture","#cut","uv",uv,"tintindex",pass):Map.of("texture","#cut","uv",uv));
                    parts.add(Map.of("from",List.of(8-size,low,8-size),"to",List.of(8+size,high,8+size),
                        "faces",faces,"light_emission",15,"shade",false));
                }
            }
            model(root,display,region+"_"+rank,parts,"gem_cuts",INDEX[region]);
        }
        var star=BakeWands.image(32,32);
        for(int y=0;y<32;y++)for(int x=0;x<32;x++){
            double a=abs(x-15.5),b=abs(y-15.5);
            if((a+1)*(b+1)<27)star.setRGB(x,y,a+b<7?0xffffffff:0xffffe7ab);
        }
        var halo=BakeWands.image(128,128);
        for(int y=0;y<128;y++)for(int x=0;x<128;x++){
            double u=(x-63.5)/64,v=(y-63.5)/64,r=hypot(u,v);
            double a=exp(-5.3*r*r)*pow(max(0,1-r*r),2);
            halo.setRGB(x,y,(int)round(255*a)<<24|0xffffff);
        }
        // An open, segmented sun dial. Leave the central facets unobscured.
        var dial=BakeWands.image(128,128);
        for(int y=0;y<128;y++)for(int x=0;x<128;x++){
            double dx=x-63.5,dy=y-63.5,r=hypot(dx,dy),a=atan2(dy,dx);
            double spoke=abs(IEEEremainder(a,PI/4))*r;
            double tick=abs(IEEEremainder(a,PI/16))*r;
            double arc=abs(IEEEremainder(a,PI/2));
            double jewel=abs(r-52)+spoke*1.7;
            int alpha=jewel<5?255:
                (abs(r-52)<.95 && spoke>6)?215:
                (abs(r-48)<.7 && arc>.21 && arc<.57)?172:
                (tick<.92 && r>55 && r<(spoke<1?63:58))?224:0;
            if(alpha!=0)dial.setRGB(x,y,alpha<<24|0xffffff);
        }
        var ember=BakeWands.image(16,16);
        for(int y=0;y<16;y++)for(int x=0;x<16;x++)
            if(abs(x-7.5)+abs(y-7.5)<8)ember.setRGB(x,y,0xffffffff);
        var face=Map.of("texture","#cut","uv",List.of(0,0,16,16),"tintindex",1);
        for(var sprite:Map.of("dial",dial,"halo",halo,"ember",ember,"star",star).entrySet()){
            String name=sprite.getKey();
            model(root,display,name,List.of(Map.of("from",List.of(7.5,7.5,8),"to",List.of(8.5,8.5,8),
                "faces",Map.of("south",face,"north",face),"light_emission",15,"shade",false)),"gem_"+name,0);
            ImageIO.write(sprite.getValue(),"png",root.resolve("textures/item/gem_"+name+".png").toFile());
        }
        ImageIO.write(surface,"png",root.resolve("textures/item/gem_cuts.png").toFile());
    }

    static void save(Path root)throws Exception{
        ImageIO.write(body,"png",root.resolve("textures/gui/gem_cuts.png").toFile());
        ImageIO.write(detail,"png",root.resolve("textures/gui/gem_detail.png").toFile());
    }
}
