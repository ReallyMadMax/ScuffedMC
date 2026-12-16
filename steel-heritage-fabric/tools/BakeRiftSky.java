import java.awt.image.BufferedImage;
import java.io.File;
import java.util.Random;
import javax.imageio.ImageIO;
import static java.lang.Math.*;

/** Opaque deep-space texture for shader packs that replace vanilla End portals. */
public class BakeRiftSky {
    public static void main(String[] args) throws Exception {
        var sky=new BufferedImage(512,512,BufferedImage.TYPE_INT_RGB);
        var rng=new Random(1263975);
        int[] stars={0x62e4e9,0x30b2ca,0xa7eeff,0x6b8dd6,0xad93ff,0xd7fdff};
        for(int y=0;y<512;y++)for(int x=0;x<512;x++){
            double dust=sin(x*.097+sin(y*.112)*1.9)+cos(.16*y+x*.055)+.7*sin(.42*x-.29*y);
            int col=dust>1.6?0x153650:dust>.75?0x102036:dust>0?0x0d0a26:0x040416;
            if(rng.nextDouble()<.035)col=stars[rng.nextInt(stars.length)];
            sky.setRGB(x,y,col);
        }
        ImageIO.write(sky,"png",new File(args[0]));
    }
}
