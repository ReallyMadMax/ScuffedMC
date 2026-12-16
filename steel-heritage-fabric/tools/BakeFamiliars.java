import java.awt.image.BufferedImage;
import java.io.*;
import java.util.zip.GZIPInputStream;
import java.nio.file.*;
import java.util.*;
import javax.imageio.ImageIO;
import org.joml.Matrix4f;
import org.joml.Vector3f;
import steel.heritage.FamiliarMotion;
import static java.lang.Math.*;
import static steel.heritage.FamiliarMotion.*;

/** Hand-sculpted voxel volumes. Coordinates are centered across the grip, y runs
 * from crown to feet, and positive z projects toward the wielder. */
final class BakeFamiliars {
    static final int N=68,ORIGIN=N/2,SHEET=1024,CELL=80;
    static final BufferedImage atlas=BakeWands.image(SHEET,SHEET);
    static final BufferedImage preview=BakeWands.image(CELL*36,CELL*24);
    static final String ROOT="steel_heritage:item/familiars";
    final FamiliarMotion kind;
    final List<Bone> bones=new ArrayList<>();
    record Surface(int x,int y,int z,int side,int rgb){}
    record Bone(List<Surface> skin,List<Object> mesh){}
    static final String[] FACES={"west","east","up","down","north","south"};
    static final int[] stride={1,N,N*N};
    static int bottom;
    static final int[] cursor=new int[N+1],row=new int[N+1];
    final int[] grid=new int[N*N*N];
    BakeFamiliars(FamiliarMotion kind){
        this.kind=kind;
        var file=Path.of("tools/rigs",kind.id+".gz");
        try(var in=new DataInputStream(new GZIPInputStream(Files.newInputStream(file)))){
            for(int part=0;part<kind.parts();part++){
                if(!in.readUTF().equals(kind.jointName(part)))throw new IOException("Joint mismatch "+file);
                int count=in.readInt();
                for(int i=0;i<count;i++){
                    int x=in.readByte(),y=-in.readByte(),z=in.readByte();
                    if(max(abs(x),max(abs(y),abs(z)))>=ORIGIN-1)throw new IOException("Out of bounds "+file);
                    int color=in.readUnsignedByte()<<16|in.readUnsignedShort();
                    grid[x+ORIGIN+N*(y+ORIGIN+N*(z+ORIGIN))]=0xff000000|color;
                }
                finish();
            }
            if(in.read()!=-1)throw new IOException("Extra geometry "+file);
        }catch(IOException ex){throw new UncheckedIOException(ex);}
    }
    // Eliminate buried faces, then pack coplanar rectangles. Each outward face
    // has its own shaded texture, including the underside and back.
    void finish(){
        var mesh=new ArrayList<Object>();
        var skin=new ArrayList<Surface>();
        int[] tile=new int[N*N],p=new int[3];
        for(int s=0;s<6;s++){
            int axis=s/2,u=axis==0?2:0,v=axis==1?2:1,sign=s%2==0?-1:1;
            for(int plane=1;plane<N-1;plane++){
                p[axis]=plane;
                for(int j=1;j<N-1;j++)for(int i=1;i<N-1;i++){
                    p[u]=i;p[v]=j;
                    int id=p[0]+N*(p[1]+p[2]*N),nb=id+stride[axis]*sign;
                    if(grid[id]==0 || grid[nb]!=0)continue;
                    int occlusion=0;
                    for(int a:new int[]{u,v})for(int k=-1;k<=1;k+=2)if(grid[nb+stride[a]*k]!=0)occlusion++;
                    double light=1.02-.092*occlusion+.016*((id*17^id>>5)%7-3);
                    int rgb=BakeWands.shade(grid[id],light);
                    tile[i+j*N]=rgb;
                    skin.add(new Surface(p[0]-ORIGIN,p[1]-ORIGIN,p[2]-ORIGIN,s,rgb));
                }
                for(int j=1;j<N-1;j++)for(int i=1;i<N-1;i++){
                    if(tile[i+j*N]==0)continue;
                    int w=1,h=1;
                    while(tile[i+w+j*N]!=0)w++;
                    rows:while(true){
                        for(int k=0;k<w;k++)if(tile[i+k+(j+h)*N]==0)break rows;
                        h++;
                    }
                    if(row[h]==0 || cursor[h]+w>SHEET){
                        row[h]=bottom+1;cursor[h]=0;bottom+=h;
                        if(bottom>SHEET)throw new IllegalStateException("Familiar atlas overflow");
                    }
                    int x=cursor[h],y=row[h]-1;cursor[h]+=w;
                    for(int b=0;b<h;b++)for(int a=0;a<w;a++){
                        int q=i+a+N*(j+b);
                        atlas.setRGB(x+a,y+b,lit(BakeWands.shade(tile[q],switch(s){case 0->.84;case 1->.72;case 2->1.17;case 3->.59;default->1.;})));tile[q]=0;
                    }
                    double[] lo={8-(ORIGIN+.5)*.25,8-(ORIGIN+.5)*.25,8-(ORIGIN+.5)*.25};
                    lo[axis]+=.25*plane;lo[u]+=.25*i;lo[v]+=.25*j;
                    double[] hi=lo.clone();
                    hi[axis]+=.25;hi[u]+=.25*w;hi[v]+=.25*h;
                    double lowY=16-lo[1],highY=16-hi[1];
                    lo[1]=highY;hi[1]=lowY;
                    boolean revX=s==1||s==4,revY=s==3;
                    var face=Map.of("texture","#skin","uv",List.of((revX?x+w:x)/64.,(revY?y+h:y)/64.,
                            (revX?x:x+w)/64.,(revY?y:y+h)/64.));
                    mesh.add(Map.of("from",lo,"to",hi,"faces",Map.of(FACES[s],face),"shade",false,"light_emission",15));
                }
            }
        }
        if(skin.isEmpty())throw new IllegalStateException(kind+" empty joint "+bones.size());
        bones.add(new Bone(skin,mesh));Arrays.fill(grid,0);
    }
    static int lit(int color){
            // Lift the midtones under directional item lighting, especially the dark tentacles.
            int lit=0xff000000;
            for(int shift=0;shift<24;shift+=8){
                double channel=((color>>shift)&255)/255.;
                lit|=(int)min(255,round(276*pow(channel,.9)))<<shift;
            }
            return lit;
    }

    void write(Path root,Object display)throws Exception{
        for(int i=0;i<bones.size();i++){
            String path="familiar/"+kind.id+"_"+i;
            var model=Map.of("textures",Map.of("skin",ROOT,"particle","#skin"),
                "gui_light","front","display",display,"elements",bones.get(i).mesh);
            BakeWands.write(root.resolve("models/item/"+path+".json"),model);
            BakeWands.write(root.resolve("items/"+path+".json"),Map.of("model",Map.of(
                "type","minecraft:model","model","steel_heritage:item/"+path)));
        }
    }

    /** Orthographic z-buffer for the GUI and the high-magnification inspection reel. */
    static final class View {
        final BufferedImage image;
        final int size;
        final float[] depth;
        final float scale;
        View(int size,float scale){
            this.size=size;this.scale=scale;
            image=BakeWands.image(size,size);
            depth=new float[size*size];
        }
        void quad(float x,float y,float z,Vector3f u,Vector3f v,float len,int rgb){
            float ax=u.x,ay=u.y,bx=v.x*len,by=v.y*len;
            float det=ax*by-bx*ay;
            if(abs(det)<.00001)return;
            int x0=max(0,(int)(x+min(0,ax)+min(0,bx))),x1=min(size,(int)ceil(x+max(0,ax)+max(0,bx)));
            int y0=max(0,(int)(y+min(0,ay)+min(0,by))),y1=min(size,(int)ceil(y+max(0,ay)+max(0,by)));
            for(int j=y0;j<y1;j++)for(int i=x0;i<x1;i++){
                float dx=i+.5f-x,dy=j+.5f-y;
                float a=(dx*by-dy*bx)/det,b=(dy*ax-dx*ay)/det;
                if(a<-.0001 || a>1.0001 || b<-.0001 || b>1.0001)continue;
                float d=z+u.z*a+v.z*len*b;
                if(d<depth[j*size+i])continue;
                depth[j*size+i]=d;
                image.setRGB(i,j,rgb);
            }
        }
        BufferedImage render(BakeFamiliars model,long ms,float camera){
            return render(model,ms,camera,false);
        }

        // Front-facing item animation uses the actual joints, without display rotation or motes.
        BufferedImage render(BakeFamiliars model,long ms,float camera,boolean icon){
            Arrays.fill(depth,Float.NEGATIVE_INFINITY);
            Arrays.fill(((java.awt.image.DataBufferInt)image.getRaster().getDataBuffer()).getData(),0);
            for(int part=0;part<model.bones.size();part++){
                var mat=new Matrix4f().translation(size*.5f,size*.5f,0).scale(scale,-scale,scale)
                    .rotateX(icon?0:.14f).rotateY(camera);
                mat.mul(icon?model.kind.iconPose(part,ms):model.kind.pose(part,ms));
                var u=mat.transformDirection(new Vector3f(1,0,0));
                var v=mat.transformDirection(new Vector3f(0,1,0));
                var w=mat.transformDirection(new Vector3f(0,0,1));
                var p=new Vector3f();
                for(var c:model.bones.get(part).skin){
                    int axis=c.side/2;
                    float sign=c.side%2==0?-1:1;
                    var normal=axis==0?u:axis==1?v:w;
                    if(normal.z*sign*(axis==1?-1:1)<=0)continue;
                    mat.transformPosition(p.set(c.x-.5f,-.5f-c.y,c.z-.5f));
                    if(sign*(axis==1?-1:1)>0)p.add(normal);
                    double light=.84+sign*(normal.z*.15+normal.x*-.12-normal.y*.26)/(scale*model.kind.scale)*(axis==1?-1:1);
                    quad(p.x,p.y,p.z,axis==0?w:u,axis==1?w:v,1,BakeWands.shade(c.rgb,light));
                }
            }
            highlights(model,ms,camera,icon);
            return image;
        }
        void highlights(BakeFamiliars model,long ms,float camera,boolean icon){
            for(var a:model.kind.accents()){
                var mat=new Matrix4f().translation(size*.5f,size*.5f,0).scale(scale,-scale,scale)
                    .rotateX(icon?0:.14f).rotateY(camera)
                    .mul(icon?model.kind.iconPose(a.part(),ms):model.kind.pose(a.part(),ms));
                var p=mat.transformPosition(new Vector3f(a.x(),a.y(),a.z()+.65f));
                float unit=scale*model.kind.scale,r=unit*a.halo(ms)/2,star=unit*a.star(ms)/2;
                for(int y=max(0,(int)(p.y-r));y<min(size,p.y+r);y++)
                for(int x=max(0,(int)(p.x-r));x<min(size,p.x+r);x++){
                    if(depth[y*size+x]>p.z+.05f*unit)continue;
                    int src=image.getRGB(x,y);
                    if(icon && src==0)continue; // Keep the icon crop and scale unchanged.
                    double u=abs(x+.5-p.x),v=abs(y+.5-p.y),d=(u*u+v*v)/(r*r);
                    if(d>1)continue;
                    boolean glint=(u*16/star+1)*(v*16/star+1)<27 && max(u,v)<star;
                    int alpha=glint?255:(int)(a.alpha(ms)*exp(-5.3*d)*(1-d)*(1-d));
                    if(alpha<3)continue;
                    int pixel=max(src>>>24,alpha)<<24;
                    for(int shift=0;shift<24;shift+=8){
                        int base=(src>>shift)&255,tone=(a.rgb()>>shift)&255;
                        int channel=glint?158+tone*97/255:src==0?tone:min(255,base+tone*alpha/255);
                        pixel|=channel<<shift;
                    }
                    image.setRGB(x,y,pixel);
                }
            }
        }

    }

    static void bake(Path root,Object display)throws Exception{
        var g=preview.createGraphics();
        for(var kind:values()){
            var model=new BakeFamiliars(kind);
            // Keep the longest moving tips inside the 80px crafting preview.
            var view=new View(CELL,1.23f);
            model.write(root,display);
            for(int f=0;f<FRAMES;f++){
                g.drawImage(view.render(model,(long)f*PERIOD/FRAMES,.18f),f%36*CELL,
                    (kind.ordinal()*2+f/36)*CELL,null);
            }
        }
        g.dispose();
        ImageIO.write(atlas,"png",root.resolve("textures/item/familiars.png").toFile());
        ImageIO.write(preview,"png",root.resolve("textures/gui/familiars.png").toFile());
    }
}
