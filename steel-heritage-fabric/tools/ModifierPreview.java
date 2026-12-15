package steel.heritage;

import java.awt.*;
import java.awt.image.BufferedImage;
import java.io.*;
import java.nio.*;
import java.util.*;
import steel.heritage.ModifierMotion.Rune;

/** Isolated 20 tick/s playback of the modifier layer, four at a time. */
public class ModifierPreview {
    record Panel(String title,String caption,ModifierMotion motion,int ink) {}
    static Panel panel(Rune... runes){
        Set<String> names=new HashSet<>();
        for(var r:runes)names.add(r.name());
        var layer=new ModifierMotion(new SpellMotion(2.5f,1,1.25f,1,1,names));
        Rune r=runes[0];
        String title=runes.length>1?"Reach + Homing + Stasis + Power":switch(r){
            case Homing -> "Homing  /  Seeking";
            case Reach -> "Reach  /  Longer range";
            case Pierce -> "Pierce  /  Piercing";
            case Sight -> "Trueflight";
            case Echo -> "Aftershock";
            case Harvest -> "Mining haste";
            case Reverse -> "Backcast";
            case Split -> "Starburst";
            case Haste -> "Quick cast";
            case Stasis -> "Slow time";
            default -> r.name();
        };
        return new Panel(title,runes.length>1?"FOUR MODIFIERS":r==Rune.Trap||r==Rune.Animated?"PREVIEW ONLY":"",layer,r.shine);
    }
    static final class Check implements ElementMotion.Plot {
        int count;
        long hash;
        public void block(double x,double y,double z,double h,double a,int rgb){
            if(++count>480 || h<0 || !Double.isFinite(x+y+z+h+a))throw new AssertionError();
            hash=hash*31+Double.doubleToLongBits(x+y*2+z*3+h);
        }
        long check(ModifierMotion layer){
            hash=1;
            for(int i=0;i<=100;i++){
                count=0;
                layer.draw(this,layer.ticks*i/100.);
                if((i==0||i==100)!=(count==0))throw new AssertionError(i);
            }
            return hash;
        }
    }
    public static void main(String[] args)throws Exception{
        var panels=new ArrayList<Panel>();
        for(Rune r:Rune.values())panels.add(panel(r));
        panels.add(panel(Rune.Reach,Rune.Homing,Rune.Stasis,Rune.Power));
        var check=new Check();
        var hashes=new HashSet<Long>();
        for(var p:panels)if(!hashes.add(check.check(p.motion)))throw new AssertionError(p.title);
        System.out.println(hashes.size()+" unique motions checked");
        int w=720,h=460,W=w*2,H=h*2;
        var bg=new BufferedImage(W,H,BufferedImage.TYPE_INT_RGB);
        var img=new BufferedImage(W,H,BufferedImage.TYPE_INT_RGB);
        var g=img.createGraphics();
        var bytes=ByteBuffer.allocate(W*H*4).order(ByteOrder.LITTLE_ENDIAN);
        var ints=bytes.asIntBuffer();
        var render=new FusionPreview();
        // Tilt the floor towards the viewer to review the pixel stamps.
        ElementMotion.Plot plot=(x,y,z,size,roll,rgb)->
            render.block(x,.8*y-.6*z,.6*y+.8*z,size,roll,rgb);
        var encoder=new ProcessBuilder(System.getenv().getOrDefault("FFMPEG","ffmpeg"),"-loglevel","error","-y",
            "-f","rawvideo","-pix_fmt","bgr0","-s",W+"x"+H,"-r","32","-i","pipe:0","-c:v","libx264",
            "-preset","veryfast","-threads","8","-crf","16","-pix_fmt","yuv420p","-movflags","+faststart","Modifiers.mp4")
            .redirectError(ProcessBuilder.Redirect.INHERIT).start();
        try(var stream=encoder.getOutputStream()){
            for(int page=0;page<panels.size();page+=4){
                var b=bg.createGraphics();
                b.setRenderingHint(RenderingHints.KEY_ANTIALIASING,RenderingHints.VALUE_ANTIALIAS_ON);
                b.setColor(new Color(0x273a50));b.fillRect(0,0,W,H);
                double[] scale=new double[4],base=new double[4];
                for(int i=0;i<4;i++){
                    var p=panels.get(page+i);
                    int x=i%2*w,y=i/2*h;
                    render.top=1;render.bottom=-1;render.span=1;
                    for(int j=0;j<80;j++){
                        render.count=0;p.motion.draw(plot,j*.625);
                    }
                    scale[i]=Math.min(174,Math.min(360/(render.top-render.bottom),319/render.span));
                    base[i]=y+255+scale[i]*(render.top+render.bottom)*.5;
                    b.setPaint(new RadialGradientPaint(x+w/2f,y+h*.56f,374,new float[]{0,1},
                        new Color[]{new Color(0x192d43),new Color(0x060e19)}));
                    b.fillRect(x+1,y+1,w-2,h-2);
                    b.setColor(new Color(0x203446));
                    for(int j=-6;j<=6;j++){
                        int d=(int)Math.round(scale[i]*j/4);
                        b.drawLine(x+w/2+d,y+68,x+w/2+d,y+h-14);
                        int yy=(int)(base[i]+d*.8);
                        if(yy>=y+68 && yy<y+h-14)b.drawLine(x+62,yy,x+w-62,yy);
                    }
                    b.setColor(new Color(p.ink));
                    b.setFont(new Font("Lato",Font.BOLD,26));
                    b.drawString(p.title,x+25,y+44);
                    b.setFont(new Font("Lato",Font.BOLD,16));
                    b.drawString(p.caption,x+w-257,y+42);
                    b.setColor(new Color(0xadc0d4));
                    b.drawString(String.format(Locale.ROOT,"%.2f s",p.motion.ticks/20.),x+w-82,y+42);
                }
                b.dispose();
                for(int j=0;j<80;j++){
                    System.arraycopy(FusionPreview.pixels(bg),0,FusionPreview.pixels(img),0,W*H);
                    for(int i=0;i<4;i++){
                        var p=panels.get(page+i);
                        int x=i%2*w,y=i/2*h;
                        render.count=0;
                        p.motion.draw(plot,j*.625);
                        g.setClip(x,y,w,h);
                        render.paint(g,x+w/2,base[i],scale[i],false,1);
                    }
                    ints.clear().put(FusionPreview.pixels(img));stream.write(bytes.array());
                }
            }
        }
        if(encoder.waitFor()!=0)throw new IOException("encoder");
    }
}
