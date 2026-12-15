import java.awt.*;
import java.awt.image.BufferedImage;
import java.nio.file.*;
import javax.imageio.ImageIO;
import steel.heritage.FamiliarMotion;
import static java.lang.Math.*;
import static steel.heritage.FamiliarMotion.*;

class FamiliarReel {
    public static void main(String[] args)throws Exception{
        var out=Path.of("build/familiars");
        Files.createDirectories(out);
        var sheet=BakeWands.image(4*300,3*300);
        var g=sheet.createGraphics();
        g.setColor(new Color(0x18142a));g.fillRect(0,0,1200,900);
        var view=new BakeFamiliars.View(300,4.9f);
        for(var kind:values()){
            var model=new BakeFamiliars(kind);
            int index=kind.ordinal();
            g.drawImage(view.render(model,2430,Float.parseFloat(System.getProperty("angle",".06"))),index%4*300,index/4*300,null);
            if(args.length==0)continue;
            var dir=out.resolve(kind.id);Files.createDirectories(dir);
            var reel=new BakeFamiliars.View(600,9.75f);
            for(int i=0;i<156;i++){
                var frame=reel.render(model,(long)i*PERIOD/156,(float)(.65*sin(TAU*i/156)));
                ImageIO.write(frame,"png",dir.resolve("%03d.png".formatted(i)).toFile());
            }
        }
        g.dispose();
        ImageIO.write(sheet,"png",out.resolve("sheet.png").toFile());
    }
}
