import steel.heritage.WandSocket;
import steel.heritage.SocketFlare;
import static steel.heritage.SocketFlare.*;
import java.nio.file.Path;
import java.util.List;
import java.util.Map;
import javax.imageio.ImageIO;

/** One cutout layer per active socket, independent of the glyph's particle count. */
final class BakeSocketFlares {
    static void bake(Path root,Object display)throws Exception{
        var atlas=BakeWands.image(WIDTH,HEIGHT);
        for(var socket:WandSocket.values())for(int frame=0;frame<FRAMES;frame++){
            int u=SocketFlare.u(socket.ordinal(),frame),v=SocketFlare.v(socket.ordinal());
            SocketFlare.bake(socket,frame,(x,y,size,rgb)->{
                for(int i=0;i<size;i++)for(int j=0;j<size;j++){
                    int a=x+i-size/2,b=y+j-size/2;
                    if(a>0 && a<TILE-1 && b>0 && b<TILE-1)atlas.setRGB(u+a,v+b,0xff000000|rgb);
                }
            });
            String path="wand_flare/"+socket.id()+"_"+frame;
            var uv=List.of(16.*u/WIDTH,16.*v/HEIGHT,16.*(u+TILE)/WIDTH,16.*(v+TILE)/HEIGHT);
            var face=Map.of("texture","#light","uv",uv);
            var plane=Map.of("from",List.of(6,6,8.07),"to",List.of(10,10,8.07),
                "light_emission",15,"shade",false,"faces",Map.of("north",face,"south",face));
            var cross=Map.of("from",List.of(8.07,6,6),"to",List.of(8.07,10,10),
                "light_emission",15,"shade",false,"faces",Map.of("east",face,"west",face));
            BakeWands.write(root.resolve("models/item/"+path+".json"),Map.of(
                "textures",Map.of("light","steel_heritage:item/wand_flares","particle","#light"),
                "gui_light","front","display",display,"elements",socket.shaft()?List.of(plane,cross):List.of(plane)));
            BakeWands.write(root.resolve("items/"+path+".json"),Map.of("model",Map.of(
                "type","minecraft:model","model","steel_heritage:item/"+path)));
        }
        ImageIO.write(atlas,"png",root.resolve("textures/item/wand_flares.png").toFile());
    }
}
