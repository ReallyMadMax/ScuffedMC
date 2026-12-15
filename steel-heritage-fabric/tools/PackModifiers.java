import java.awt.image.BufferedImage;
import java.nio.file.*;
import javax.imageio.ImageIO;

/** Import the two supplied charts into Minecraft item sprites, models and definitions.
 * Run from the mod root with java tools/PackModifiers.java abilities.jpeg wooden-totem.jpeg */
class PackModifiers {
    static final Path ROOT=Path.of("src/main/resources/assets/steel_heritage");
    static final int SIZE=48;
    // Both blue icons have a baked glow that blends into the chart's tan backing.
    // Key the cool silhouette separately from the warm reflected light.
    static boolean keep(String id,int x,int y,int r,int g,int b){
        if(id.equals("totem"))return Math.abs(r-b)>=14 || Math.abs(g-b)>=14;
        if(id.equals("familiar")){
            if(x>102 && y>80 && y<86)return false;
            return (g-r>=16 && b>=r+8) || b-r>=22 || g>197;
        }
        if(id.equals("reflection")){
            // Coordinates are in the original 130px cell. Narrow the two rays
            // towards their tips and keep bright glints along the lower ray.
            if(x>92 && y<65){
                double offset=Math.abs(y-(74-.91*(x-72)));
                return (offset<Math.min(12,1.3*(130-x)) && g>166 && b>132) || (b>=r-4 && b>80 && x<102);
            }
            if(x>=91 && y>88 && x>y*.72+23){
                double offset=Math.abs(y-(77+.87*(x-75)));
                return offset<3.2 && r>185 && g>145 && x<121;
            }
            return (b>=r-4 && b>65) || g>202;
        }
        return Math.abs(r-151)>=21 || Math.abs(g-119)>=19 || Math.abs(b-85)>=21;
    }

    static void tile(BufferedImage sheet,String id,int left,int top,int side)throws Exception{
        var tile=new BufferedImage(SIZE,SIZE,BufferedImage.TYPE_INT_ARGB);
        for(int y=0;y<SIZE;y++)for(int x=0;x<SIZE;x++){
            int n=0,r=0,g=0,b=0;
            for(int j=y*side/SIZE;j<(y+1)*side/SIZE;j++)for(int i=x*side/SIZE;i<(x+1)*side/SIZE;i++){
                int rgb=sheet.getRGB(left+i,top+j);
                int red=rgb>>16&255,green=rgb>>8&255,blue=rgb&255;
                if(!keep(id,i,j,red,green,blue))continue;
                if(id.equals("reflection") && i>95 && j>90 && i>j*.72+23){
                    // Keep the thin ray luminous without the JPEG's brown matte.
                    green=Math.max(green,red-18);
                    blue=Math.max(blue,red-43);
                }
                r+=red;g+=green;b+=blue;n++;
            }
            int area=((x+1)*side/SIZE-x*side/SIZE)*((y+1)*side/SIZE-y*side/SIZE);
            if(n*2>=area)tile.setRGB(x,y,0xff000000|(r/n)<<16|(g/n)<<8|b/n);
        }
        String path="modifier/"+id;
        String model="steel_heritage:item/"+path;
        ImageIO.write(tile,"png",ROOT.resolve("textures/item/"+path+".png").toFile());
        Files.writeString(ROOT.resolve("models/item/"+path+".json"),"""
            {"parent":"minecraft:item/generated","textures":{"layer0":"%s"}}
            """.formatted(model));
        Files.writeString(ROOT.resolve("items/"+path+".json"),"""
            {"model":{"type":"minecraft:model","model":"%s"}}
            """.formatted(model));
    }
    public static void main(String[] args)throws Exception{
        for(String dir:new String[]{"textures/item","models/item","items"})
            Files.createDirectories(ROOT.resolve(dir+"/modifier"));
        var chart=ImageIO.read(Path.of(args[0]).toFile());
        var wood=ImageIO.read(Path.of(args[1]).toFile());
        if(chart.getWidth()!=1152||chart.getHeight()!=864||wood.getWidth()!=1024||wood.getHeight()!=1024)
            throw new IllegalArgumentException("Unexpected chart dimensions");
        tile(chart,"recoil",498,188,129);
        tile(chart,"cultivation",731,188,129);
        tile(chart,"weathercall",931,188,129);
        tile(chart,"familiar",300,431,130);
        tile(chart,"possession",512,431,130);
        tile(chart,"reflection",154,675,130);
        tile(chart,"secondwind",360,675,130);
        tile(chart,"periodic",799,675,130);
        tile(wood,"totem",191,198,650);
    }
}
