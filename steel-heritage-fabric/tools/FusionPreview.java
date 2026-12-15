package steel.heritage;

import java.awt.*;
import java.awt.image.*;
import java.io.*;
import java.nio.*;
import java.util.*;
import org.joml.Quaternionf;
import org.joml.Vector3f;
import steel.heritage.WandEffects.Tone;

/** Orthographic review of the actual impact plots. Run after ElementFusionCheck. */
public final class FusionPreview implements ElementMotion.Plot {
    static final class Box {
        double x,y,z,h,roll;
        int tint;
    }
    final Box[] boxes=new Box[620];
    int count;
    double span,top,bottom;
    FusionPreview(){Arrays.setAll(boxes,i->new Box());}
    public void block(double x,double y,double z,double h,double roll,int rgb){
        if(h<.0008)return;
        Box b=boxes[count++];
        b.x=x; b.y=.96*y-.28*z; b.z=.28*y+.96*z;
        b.h=h; b.roll=roll; b.tint=rgb;
        top=Math.max(top,b.y+1.7*h);
        bottom=Math.min(bottom,b.y-1.7*h);
        span=Math.max(span,Math.abs(x)+1.7*h);
    }
    final Quaternionf rot=new Quaternionf();
    final Vector3f[] axes={new Vector3f(),new Vector3f(),new Vector3f()};
    final int[] xs=new int[4],ys=new int[4];
    void paint(Graphics2D g,double ox,double oy,double scale,boolean tiny,double fade){
        Arrays.sort(boxes,0,count,Comparator.comparingDouble(b->b.z));
        for(int n=0;n<count;n++){
            Box box=boxes[n];
            double x=ox+scale*box.x, y=oy-scale*box.y, h=scale*box.h;
            int rgb=ElementFusion.mix(0x101a2a,box.tint,fade);
            if(tiny||h<1){
                g.setColor(new Color(rgb));
                int side=Math.max(1,(int)Math.round(2.25*h));
                g.fillRect((int)Math.round(x-side*.5),(int)Math.round(y-side*.5),side,side);
                continue;
            }
            rot.rotationYXZ((float)box.roll,(float)box.roll*.38f,.24f);
            rot.transformPositiveX(axes[0]);rot.transformPositiveY(axes[1]);rot.transformPositiveZ(axes[2]);
            for(int i=0;i<3;i++){
                Vector3f normal=axes[i],u=axes[(i+1)%3],v=axes[(i+2)%3];
                int s=.28*normal.y+.96*normal.z>0?1:-1;
                double light=Math.min(1,.86+s*(.17*normal.y-.08*normal.x));
                g.setColor(new Color(ElementFusion.mix(0,rgb,light)));
                for(int j=0;j<4;j++){
                    int a=j==0||j==3?-1:1, b=j<2?-1:1;
                    xs[j]=(int)Math.round(x+h*(s*normal.x+a*u.x+b*v.x));
                    ys[j]=(int)Math.round(y-h*(.96*(s*normal.y+a*u.y+b*v.y)-.28*(s*normal.z+a*u.z+b*v.z)));
                }
                g.fillPolygon(xs,ys,4);
            }
        }
    }
    record Panel(ElementFusion fusion,int x,int y,double base,double scale){}
    Panel setup(Graphics2D g,Tone[] recipe,int id,int x,int y,int w,int h,boolean tiny){
        var f=new ElementFusion(recipe,ElementFusionCheck.NORMAL);
        top=1.18;bottom=-.30;span=1;
        for(int frame=0;frame<60;frame++){
            count=0;
            f.draw(this,Math.min(1,frame*20./24/f.ticks()));
        }
        double scale=Math.min(h*(tiny?.46:.39),Math.min(w*.46/span,h*(tiny?.94:.80)/(top-bottom)));
        double base=y+h*(tiny?.51:.56)+(top+bottom)*.5*scale;
        g.setPaint(new RadialGradientPaint(x+w/2f,y+h*.58f,w*.55f,new float[]{0,1},
            new Color[]{new Color(0x192b40),new Color(0x070d18)}));
        g.fillRect(x+1,y+1,w-2,h-2);
        if(!tiny){
            g.setRenderingHint(RenderingHints.KEY_ANTIALIASING,RenderingHints.VALUE_ANTIALIAS_ON);
            g.setFont(new Font("Lato",Font.BOLD,24));
            int cursor=x+24;
            for(int i=0;i<recipe.length;i++){
                if(i>0){
                    g.setColor(new Color(0x788da9));g.drawString("+",cursor+10,y+38);cursor+=34;
                }
                g.setColor(new Color(ElementFusion.mix(recipe[i].color,0xffffff,.32)));
                g.drawString(recipe[i].name(),cursor,y+38);
                cursor+=g.getFontMetrics().stringWidth(recipe[i].name());
            }
            g.setFont(new Font("Lato",Font.BOLD,16));
            g.setColor(new Color(0x8ca2bc));
            g.drawString(String.format("%03d  /  546",id+1),x+w-107,y+36);
            g.drawString(String.format(Locale.ROOT,"%.2f s",f.ticks()/20.),x+24,y+h-20);
            for(int r:new int[]{32,72,100}){
                int dx=(int)(scale*r*.01),dy=(int)(dx*.28);
                g.setColor(new Color(0x2a4056));g.drawOval(x+w/2-dx,(int)base-dy,2*dx,2*dy);
            }
        }
        return new Panel(f,x,y,base,scale);
    }
    static int[] pixels(BufferedImage b){return ((DataBufferInt)b.getRaster().getDataBuffer()).getData();}
    void run(boolean tiny)throws Exception{
        var list=ElementFusionCheck.recipes();
        int cols=tiny?26:2,rows=tiny?21:2,w=tiny?100:640,h=tiny?88:400,W=w*cols,H=h*rows;
        int group=rows*cols;
        String name=tiny?"Simultaneous":"Catalog";
        var bg=new BufferedImage(W,H,BufferedImage.TYPE_INT_RGB);
        var image=new BufferedImage(W,H,BufferedImage.TYPE_INT_RGB);
        var g=image.createGraphics();
        var bytes=ByteBuffer.allocate(W*H*4).order(ByteOrder.LITTLE_ENDIAN);
        var ints=bytes.asIntBuffer();
        var encoder=new ProcessBuilder(System.getenv().getOrDefault("FFMPEG","ffmpeg"),"-loglevel","error","-y","-f","rawvideo",
            "-pix_fmt","bgr0","-s",W+"x"+H,"-r","24","-i","pipe:0","-c:v","libx264","-preset","veryfast",
            "-threads","8","-crf",tiny?"15":"17","-pix_fmt","yuv420p","-movflags","+faststart",name+".mp4")
            .redirectError(ProcessBuilder.Redirect.INHERIT).start();
        try(var stream=encoder.getOutputStream();var index=new PrintWriter(name+".csv")){
            index.println("Number,Time,Row,Column,Elements");
            for(int start=0;start<list.size();start+=group){
                var backdrop=bg.createGraphics();
                backdrop.setColor(new Color(0x26384b));backdrop.fillRect(0,0,W,H);
                var panels=new ArrayList<Panel>();
                for(int i=0;i<group&&start+i<list.size();i++){
                    Tone[] recipe=list.get(start+i);
                    int row=i/cols,col=i%cols;
                    panels.add(setup(backdrop,recipe,start+i,col*w,row*h+(list.size()-start==2?h/2:0),w,h,tiny));
                    int tenths=start/group*25;
                    index.printf(Locale.ROOT,"%03d,%02d:%02d.%d,%d,%d,%s%n",start+i+1,tenths/600,tenths/10%60,tenths%10,
                        row+1,col+1,String.join(" + ",Arrays.stream(recipe).map(Tone::name).toList()));
                }
                backdrop.dispose();
                if(start%40==0)System.out.println(name+" "+start);
                for(int frame=0;frame<60;frame++){
                    System.arraycopy(pixels(bg),0,pixels(image),0,W*H);
                    for(var p:panels){
                        double time=frame*20./24/p.fusion.ticks();
                        if(time>=1)continue;
                        count=0;
                        p.fusion.draw(this,time);
                        g.setClip(p.x,p.y,w,h);
                        paint(g,p.x+w/2,p.base,p.scale,tiny,Math.min(1,4*(1-time)));
                    }
                    ints.clear().put(pixels(image));
                    stream.write(bytes.array());
                }
            }
        }
        if(encoder.waitFor()!=0)throw new IOException("encoder failed");
    }
    public static void main(String[] args)throws Exception{
        net.minecraft.SharedConstants.tryDetectVersion();
        net.minecraft.server.Bootstrap.bootStrap();
        new FusionPreview().run(args.length>0&&args[0].equals("mosaic"));
    }
}
