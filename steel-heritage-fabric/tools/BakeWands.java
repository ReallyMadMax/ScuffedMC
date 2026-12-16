import com.google.gson.Gson;
import steel.heritage.WandMaterial;
import steel.heritage.WandMotion;
import steel.heritage.WandSocket;
import java.awt.image.BufferedImage;
import javax.imageio.ImageIO;
import java.nio.file.*;
import java.util.*;
import static java.lang.Math.*;

/** One box list drives both the vanilla held model and the Wandcraft preview. */
class BakeWands {
    static final int SHAFT=0,TRIM=1,GRIP=2,RIM=3,GEM=4,TIP=5,BRIGHT=6;
    static final String[] SIDES={"north","east","south","west","up","down"};
    static final Gson JSON=new Gson();
    static final BufferedImage bases=image(512,512),gems=image(128,128);
    static final int W=144,H=320,FRAMES=WandMotion.FRAMES;
    static final BufferedImage staffs=image(W*5,496);
    static final BufferedImage bodies=image(W*WandMaterial.values().length,H),crystals=image(64*FRAMES,H*2);
    static final BufferedImage stars=image(80*FRAMES,576);
    static BufferedImage image(int w,int h){return new BufferedImage(w,h,BufferedImage.TYPE_INT_ARGB);}
    record Box(double x,double bottom,double z,double width,double top,double depth,int paint){
        // The shaft inlay shares the gem tint but stays on the handle.
        boolean rotating(){return bottom>=13.4 && paint>=GEM;}
    }
    private BufferedImage turns;
    final List<Box> parts=new ArrayList<>();
    final WandMaterial m;
    final boolean staff;
    BakeWands(WandMaterial m,boolean staff){this.m=m;this.staff=staff;}

    boolean divine;

    // Four horizontal rays keep the star legible throughout a full turn.
    void poleStar(){
        divine=true;
        double y=16.5;
        for(int sign:new int[]{-1,1}){
            for(int i=0;i<12;i++){
                double t=i/12., w=2.02*pow(1-t,1.35)+.09;
                double h=y+sign*(i+.5)*.23;
                parts.add(new Box(0,h-.115,0,w,h+.115,w,i<2?GEM:BRIGHT));
            }
            for(int i=0;i<8;i++){
                double r=sign*(.95+.25*i),w=1.08*pow(1-i/8.,1.5)+.08;
                int paint=i<2?GEM:BRIGHT;
                parts.add(new Box(r,y-w/2,0,.25,y+w/2,w,paint));
                parts.add(new Box(0,y-w/2,r,w,y+w/2,.25,paint));
            }
            for(int side:new int[]{-1,1}){
                for(int i=-2;i<=2;i++){
                    double r=side*(1.43+i*.11),h=y+sign*(1.39+i*.18),w=.54-.16*abs(i);
                    parts.add(new Box(r,h-.09,0,w,h+.09,w,BRIGHT));
                    parts.add(new Box(0,h-.09,r,w,h+.09,w,BRIGHT));
                }
            }
        }
    }

    void lowerStaff(){
        // Each successive section meets the previous one, even across the crooks.
        double[] offsets=switch(m){
            case Mangrove -> new double[]{0,-.5,-1.18,-1.74,-1.31,-.67,-.12,.51,.82};
            case Warped -> new double[]{0,.52,1.04,.46,-.18,-.77,-1.29,-.7,0};
            case Crimson -> new double[]{0,0,-.22,-.58,-.98,-.57,-.23,0,0};
            default -> new double[9];
        };
        for(int i=0;i<offsets.length;i++){
            double top=-2.35-i*1.45;
            double width=1.58-i*.055;
            int paint=i==0 || i==7?TRIM:i==8?RIM:SHAFT;
            if(i==7)width+=.42;
            parts.add(new Box(offsets[i],top-1.45,0,width,top,width,paint));
            if(i==3 || i==5){
                double w=width+.21;
                parts.add(new Box(offsets[i],top-.55,0,w,top-.23,w,GRIP));
            }
        }
        if(m==WandMaterial.DarkOak || m==WandMaterial.Netherite)
            for(int sign:new int[]{-1,1})
                parts.add(new Box(sign*.88,-14.15,0,.6,-12.2,.84,TRIM));
    }

    void crest(int sign,double... arc){
        for(int i=0;i<arc.length;i++){
            double y=13.15+i*.71;
            double next=arc[min(i+1,arc.length-1)];
            boolean tip=i==arc.length-1;
            double w=tip?.62:staff?1.02:.84,depth=staff?1.26:1;
            // Half steps follow the arc, with a brass ridge and a cut cap.
            parts.add(new Box(sign*arc[i],y,0,w,y+.39,depth,tip?TRIM:i==0?RIM:SHAFT));
            parts.add(new Box(sign*(arc[i]+next)*.5,y+.355,0,tip?w*.69:w,y+.755,tip?depth*.7:depth,tip?TRIM:SHAFT));
            if(!tip)for(int face:new int[]{-1,1}){
                parts.add(new Box(sign*arc[i],y,face*depth*.50,.14,y+.39,.055,TRIM));
                parts.add(new Box(sign*(arc[i]+next)*.5,y+.355,face*depth*.50,.14,y+.748,.055,TRIM));
            }
        }
    }

    void crown(){
        for(int sign:new int[]{-1,1}){
            if(staff){
                switch(m){
                    case Mangrove -> {
                        if(sign<0)crest(sign,1.6,2.25,2.93,3.26,3.17,2.75,2.3,1.78,1.13);
                        else crest(sign,1.6,2.21,2.73);
                    }
                    case Warped -> {
                        if(sign>0)crest(sign,1.6,2.34,2.9,2.9,2.5,2.53,3.06,3.59);
                        else crest(sign,1.6,2.36,2.91,2.91,2.38);
                    }
                    case Crimson -> {
                        crest(sign,1.57,2.12,2.67,2.82,2.64,2.27,2.07);
                        parts.add(new Box(sign*3.27,15.1,0,.83,16.25,1,TRIM));
                    }
                    case Netherite -> crest(sign,1.55,2.21,2.91,3.58,3.58,2.96,2.4,1.85);
                    default -> crest(sign,1.62,2.3,2.94,2.94,2.94,2.94,2.37,1.81);
                }
            }else switch(m){
                case Jungle -> {if(sign<0)crest(sign,1.6,2.15,2.69,2.82,2.46,1.98);else crest(sign,1.6,2.21,2.56);}
                case Acacia -> crest(sign,1.58,2.16,2.82,3.46);
                case Bamboo -> crest(sign,1.53,2.08,2.1);
                case PaleOak -> crest(sign,1.6,2.22,2.51,2.57,2.42,2.16);
                case Iron -> crest(sign,1.64,2.26,2.86,2.86);
                case Gold -> crest(sign,1.64,2.24,2.87,3.43,3.03,2.52);
                case Diamond -> crest(sign,1.64,2.26,2.87,3.26,2.81,2.26,1.74);
                default -> crest(sign,switch(m.setting){
                    case 1 -> new double[]{1.61,2.16,2.65,2.65,2.22};
                    case 2 -> new double[]{1.62,2.08,2.47,2.86};
                    case 3 -> new double[]{1.65,2.25,2.65,2.24};
                    default -> new double[]{1.65,2.16,2.52};
                });
            }
        }
    }

    void band(double y,double top,double width,int paint){
        parts.add(new Box(0,y,0,width,top,width,paint));
    }

    int forkStart,forkEnd;
    boolean open;
    void shape(){
        // Tapered ferrule, wrapped grip, two brass collars and an exposed shaft.
        if(staff)lowerStaff();
        else band(-3,-2.35,1.05,TRIM);
        band(-2.35,-1.85,1.65,SHAFT);
        band(-1.85,-1.42,2.05,TRIM);
        band(-1.42,-1.1,1.65,RIM);
        band(-1.1,3.2,1.5,GRIP);
        band(3.2,3.55,1.8,RIM);
        band(3.55,4,1.95,TRIM);
        band(4,8.8,1.32,SHAFT);
        band(8.8,9.13,1.65,TRIM);
        band(9.13,11.4,1.55,SHAFT);
        if(m==WandMaterial.Bamboo || m==WandMaterial.Iron || m==WandMaterial.Netherite)
            for(int i=0;i<2;i++)band(5+i*2.5,5.28+i*2.5,1.55,RIM);
        band(11.4,11.85,1.95,RIM);
        band(11.85,12.45,2.45,TRIM);

        band(13.05,13.4,3.6,TRIM);
        // Stepped filigree under the fork, with the inlay carried around both sides.
        for(int j=0;j<4;j++){
            band(12.42+j*.15,12.57+j*.15,2.60+.18*j,j==1?TRIM:SHAFT);
            for(int sign:new int[]{-1,1}){
                if(j==0)parts.add(new Box(sign*.66,4.12,sign*.46,.065,8.72,.10,TRIM));
                parts.add(new Box(sign*(.36+.15*j),11.84+j*.15,sign*1.23,.18,12.04+j*.15,.07,RIM));
            }
        }
        for(int i=0;i<7;i++)band(-1+i*.60,-.88+i*.60,1.57,RIM);
        forkStart=parts.size();
        crown();
        forkEnd=parts.size();
        // Two smaller cuts per original step, keeping the socket belt at y=15.8.
        band(13.4,13.775,1.25,GEM);
        band(13.775,14.15,1.68,GEM);
        band(14.15,14.5,2.04,GEM);
        band(14.5,14.85,2.36,GEM);
        band(14.85,15.8,2.6,GEM);
        band(15.8,16.75,2.6,GEM);
        band(16.75,17.175,2.33,BRIGHT);
        band(17.175,17.6,1.98,BRIGHT);
        band(17.6,17.99,1.60,BRIGHT);
        band(17.99,18.38,1.20,BRIGHT);
        band(18.38,18.69,.82,TIP);
        band(18.69,19,.40,TIP);
        for(int sign:new int[]{-1,1}){
            parts.add(new Box(0,5.88,sign*.66,.54,7.56,.06,TRIM));
            parts.add(new Box(0,6.32,sign*.67,.89,7.12,.07,TRIM));
            parts.add(new Box(0,6.07,sign*.71,.34,7.37,.07,GEM));
            parts.add(new Box(0,6.45,sign*.72,.66,6.99,.07,GEM));
        }
    }

    static int shade(int rgb,double light){
        int c=0xff000000;
        for(int k=0;k<24;k+=8)c|=min(255,(int)round(((rgb>>k)&255)*light))<<k;
        return c;
    }

    void texture(){
        // Sixteen material rows. Separate swatches for grain, brass, wrapping and dark edges.
        var random=new Random(m.ordinal());
        for(int x=0;x<32;x++)for(int y=0;y<32;y++){
            int v=m.ordinal()*32+y;
            double grain=.93+.12*sin(x+.72*sin(y*.23+x))+.08*random.nextDouble();
            if(m.ordinal()>=WandMaterial.Iron.ordinal())grain=.89+.19*cos((x+y*.22)*.23)+.14*(x<6?1:0);
            double edge=x==0 || x==31?.55:x<3?1.32:x>28?.72:1;
            bases.setRGB(x,v,shade(m.shaft,edge*grain));
            double glint=abs((x+y/3)%16-6)<2?.13:0;
            bases.setRGB(32+x,v,shade(m.trim,edge*(y<4?1.30:y>27?.58:.95+glint)));
            bases.setRGB(64+x,v,shade(m.grip,edge*switch((x/4+y)%8){case 0,1->.58;case 2->1.35;default->1.;}));
            bases.setRGB(96+x,v,shade(m.shaft,(y<4?.79:.50)*edge));
        }
    }

    static void crystalTexture(){
        for(int j=0;j<128;j++)for(int i=0;i<128;i++){
            double x=i*.5,y=j*.5;
            double facet=x<32?(x<y*.5?.62:x<22?1:.86):(x<64-y*.5?.91:.66);
            if(y>48 && x<y-32)facet=.55;
            if(abs(x+y-40)<4 && x<30)facet=1;
            if(x+y<28 || abs(x-16)+abs(y-18)<8)facet=1;
            if(abs(2*x-y-16)<2)facet+=.12;
            gems.setRGB(i,j,shade(0xffffff,facet));
        }
    }

    static Object display(double rx,double ry,double rz,double x,double y,double z,double s){
        return Map.of("rotation",List.of(rx,ry,rz),"translation",List.of(x,y,z),"scale",List.of(s,s,s));
    }
    static void write(Path file,Object value)throws Exception{
        Files.createDirectories(file.getParent());
        Files.writeString(file,JSON.toJson(value));
    }

    // Shared 16px enamel tiles for the raised item mounts and the preview on the dial.
    static void sockets(Path root,Object display)throws Exception{
        BakeSocketFlares.bake(root,display);
        // Unit gold pin, extended from the shaft to the back of each charm.
        var railFaces=new LinkedHashMap<String,Object>();
        for(String side:SIDES)railFaces.put(side,Map.of("texture","#gold"));
        write(root.resolve("models/item/wand_socket/rail.json"),Map.of(
            "textures",Map.of("gold","minecraft:block/gold_block","particle","#gold"),
            "display",display,"elements",List.of(Map.of("from",List.of(7.5,7.82,7.5),
                "to",List.of(8.5,8.18,8.5),"faces",railFaces))));
        write(root.resolve("items/wand_socket/rail.json"),Map.of("model",Map.of(
            "type","minecraft:model","model","steel_heritage:item/wand_socket/rail")));
        var atlas=image(128,256);
        for(var socket:WandSocket.values()){
            int u=socket.ordinal()%8*16,v=socket.ordinal()/8*16;
            int ink=socket.ink(),shine=socket.shine();
            for(int y=0;y<16;y++)for(int x=0;x<16;x++){
                int dx=min(x,15-x),dy=min(y,15-y);
                int edge=min(min(dx,dy),dx+dy-4);
                if(edge<0)continue;
                int color=switch(edge){
                    case 0 -> 0xff27172f;
                    case 1 -> x+y<15?0xffffe69f:0xffbb713a;
                    case 2 -> shade(ink,.34);
                    default -> shade(ink,.24);
                };
                if(dx>=3 && dy>=3 && socket.marked((x-3)/2,(y-3)/2))
                    color=0xff000000|(y<=7?shine:shade(ink,1.35));
                atlas.setRGB(u+x,v+y,color);
            }
            if(socket.particles()){
                // A bright glint and two trailing motes, with no enamel plate.
                for(int y=0;y<16;y++)for(int x=0;x<16;x++){
                    int d=abs(x-10)+abs(y-6);
                    int rgb=d<=1?shine:d==2 && (x==10 || y==6) || (x==5 && y==10) || (x==2 && y==8)?ink:0;
                    atlas.setRGB(u+x,v+y,rgb==0?0:rgb|0xff000000);
                }
            }
            String path="wand_socket/"+socket.id();
            if(socket.vanillaItem()!=null){
                // Inherit the vanilla sprite and its extruded edges, using the wand's hand transforms.
                write(root.resolve("models/item/"+path+"_item.json"),Map.of(
                    "parent","minecraft:item/"+socket.vanillaItem(),"display",display));
                write(root.resolve("items/"+path+"_item.json"),Map.of("model",Map.of(
                    "type","minecraft:model","model","steel_heritage:item/"+path+"_item")));
            }
            var faces=new LinkedHashMap<String,Object>();
            for(String side:SIDES){
                boolean front=side.equals("south") || side.equals("north");
                var uv=front?List.of(u/8.,v/16.,(u+16)/8.,(v+16)/16.)
                    :side.equals("up") || side.equals("down")?List.of(u/8.,v/16.,(u+16)/8.,(v+1)/16.)
                    :List.of(u/8.,v/16.,(u+1)/8.,(v+16)/16.);
                faces.put(side,Map.of("texture","#enamel","uv",uv));
            }
            var plate=Map.of("from",List.of(7.5,7.5,7.94),"to",List.of(8.5,8.5,8.06),
                "light_emission",13,"shade",false,"faces",faces);
            Object model=Map.of("textures",Map.of("enamel","steel_heritage:item/wand_sockets","particle","#enamel"),
                "gui_light","front","display",display,"elements",List.of(plate));
            if(socket.charmTexture()!=null){
                model=socket==WandSocket.Homing
                    ?Map.of("parent","minecraft:block/target","display",display)
                    :Map.of("parent","minecraft:item/generated","display",display,
                        "textures",Map.of("layer0",socket.charmTexture()));
            }
            if(socket==WandSocket.Echo)
                model=Map.of("parent","minecraft:block/repeater_2tick_on","display",display);
            if(socket==WandSocket.Reach){
                // Crossed fins sample the same 16 x 5 strip as the projectile entity.
                var side=Map.of("texture","#arrow","uv",List.of(0,0,8,2.5));
                var back=Map.of("texture","#arrow","uv",List.of(8,0,0,2.5));
                model=Map.of("textures",Map.of("arrow","steel_heritage:item/wand_projectile","particle","#arrow"),
                    "display",display,"elements",List.of(
                        Map.of("from",List.of(0,5.5,8),"to",List.of(16,10.5,8),"faces",Map.of("south",side,"north",back)),
                        Map.of("from",List.of(0,8,5.5),"to",List.of(16,8,10.5),"faces",Map.of("up",side,"down",side))));
            }
            write(root.resolve("models/item/"+path+".json"),model);
            write(root.resolve("items/"+path+".json"),Map.of("model",Map.of(
                "type","minecraft:model","model","steel_heritage:item/"+path)));
        }
        ImageIO.write(atlas,"png",root.resolve("textures/item/wand_sockets.png").toFile());
    }

    void model(Path root)throws Exception{
        var handle=new ArrayList<Object>();
        var crystal=new ArrayList<Object>();
        for(var b:parts){
            double u=b.paint,v=m.ordinal();
            boolean gem=b.paint>=GEM;
            var faces=new LinkedHashMap<String,Object>();
            for(String side:SIDES){
                var face=new LinkedHashMap<String,Object>();
                face.put("texture",gem?"#gem":"#base");
                if(divine)face.put("uv",List.of(0,2,16,7));
                else face.put("uv",gem?List.of(0,0,16,16):List.of(u,v,u+1,v+1));
                if(b.paint==GEM || b.paint==BRIGHT)face.put("tintindex",b.paint==GEM?0:1);
                faces.put(side,face);
            }
            var element=new LinkedHashMap<String,Object>();
            element.put("from",List.of(8+b.x-b.width/2,b.bottom,8+b.z-b.depth/2));
            element.put("to",List.of(8+b.x+b.width/2,b.top,8+b.z+b.depth/2));
            element.put("faces",faces);
            if(gem){element.put("light_emission",15);element.put("shade",false);}
            (b.rotating()?crystal:handle).add(element);
        }
        var display=Map.of(
            "gui",display(8,22,-40,0,0,0,.83),
            "ground",display(0,0,-35,0,3,0,.44),
            "fixed",display(0,180,0,0,0,0,.68),
            "thirdperson_righthand",display(52,0,0,0,3.4,4.2,.86),
            "thirdperson_lefthand",display(52,0,0,0,3.4,4.2,.86),
            "firstperson_righthand",display(0,-28,14,-.45,2.9,.5,.67),
            "firstperson_lefthand",display(0,28,-14,-.45,2.9,.5,.67));
        if(!divine && m==WandMaterial.Oak){sockets(root,display);BakeGemCuts.bake(root,display,parts);
            BakeFamiliars.bake(root,display);}
        String path="wand/"+m.id+(staff?"_staff":"");
        var textures=Map.of("base","steel_heritage:item/wand_bases","gem","steel_heritage:item/wand_gems","particle","#base");
        if(divine){
            write(root.resolve("models/item/wand/divine.json"),Map.of("textures",textures,
                "gui_light","front","display",display,"elements",crystal));
            return;
        }
        write(root.resolve("models/item/"+path+".json"),Map.of("textures",textures,
            "gui_light","front","display",display,"elements",handle));
        if(m==WandMaterial.Oak)
            write(root.resolve("models/item/wand/crystal.json"),Map.of("textures",textures,
                "gui_light","front","display",display,"elements",crystal));
        var tints=List.of(Map.of("type","minecraft:custom_model_data","default",0xe6e1ff),
            Map.of("type","minecraft:custom_model_data","index",1,"default",0xfffaff));
        write(root.resolve("items/"+path+"_unique.json"),Map.of("model",Map.of(
            "type","minecraft:model","model","steel_heritage:item/"+path,"tints",tints)));
        var bare=new ArrayList<>(handle);
        bare.subList(forkStart,forkEnd).clear();
        write(root.resolve("models/item/"+path+"_open.json"),Map.of("textures",textures,
            "gui_light","front","display",display,"elements",bare));
        write(root.resolve("items/"+path+"_pair_unique.json"),Map.of("model",Map.of(
            "type","minecraft:model","model","steel_heritage:item/"+path+"_open","tints",tints)));
        for(String crown:List.of("crystal","divine"))
            write(root.resolve("items/"+path+(crown.equals("crystal")?"":"_"+crown)+".json"),Map.of("model",Map.of("type","minecraft:composite","models",List.of(
            Map.of("type","minecraft:model","model","steel_heritage:item/"+path,"tints",tints),
            Map.of("type","minecraft:model","model","steel_heritage:item/wand/"+crown,"tints",tints)))));
    }

    // The handle and its inset share a turn. The crown spins independently.
    int reliefRow=-1;
    void preview(int f,boolean rotating){
        double angle=.32+2*PI*f/FRAMES,cs=cos(angle),sn=sin(angle);
        var boxes=parts.stream().filter(b->b.rotating()==rotating).toList();
        double tilt=.21,ct=cos(tilt),st=sin(tilt);
        double[] dir={-sn*ct,st,cs*ct};
        // The gem occupies the central 32 columns. Render them directly at 2x.
        int height=rotating?96:staff?staffs.getHeight():H;
        int width=divine?80:rotating?64:W;
        for(int py=0;py<height;py++)for(int px=0;px<width;px++){
            double u=(px+.5-width/2)/13.2;
            double v=(H/2-py-.5)/13.2;
            double[] origin={cs*u+sn*st*v,8+ct*v,sn*u-cs*st*v};
            double best=-100;
            int color=0,paint=-1,side=0,owner=0;
            double cutS=0,cutY=0,cutLight=0,slope=0;
            boolean bevel=false;
            for(Box b:boxes){
                if(abs(origin[1]-(b.bottom+b.top)/2)>(b.top-b.bottom)/2+1.2)continue;
                double near=100,far=-100;
                int face=0;
                for(int i=0;i<3;i++){
                    double center=i==0?b.x:i==1?(b.top+b.bottom)/2:b.z;
                    double half=(i==0?b.width:i==1?b.top-b.bottom:b.depth)/2;
                    double mid=(center-origin[i])/dir[i],radius=half/abs(dir[i]);
                    if(mid+radius<near){near=mid+radius;face=i;}
                    far=max(far,mid-radius);
                }
                if(near<far || near<=best)continue;
                best=near;
                double x=origin[0]+best*dir[0]-b.x,z=origin[2]+best*dir[2]-b.z;
                double s=face==0?z/b.depth+.5:x/b.width+.5;
                double t=face==1?z/b.depth+.5:(b.top-origin[1]-best*dir[1])/(b.top-b.bottom);
                if(divine)t=(2+5*t)/16;
                int i=clamp((int)(s*32),0,31),j=clamp((int)(t*32),0,31);
                paint=b.paint;
                if(reliefRow>=0){
                    color=shade(paint,face==1?1.13:face==0?.91:1);
                    continue;
                }
                if(divine)owner=BakeGemCuts.starOwner(b);
                side=face==0?(dir[0]<0?2:3):(dir[2]<0?0:1);
                int rgb=paint>=GEM?gems.getRGB(clamp((int)(s*128),0,127),clamp((int)(t*128),0,127)):bases.getRGB(paint*32+i,m.ordinal()*32+j);
                double light=face==1?1.16:face==0?.83+.29*cs*signum(sn):.83-.29*sn*signum(cs);
                color=shade(rgb,paint>=GEM?.7+.45*light:light);
                bevel=b.x!=0 && face==0;
                cutS=bevel?z/2.6+.5:s;
                cutY=face!=1 && (b.x==0 || bevel)?origin[1]+best*dir[1]:0;
                slope=face==0?-dir[2]/abs(dir[0]):-dir[0]/abs(dir[2]);
                cutLight=.7+.45*light;
            }
            if(paint<0)continue;
            if(reliefRow>=0){
                if(paint>BRIGHT && py>=16)BakeGemCuts.detail.setRGB(f*64+px,reliefRow*80+py-16,color);
                continue;
            }
            if(divine){
                int row=py+(paint==BRIGHT?96:0);
                stars.setRGB(f*80+px,row,color);
                stars.setRGB(f*80+px,row+192*(owner+1),color);
                continue;
            }
            if(rotating && paint!=TIP)BakeGemCuts.project(f,px,py,cutS,cutY,cutLight,bevel,slope,side);
            if(!rotating && paint!=GEM){
                int row=staff?m.staffIndex():m.ordinal();
                turns.setRGB(f%24*W+px,f/24*height+py,color);
                if(!open && f==0)(staff?staffs:bodies).setRGB(row*W+px,py,color);
            }
            else if(!rotating){
                if(m==WandMaterial.Oak && !staff)
                    crystals.setRGB(f*64+px-(W-64)/2,py,color);
            }else crystals.setRGB(f*64+px,py+(paint==TIP?H:0),color);
        }
    }

    void turntable(Path root)throws Exception{
        turns=image(W*24,(staff?staffs.getHeight():H)*2);
        for(int f=0;f<FRAMES;f++)preview(f,false);
        ImageIO.write(turns,"png",root.resolve("textures/gui/turn/"+m.id+(staff?"_staff":"")+".png").toFile());
        // Two Unique runes fill all eight cells, so the handle has no rotating sockets.
        open=true;
        parts.subList(forkStart,forkEnd).clear();
        turns=image(W,staff?496:H);
        preview(0,false);
        ImageIO.write(turns,"png",root.resolve("textures/gui/turn/"+m.id+(staff?"_staff":"")+"_open.png").toFile());
        turns=null;
    }

    public static void main(String[] args)throws Exception{
        var root=Path.of(args[0]);
        Files.createDirectories(root.resolve("textures/item"));
        Files.createDirectories(root.resolve("textures/gui/turn"));
        crystalTexture();
        var star=new BakeWands(WandMaterial.Oak,false);
        star.poleStar();
        star.model(root);
        for(int frame=0;frame<FRAMES;frame++)star.preview(frame,true);
        ImageIO.write(stars,"png",root.resolve("textures/gui/wand_stars.png").toFile());
        for(var material:WandMaterial.values()){
            var wand=new BakeWands(material,false);
            wand.shape();
            wand.texture();
            wand.model(root);
            wand.turntable(root);
            if(material.staffIndex()>=0){
                var longForm=new BakeWands(material,true);
                longForm.shape();
                longForm.model(root);
                longForm.turntable(root);
            }
            if(material==WandMaterial.Oak)for(int frame=0;frame<FRAMES;frame++)wand.preview(frame,true);
        }
        ImageIO.write(bases,"png",root.resolve("textures/item/wand_bases.png").toFile());
        ImageIO.write(gems,"png",root.resolve("textures/item/wand_gems.png").toFile());
        ImageIO.write(staffs,"png",root.resolve("textures/gui/wand_staffs.png").toFile());
        ImageIO.write(bodies,"png",root.resolve("textures/gui/wand_bases.png").toFile());
        BakeGemCuts.save(root);
        ImageIO.write(crystals,"png",root.resolve("textures/gui/wand_gems.png").toFile());
    }
}
