import java.awt.image.BufferedImage;
import steel.heritage.FamiliarMotion;
import java.nio.file.Path;
import javax.imageio.ImageIO;

/** Each block holds Mythic and Divine plus two consecutive Unique poses. */
class AnimateRunes {
    static final int CELL=96, WIDTH=12*CELL, HEIGHT=2*64+2*CELL;
    static final int FRAMES=36, ACROSS=3;

    // Fit the entire loop once, so the icon never pumps or drifts with its wingbeat.
    private static final BufferedImage[][] icons=new BufferedImage[12][FRAMES*2];
    private static void renderUnique(FamiliarMotion kind){
        var model=new BakeFamiliars(kind);
        var view=new BakeFamiliars.View(320,320f/60);
        var images=icons[kind.ordinal()];
        int l=320,t=320,r=0,b=0;
        for(int f=0;f<images.length;f++){
            var img=view.render(model,(long)f*FamiliarMotion.PERIOD/images.length,0,true);
            images[f]=new BufferedImage(320,320,BufferedImage.TYPE_INT_ARGB);
            images[f].setData(img.getRaster());
            for(int y=0;y<320;y++)for(int x=0;x<320;x++)if(img.getRGB(x,y)>>>24!=0){
                l=Math.min(l,x);r=Math.max(r,x+1);t=Math.min(t,y);b=Math.max(b,y+1);
            }
        }
        if(l==0 || t==0 || r==320 || b==320)throw new IllegalStateException("Clipped icon "+kind);
        double scale=(kind==FamiliarMotion.Earth?94.:90.)/Math.max(r-l,b-t);
        int w=(int)Math.round((r-l)*scale),h=(int)Math.round((b-t)*scale);
        for(int f=0;f<images.length;f++){
            var pose=new BufferedImage(CELL,CELL,BufferedImage.TYPE_INT_ARGB);
            var g=pose.createGraphics();
            g.drawImage(images[f].getSubimage(l,t,r-l,b-t).getScaledInstance(w,h,java.awt.Image.SCALE_AREA_AVERAGING),
                (CELL-w)/2,(CELL-h)/2,null);
            g.dispose();
            images[f]=pose;
        }
    }

    public static void main(String[] args)throws Exception {
        for(var kind:FamiliarMotion.values())renderUnique(kind);
        var source=ImageIO.read(Path.of(args[0]).toFile());
        var sheet=new BufferedImage(WIDTH*ACROSS,HEIGHT*(FRAMES/ACROSS),BufferedImage.TYPE_INT_ARGB);
        var tile=new BufferedImage(CELL,CELL,BufferedImage.TYPE_INT_ARGB);
        var g=sheet.createGraphics();
        g.setComposite(java.awt.AlphaComposite.Src);
        var clear=new int[CELL*CELL];
        for(int tier=0;tier<3;tier++){
            int poses=tier==2?2:1;
            int height=tier==2?CELL:64;
            int margin=(CELL-height)/2;
            for(int f=0;f<FRAMES*poses;f++)for(int element=0;element<12;element++){
                int block=f/poses;
                int ox=block%ACROSS*WIDTH+element*CELL;
                int oy=block/ACROSS*HEIGHT+tier*64+f%poses*CELL;
                tile.setRGB(0,0,CELL,CELL,clear,0,CELL);
                draw(source,tile,0,0,tier,element,(double)f/(FRAMES*poses));
                g.drawImage(tile,ox,oy,ox+CELL,oy+height,0,margin,CELL,margin+height,null);
            }
        }
        g.dispose();
        ImageIO.write(sheet,"png",Path.of(args[1]).toFile());
    }

    static void draw(BufferedImage source,BufferedImage sheet,int ox,int oy,int tier,int element,double t){
        var pose=tier==2 ? icons[element][(int)Math.round(t*FRAMES*2)] : null;
        double phase=t*2*Math.PI, beat=Math.sin(phase);
        // Vortices and stars can spin freely. Keep directional emblems upright.
        boolean spin=tier==1 && switch(element){case 0,1,2,4,6,7,11 -> true; default -> false;};
        double angle=spin ? phase : tier==1 ? .13*beat : 0;
        double scale=switch(tier){case 0 -> .96; case 1 -> .90+.055*beat; default -> .935+.011*beat;};
        double cos=Math.cos(angle)/scale,sin=Math.sin(angle)/scale;
        double lift=tier==2 ? 1.8*beat : tier==0 ? .9*beat : 0;
        for(int y=0;y<CELL;y++)for(int x=0;x<CELL;x++){
            double dx=x-47.5,dy=y-47.5+lift;
            double u=dx*cos+dy*sin,v=dy*cos-dx*sin;
            if(tier==0)v+=Math.max(0,Math.abs(u)-22)*.24*beat;
            int sx=(int)Math.floor(u+48),sy=(int)Math.floor(v+48);
            if(sx<0||sx>=CELL||sy<0||sy>=CELL)continue;
            int pixel=pose!=null ? pose.getRGB(sx,sy) : source.getRGB(element*CELL+sx,(tier+5)*CELL+sy);
            if(pixel>>>24==0)continue;
            // Sweep across the artwork only, preserving its transparent silhouette.
            double distance=switch(tier){
                case 0 -> dx+.5*dy+72-175*t;
                case 1 -> Math.hypot(dx,dy)+6-41*t;
                default -> dx+.45*dy+78-156*t;
            };
            double shine=Math.max(0,1-Math.abs(distance)/(tier==1?6:10));
            double light=shine*shine*.62;
            if(tier==2){
                double glint=Math.cos(phase*3+u*.22+v*.16);
                light+=.36*Math.pow(Math.max(0,glint),8)*((pixel>>16)&255)/255;
            }
            int tint=switch(tier){case 0 -> 0xffdeef;case 1 -> 0xcfffff;default -> 0xfff3bf;};
            int out=pixel&0xff000000;
            for(int shift=0;shift<=16;shift+=8){
                int c=pixel>>shift&255;
                out|=(int)(c+Math.max(0,(tint>>shift&255)-c)*light)<<shift;
            }
            sheet.setRGB(ox+x,oy+y,out);
        }
    }
}
