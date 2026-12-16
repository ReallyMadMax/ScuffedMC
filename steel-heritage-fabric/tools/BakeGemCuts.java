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

    private static final int PATTERNS=steel.heritage.GemFinish.PATTERNS;
    private static final BufferedImage wear=BakeWands.image(3072,3*PATTERNS*80);

    static void texture(){
        for(int rank=0;rank<8;rank++)for(int y=0;y<64;y++)for(int x=0;x<64;x++){
            double d=abs(x-31.5),edge=31.5-d;
            // Common shares Uncommon's faceted surface. Its damage is carved
            // into the model, so leave the painted crack and trim to higher ranks.
            int finish=max(1,rank);
            double light=(.66+.059*finish)*(edge<5?.56:x<20?.97:x>44?.74:.86);
            if(x+y<38 || abs(x+y-64)<4+finish*.6)light*=1.3;
            if(y>48 && x>26)light*=.68;
            if(abs(x+y-52)<1.5)light+=.13;
            int color=0;
            if(rank==5){
                // White mask takes the bound element's emissive tint at render time.
                double dy=abs(y-31.5);
                double diamond=abs(d+dy*.72-12);
                double vein=abs(dy-9.5-d*.42);
                if(vein<2.2 || edge<1.6 || diamond<1.9)color=0xffffff;
                if(d<1.5 && dy<25 || d<7 && dy<1.5 || d+dy*.65<5)color=0xffffff;
                if(vein<5 || diamond<4)light*=1.32;
            }else if(rank>=6){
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

    // Both halves use exactly the same stepped boundary in model and preview space.
    private static final int[] EDGE={0,1,2,1,-1,-2,-1,1,0,-1,0};
    private static double seam(int column){return BASE[1]+.16*EDGE[column];}

    // Derive the wear grid from the actual crystal bands. Only the broad
    // equator needs extra rows. Its stepped two-colour joint stays intact.
    private record Row(double lo,double hi,int cells,boolean joint){}
    private static final List<Row> ROWS=new ArrayList<>();
    private static void grid(List<BakeWands.Box> boxes){
        ROWS.clear();
        double step=boxes.stream().filter(b->b.rotating() && b.x()==0 && b.paint()!=BakeWands.TIP && b.width()!=2.6)
            .mapToDouble(b->b.top()-b.bottom()).average().orElseThrow();
        for(var b:boxes){
            if(!b.rotating() || b.x()!=0 || b.paint()==BakeWands.TIP)continue;
            int n=(int)round(b.width()/step);
            if(b.width()!=2.6){
                ROWS.add(new Row(b.bottom(),b.top(),n,false));
                continue;
            }
            double low=b.top()==BASE[1]?b.bottom():seam(2);
            double high=b.top()==BASE[1]?seam(5):b.top();
            double middle=(low+high)/2;
            ROWS.add(new Row(low,middle,n,false));
            ROWS.add(new Row(middle,high,n,false));
            if(b.top()==BASE[1])ROWS.add(new Row(high,seam(2),EDGE.length,true));
        }
    }
    private static int rowAt(double height){
        for(int i=0;i<ROWS.size();i++)if(height>=ROWS.get(i).lo && height<ROWS.get(i).hi)return i;
        throw new IllegalArgumentException("Outside gem: "+height);
    }

    // Damage is measured in whole cells. Each fault is a connected staircase,
    // with short, isolated dents on the other faces.
    private record Wear(int mask,int shift,int drift,int[] dents,int[] corners){
        static Wear generate(int id){
            var random=new SplittableRandom(0x43484950L+id);
            int[] dents={8,3,2,9,4,8};
            int[] corners={2,9,4,7,1,10};
            if(id!=0){
                for(int i=0;i<dents.length;i++){
                    dents[i]+=random.nextInt(-1,2);
                    corners[i]+=random.nextInt(-1,2);
                }
            }
            return new Wear(id%4,id==0?0:random.nextInt(-1,2),id==0?0:random.nextInt(-1,2),dents,corners);
        }
        int recess(int row,int col,int side){
            var band=ROWS.get(row);
            if(band.joint || band.cells<4)return 0;
            int n=band.cells;
            side^=mask;
            if(side<2){
                int i=(side==0?row:ROWS.size()-1-row)-1-drift;
                int x=(side==0?col:n-1-col)-clamp(n/2+shift,1,n-2);
                // Widen along the existing staircase, keeping its deep point.
                if(i>=0 && i<=3){
                    int left=switch(i){case 1,2 -> -1; default -> 0;};
                    int right=i==2?0:1;
                    if(x>=left && x<=right)return i==1 && x==0 && n>=5?2:1;
                }
            }
            int first=side<2?side:2*(side-1);
            for(int j=first;j<first+(side<2?1:2);j++){
                int center=clamp(n/2+((j&1)==0?-1:1)+shift,1,n-2);
                if(row!=dents[j] && row!=adjacent(dents[j]))continue;
                if(col==center)return row==dents[j] && n>=6?2:1;
                if(n>=5 && col==center+((j&1)==0?1:-1))return 1;
            }
            return 0;
        }
    }

    // Extend chips one band toward the waist, turning back at the seam.
    private static int adjacent(int row){
        int dir=row<ROWS.size()/2?1:-1;
        return ROWS.get(row+dir).joint?row-dir:row+dir;
    }

    static Map<String,Object> facet(double u,double v,double w,double t,int tint){
        return Map.of("texture","#cut","uv",List.of(u,v,w,t),"tintindex",tint);
    }
    static void block(List<Object> parts,double x,double y,double z,double X,double Y,double Z,Map<String,Object> faces){
        parts.add(Map.of("from",List.of(8+x,y,8+z),"to",List.of(8+X,Y,8+Z),
            "faces",faces,"light_emission",15,"shade",false));
    }

    // The swatches are multiplied by the element tint. Distinguish walls
    // facing the key light from the opposite wall and the deepest floor.
    private static final double[] SHADE={.47,.61,.96,1.0};
    private static final Wear[] PATINA=java.util.stream.IntStream.range(0,PATTERNS)
        .mapToObj(Wear::generate).toArray(Wear[]::new);
    private static int wallShade(int side){return side==0 || side==3?2:1;}
    private static int inside(int side,int depth,int along,int n){
        if(depth>min(along,n-1-along))return wallShade(side);
        return depth>=2?0:1;
    }

    private static boolean solid(Wear pattern,int row,int x,int z){
        var band=ROWS.get(row);
        if(band.joint)return true;
        int last=band.cells-1;
        if(z<pattern.recess(row,x,0) || last-z<pattern.recess(row,x,1)
            || x<pattern.recess(row,z,2) || last-x<pattern.recess(row,z,3))return false;
        if(last>=3 && (x==0 || x==last) && (z==0 || z==last)){
            int corner=(x==0?0:1)+(z==0?0:2);
            for(int i=0;i<pattern.corners.length;i++)
                if(((i%4)^pattern.mask)==corner &&
                    (pattern.corners[i]==row || adjacent(pattern.corners[i])==row))return false;
        }
        return true;
    }

    // Merge contiguous runs into solid cuboids. UVs stay anchored to the uncut
    // facet. Recesses sample different values of the element's own tint.
    private static void slab(List<Object> parts,double r,double y,double top,int region,boolean waist,Wear pattern){
        double mid=(y+top)/2;
        int row=rowAt(mid),n=ROWS.get(row).cells;
        boolean[][] cells=new boolean[n][n];
        for(int z=0;z<n;z++)for(int x=0;x<n;x++){
            int col=min(x,n-1-x)<min(z,n-1-z)?z:x;
            cells[z][x]=solid(pattern,row,x,z) && (!waist || (mid>=seam(col))==(region==1));
        }
        double h=TOP[region]-BASE[region];
        double v=clamp((TOP[region]-top)/h,.01,.98),t=clamp((TOP[region]-y)/h,v+.005,.99);
        for(int z=0;z<n;z++)for(int x=0;x<n;x++){
            if(!cells[z][x])continue;
            int end=x+1;
            while(end<n && cells[z][end])end++;
            int back=z+1;
            rows:while(back<n){
                for(int i=x;i<end;i++)if(!cells[back][i])break rows;
                back++;
            }
            for(int k=z;k<back;k++)Arrays.fill(cells[k],x,end,false);
            var faces=new HashMap<String,Object>();
            faces.put("up",facet(13,1.2,15,1.8,0));
            faces.put("down",facet(5,1.2,7,1.8,0));
            for(int side=0;side<4;side++){
                int inset=switch(side){case 0->z;case 1->n-back;case 2->x;default->n-end;};
                int l=side<2?x:z,u=side<2?end:back;
                int swatch=1+4*inside(side,inset,(l+u-1)/2,n);
                faces.put(switch(side){case 0->"north";case 1->"south";case 2->"west";default->"east";},
                    inset==0?facet(.1+15.8*l/n,v,.1+15.8*u/n,t,0):facet(swatch,1.2,swatch+2,1.8,0));
            }
            block(parts,r*(x*2./n-1),y,r*(z*2./n-1),r*(end*2./n-1),top,r*(back*2./n-1),faces);
        }
    }

    static void carve(List<Object> parts,BakeWands.Box b,int region,boolean flat,Wear pattern){
        boolean waist=!flat && b.width()==2.6 && (region==1 || region==2);
        double lo=waist?b.bottom():max(b.bottom(),BASE[region]);
        double hi=waist?b.top():min(b.top(),TOP[region]);
        if(hi<=lo)return;
        var levels=new TreeSet<Double>(List.of(hi));
        for(Row row:ROWS)if(row.hi>lo && row.hi<hi)levels.add(row.hi);
        if(waist)for(int col=0;col<EDGE.length;col++)if(seam(col)>lo && seam(col)<hi)levels.add(seam(col));
        for(double top:levels){
            boolean joint=ROWS.get(rowAt((lo+top)/2)).joint;
            if(!waist || joint || (region==1)==(lo>=BASE[1]))
                slab(parts,b.width()/2+.012,lo,top,region,waist && joint,pattern);
            lo=top;
        }
    }

    // Keep each equatorial spike intact. Opposite axes alternate on a double
    // star, and the four floating points form a checkerboard from either side.
    static int starOwner(BakeWands.Box b){
        double dy=(b.top()+b.bottom())/2-16.5;
        if(abs(dy)<.001)return b.x()!=0?0:1;
        if(b.x()!=0 || b.z()!=0)return (b.x()+b.z())*dy>0?0:1;
        return dy>0?0:1;
    }

    static void starHalf(List<Object> parts,int region,boolean paired){
        var star=new BakeWands(steel.heritage.WandMaterial.Oak,false);
        star.poleStar();
        // The widest horizontal ray is 1.16 tall. Continue only the star's
        // central voxel to the underside of that ray, then switch materials.
        for(var b:star.parts){
            if(paired){
                if(starOwner(b)!=region-1)continue;
            }else if(region==1?b.top()<=16.5:b.bottom()>=16.5)continue;
            var face=facet(0,2,16,7,b.paint()==BakeWands.GEM?0:1);
            double scale=region==2 && b.top()<=16.5?.85:1;
            double low=15.8+(b.bottom()-16.5)*scale,high=15.8+(b.top()-16.5)*scale;
            if(!paired && b.x()==0 && b.z()==0){
                if(abs(b.bottom()-16.5)<.001)low=15.8-.58;
                if(abs(b.top()-16.5)<.001)high=15.8+.58;
            }
            block(parts,b.x()-b.width()/2,low,b.z()-b.depth()/2,
                b.x()+b.width()/2,high,b.z()+b.depth()/2,
                Map.of("north",face,"south",face,"east",face,"west",face,"up",face,"down",face));
        }
    }

    static void project(int frame,int px,int py,double s,double height,double light,boolean bevel,double slope,int side){
        if(height<13.4 || height>=18.38)return;
        // Crop empty space so all 48 regions fit below the 4096 texture limit.
        if(py<16 || py>=96)throw new IllegalStateException("Gem outside preview tile");
        for(int region=0;region<6;region++){
            double split=seam(clamp((int)(s*EDGE.length),0,EDGE.length-1));
            if(height>=(region==2?split:TOP[region]) || height<(region==1?split:BASE[region]))continue;
            int u=clamp((int)(64*s),0,63);
            int v=clamp((int)(64*(TOP[region]-height)/(TOP[region]-BASE[region])),0,63);
            for(int rank=0;rank<8;rank++){
                if(bevel && rank!=5)continue;
                int x=frame*64+px,y=(region*8+rank)*80+py-16;
                body.setRGB(x,y,BakeWands.shade(surface.getRGB(u,rank*128+v),light));
                if(rank==0){
                    int row=rowAt(height),n=ROWS.get(row).cells;
                    int col=clamp((int)(n*s),0,n-1);
                    for(int id=0;id<(region<3?PATTERNS:1);id++){
                        Wear pattern=PATINA[id];
                        int depth=pattern.recess(row,col,side);
                        int pixel=body.getRGB(x,y);
                        if(depth>0){
                            int sample=clamp((int)(n*s+slope*depth),0,n-1);
                            int wall=side<2?(slope>0?2:3):(slope>0?0:1);
                            double value=SHADE[pattern.recess(row,sample,side)<depth?wallShade(wall):inside(side,depth,col,n)];
                            pixel=BakeWands.shade(0xffffff,light*value);
                        }else if(!solid(pattern,row,side<2?col:side==2?0:n-1,side>=2?col:side==0?0:n-1)){
                            pixel=BakeWands.shade(0xffffff,light*SHADE[1]);
                        }
                        if(region<3)wear.setRGB(x,(region*PATTERNS+id)*80+py-16,pixel);
                        else body.setRGB(x,y,pixel);
                    }
                }else if(rank>4)detail.setRGB(x,y,surface.getRGB(u,rank*128+64+v));
            }
        }
    }

    // Each tile wraps around all four faces. The bench and the item use the same boxes.
    private static final class Relief {
        static final int[][] INKS={null,
            {0x155345,0x228359,0x59ce73,0xa6ff88,0xeaffcb},
            {0x162e69,0x2753ac,0x488cea,0x7ad8ff,0xe1fcff},
            {0x411e6d,0x6d35b5,0xa563ee,0xe1a3ff,0xffe8ff},
            {0x632511,0x963e10,0xca6912,0xf8a71b,0xffce55,0xfff0a2}};
        static final BufferedImage palette=BakeWands.image(64,64);
        static final Map<Integer,Object> faces=new LinkedHashMap<>();
        final List<BakeWands.Box> tiles=new ArrayList<>();
        final int rank,region;
        final int[] ink;
        Relief(int region,int rank){
            this.region=region;
            this.rank=rank;
            ink=INKS[rank];
            if(rank==4){
                if(INDEX[region]==0)crown();
                else for(int i=-8;i<=8;i++)tile((i-.5)*.14,-1.03+.03*abs(i),.14,.16,1.13,1.39,ink[abs(i)%3+3]);
            }else for(int d:new int[]{-1,1}){
                if(region!=0 && (d>0?INDEX[region]!=0:INDEX[region]==0))continue;
                if(rank==3)teeth(d);
                else for(int side:new int[]{-1,1})corner(d,side);
            }
        }
        void tile(double x,double y,double w,double h,double inner,double outer,int color){
            double a=x+w/2,b=(outer+inner)/2;
            for(int i=0;i<4;i++){
                tiles.add(new BakeWands.Box(a,15.8+y,b,w,15.8+y+h,outer-inner,color));
                double swap=a;a=b;b=-swap;
                swap=w;w=outer-inner;outer=inner+swap;
            }
        }
        void corner(int d,int side){
            var cells=new LinkedHashMap<Integer,Integer>();
            if(rank==1){
                for(int i=0;i<3;i++)for(int j=1;j<4-i;j++)cells.put(10*i+j,j==1?0:i==0?2:3);
                cells.put(4,3);cells.put(12,4);
            }else{
                for(int i=0;i<6;i++){
                    int k=i*10+(i>=4?1:0);
                    cells.put(k,0);cells.put(k+1,2);cells.put(k+2,i==5?4:3);
                }
                for(int i=0;i<3;i++)for(int j=3;j<6-i;j++)cells.put(10*i+j,i==1&&j==4?4:i==0?3:2);
                cells.put(44,2);cells.put(6,4);
            }
            cells.forEach((k,t)->{
                int i=k/10,j=k%10;
                double w=.135;
                tile(side*(1.43-(i+.5)*w)-w/2,d*(.55+w*j)-w/2,w,w,j<=3?1.235:1.12,1.412+.012*t,ink[t]);
            });
        }
        record Cell(int i,int j){}
        void teeth(int d){
            var mask=new LinkedHashMap<Cell,Integer>();
            for(int i=-9;i<=9;i++){
                int a=abs(i),y=a==0?0:a==1||a>=5?1:2;
                mask.put(new Cell(i,y),2);
                mask.put(new Cell(i,y+1),a==0||a==6?4:3);
                for(int p:new int[]{0,5,9}){
                    int r=p==0?2:1;
                    for(int k=-r;k<=r;k++){
                        int dist=abs(a-p)+abs(k);
                        if(dist<=r)mask.put(new Cell(i,k+(p==0?2:3)),dist==r?4:1);
                    }
                    if(a==p)for(int k=0;k<(p==0?2:3);k++)mask.put(new Cell(i,5+k),k==0?4:3);
                }
            }
            for(var c:List.copyOf(mask.keySet()))for(int sign:new int[]{-1,1}){
                mask.putIfAbsent(new Cell(c.i+sign,c.j),1);
                mask.putIfAbsent(new Cell(c.i,c.j+sign),sign<0?0:1);
            }
            mask.forEach((c,t)->{
                double y=.54+.145*c.j;
                tile((c.i-.5)*.145,d*y-.0725,.145,.145,y<1?1.245:.96,1.346+.016*t,ink[t]);
            });
        }
        void crown(){
            double w=.108;
            int[] tops={14,13,11,8,6,5,6,7,8,7,6},band={1,3,2,4};
            for(int i=-10;i<=10;i++){
                int a=abs(i),top=tops[a];
                double r=(a<5?14.5:a<8?13.5:a<10?12.5:11.5)*w;
                for(int j=0;j<top;j++){
                    int t=j<4?band[j]:j==top-1?5:a==3||a==6||a==10?1:j==4?2:i<0?4:3;
                    double z=r+(j==1?.038:j==top-1?.025:0);
                    tile((i-.5)*w,1.38+j*w,w,w,j<4?.97:z-.215,z,ink[t]);
                }
            }
            for(int i=-4;i<=4;i++)for(int j=-5;j<=5;j++){
                double dist=abs(i)+abs(j)*.8;
                if(dist>4.1)continue;
                boolean shine=i<=0&&j>=0;
                int rgb=dist>=3.7?ink[0]:dist>=2.7?ink[shine?5:3]:dist>=2.5?ink[1]:shine?0xffed94:j<0?0xf86016:0xff9320;
                tile((i-.5)*w,1.38+(j+5)*w,w,w,1.35,1.61+round((4.2-dist)*1.2)*.0816,rgb);
            }
        }
        static Object swatch(int rgb){
            return faces.computeIfAbsent(rgb,c->{
                int x=faces.size()%16,y=faces.size()/16;
                for(int i=0;i<4;i++)for(int j=0;j<4;j++)palette.setRGB(4*x+i,4*y+j,c);
                return Map.of("texture","#metal","uv",List.of(x+.25,y+.25,x+.75,y+.75));
            });
        }
        void add(List<Object> parts){
            for(var b:tiles){
                var f=new LinkedHashMap<String,Object>();
                for(String s:BakeWands.SIDES)f.put(s,swatch(BakeWands.shade(b.paint(),switch(s){
                    case "up"->1.13;case "down"->.53;case "west","north"->.91;default->1.;
                })));
                block(parts,b.x()-b.width()/2,b.bottom(),b.z()-b.depth()/2,
                    b.x()+b.width()/2,b.top(),b.z()+b.depth()/2,f);
            }
        }
        void preview(List<BakeWands.Box> gem){
            var camera=new BakeWands(steel.heritage.WandMaterial.Oak,false);
            for(var b:gem)if(b.rotating())camera.parts.add(b);
            camera.parts.addAll(tiles);
            camera.reliefRow=region*8+rank;
            for(int f=0;f<BakeWands.FRAMES;f++)camera.preview(f,true);
        }
    }

    static void model(Path root,Object display,String name,List<Object> parts,String texture,int index)throws Exception{
        String path="gem_cut/"+name;
        BakeWands.write(root.resolve("models/item/"+path+".json"),Map.of("display",display,
            "textures",Map.of("metal","steel_heritage:item/metal_trim","cut","steel_heritage:item/"+texture,"particle","#cut"),"elements",parts));
        var tints=List.of(Map.of("type","minecraft:custom_model_data","index",index+2,"default",0xffffff),
            Map.of("type","minecraft:custom_model_data","index",5,"default",0xffffff));
        BakeWands.write(root.resolve("items/"+path+".json"),Map.of("model",Map.of(
            "type","minecraft:model","model","steel_heritage:item/"+path,"tints",tints)));
    }

    static void bake(Path root,Object display,List<BakeWands.Box> boxes)throws Exception{
        grid(boxes);
        texture();
        // Constant swatches for recessed faces, sidewalls and exposed lips.
        for(int y=64;y<128;y++)for(int x=0;x<64;x++)
            surface.setRGB(x,y,BakeWands.shade(0xffffff,SHADE[x/16]));
        for(int region=0;region<6;region++)for(int rank=0;rank<8;rank++)
        for(int variant=0;variant<((region==1 || region==2) && rank<6?2:1);variant++){
            boolean flat=variant==1;
            var parts=new ArrayList<Object>();
            if(rank==6 && (region==1 || region==2)){
                var paired=new ArrayList<Object>();
                starHalf(paired,region,true);
                model(root,display,region+"_6_pair",paired,"wand_gems",INDEX[region]);
                starHalf(parts,region,false);
                model(root,display,region+"_"+rank,parts,"wand_gems",INDEX[region]);
                continue;
            }
            if(rank==0){
                for(int id=0;id<(region<3?PATTERNS:1);id++){
                    var chipped=new ArrayList<Object>();
                    for(var box:boxes)if(box.rotating() && box.paint()!=BakeWands.TIP && box.x()==0)
                        carve(chipped,box,region,flat,PATINA[id]);
                    String name=region+"_0"+(flat?"_seat":"")+(id==0?"":"_v"+id);
                    model(root,display,name,chipped,"gem_cuts",INDEX[region]);
                }
                continue;
            }
            double height=TOP[region]-BASE[region];
            for(var box:boxes){
                if(!box.rotating() || box.paint()==BakeWands.TIP || (box.x()!=0 && rank!=5))continue;
                // Close the horizontal ledges when a neighbouring cut has
                // replaced the stock solid crystal with its own geometry.
                if(box.x()==0 && box.bottom()>=BASE[region] && box.top()<=TOP[region]){
                    double r=box.width()/2+.012;
                    var cap=facet(.1,2*rank+.1,15.9,2*rank+.9,0);
                    block(parts,-r,box.bottom(),-r,r,box.top(),r,Map.of("up",cap,"down",cap));
                }
                if(!flat && (region==1 || region==2) && box.width()==2.6){
                    // Replace the two waist bands by one set of interlocking strips.
                    if(box.bottom()!=14.85)continue;
                    for(int pass=0;pass<(rank<=4?1:2);pass++)for(int col=0;col<EDGE.length;col++){
                        double half=1.312+.012*pass,lo=region==1?seam(col):14.85,hi=region==1?16.75:seam(col);
                        double u=col/(double)EDGE.length,w=(col+1.)/EDGE.length;
                        double v=2*rank+pass;
                        var uv=List.of(.1+15.8*u,v+clamp((TOP[region]-hi)/height,0.,.99),
                            .1+15.8*w,v+clamp((TOP[region]-lo)/height,.01,1.));
                        Object face=pass==0 || rank==5?Map.of("texture","#cut","uv",uv,"tintindex",pass):Map.of("texture","#cut","uv",uv);
                        double l=8+half*(2*u-1),r=8+half*(2*w-1);
                        parts.add(Map.of("from",List.of(l,lo,8-half),"to",List.of(r,hi,8+half),
                            "faces",Map.of("north",face,"south",face),"light_emission",15,"shade",false));
                        parts.add(Map.of("from",List.of(8-half,lo,l),"to",List.of(8+half,hi,r),
                            "faces",Map.of("east",face,"west",face),"light_emission",15,"shade",false));
                    }
                    continue;
                }
                double low=max(box.bottom(),BASE[region]),high=min(box.top(),TOP[region]);
                if(high<=low)continue;
                for(int pass=0;pass<(rank<=4?1:2);pass++){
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
            if(rank<=4 && region<3){
                var relief=new Relief(region,rank);
                relief.add(parts);
                if(!flat)relief.preview(boxes);
            }
            model(root,display,region+"_"+rank+(flat?"_seat":""),parts,"gem_cuts",INDEX[region]);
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
        ImageIO.write(Relief.palette,"png",root.resolve("textures/item/metal_trim.png").toFile());
        ImageIO.write(surface,"png",root.resolve("textures/item/gem_cuts.png").toFile());
    }

    static void save(Path root)throws Exception{
        ImageIO.write(wear,"png",root.resolve("textures/gui/gem_wear.png").toFile());
        ImageIO.write(body,"png",root.resolve("textures/gui/gem_cuts.png").toFile());
        ImageIO.write(detail,"png",root.resolve("textures/gui/gem_detail.png").toFile());
    }
}
