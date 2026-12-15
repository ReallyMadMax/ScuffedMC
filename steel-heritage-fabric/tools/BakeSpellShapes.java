import java.awt.image.BufferedImage;
import java.nio.file.*;
import javax.imageio.ImageIO;
import static java.lang.Math.*;

/** Run from the mod root with java tools/BakeSpellShapes.java. Alpha masks for tinted particles. */
class BakeSpellShapes {
    static double coverage(String name,double x,double y) {
        double r=hypot(x,y),a=atan2(y,x);
        return switch(name) {
            case "ring" -> abs(r-.92)<.032?1:0;
            case "arc" -> abs(r-.82)<.12*pow(.5+.5*cos(a),1.3)?1:0;
            case "shard" -> y<.86 && abs(x)<.25*(y+.98)?(x<0?1:.58):0;
            case "star" -> sqrt(abs(x))+sqrt(abs(y))<.97?1:0;
            case "leaf" -> abs(x)<.52*(1-y*y)?(x<0?.65:1):0;
            case "flame" -> abs(x+.14*sin(4*y))<.62*sqrt(1-y*y)*(.8+.66*y)?1:0;
            case "disc" -> r<.96?1:0;
            case "mist" -> .54*pow(max(0,1-r*r),2);
            case "bubble" -> r>.94?0:hypot(x+.32,y+.52)<.14?1:.13+.78*pow(r/.94,6);
            default -> throw new IllegalArgumentException(name);
        };
    }
    // Fixed-size pixels keep the silhouette crisp even with linear filtering.
    static void steam(Path dir,String name,int alpha,String... rows)throws Exception {
        var mask=new BufferedImage(96,96,BufferedImage.TYPE_INT_ARGB);
        for(int y=0;y<96;y++)for(int x=0;x<96;x++){
            char c=rows[y/8].charAt(x/8);
            int rgb=c=='#'?0xffffff:c=='+'?0xd3e4eb:0x98afc4;
            mask.setRGB(x,y,c=='.'?0:(alpha<<24)|rgb);
        }
        ImageIO.write(mask,"png",dir.resolve("spell_"+name+".png").toFile());
    }
    // Stepped outline and glint with a translucent center, specific to base Venom.
    static void venomBubble(Path dir)throws Exception {
        String[] rows={
            "....++++....",
            "..++oooo++..",
            ".+oo##oooo+.",
            ".+o##ooooo+.",
            "+oo#ooooooo+",
            "+oooooooooo+",
            "+ooooooooos+",
            "+ooooooooos+",
            ".+ooooooos+.",
            ".+ooooosss+.",
            "..++ssss++..",
            "....++++...."
        };
        var mask=new BufferedImage(96,96,BufferedImage.TYPE_INT_ARGB);
        for(int y=0;y<96;y++)for(int x=0;x<96;x++){
            int alpha=switch(rows[y/8].charAt(x/8)){
                case '#' -> 255;
                case '+' -> 196;
                case 's' -> 92;
                case 'o' -> 36;
                default -> 0;
            };
            mask.setRGB(x,y,(alpha<<24)|0xffffff);
        }
        ImageIO.write(mask,"png",dir.resolve("spell_venom_bubble.png").toFile());
    }
    static void groundFire(Path dir)throws Exception {
        for(int i=0;i<8;i++){
            var mask=new BufferedImage(40,40,BufferedImage.TYPE_INT_ARGB);
            double t=i*PI/4;
            for(int j=0;j<40;j++)for(int k=0;k<40;k++){
                double x=(k-19.5)/20,h=(39.5-j)/40;
                double drift=h*(.17*sin(8*h-2*t)+.085*sin(18*h-3*t));
                double heat=0;
                for(int b=-2;b<=2;b++){
                    double p=t+b*4.31;
                    double length=.84-.17*abs(b)+.12*sin(2*p)+.055*sin(3*p);
                    double u=h/length;
                    double axis=b*(.207-.08*h)+drift+.066*sin(8*h-2*p);
                    double w=(x-axis)/(.24+.09*cos(3*b));
                    double a=1.1-u-.63*abs(w)+.09*sin(17*h-3*t+b)+.07*cos(30*x+15*h-4*t);
                    heat=max(heat,a);
                }
                if(h<.08*pow(abs(x)*1.9,2))heat=0;
                int c=heat>.75?0xfffff6be:heat>.56?0xffffda4a:heat>.37?0xffff920c:heat>.18?0xffff530a:heat>.08?0xffed2b0a:heat>0?0xbaba1b06:0;
                mask.setRGB(k,j,c);
            }
            ImageIO.write(mask,"png",dir.resolve("spell_burn"+i+".png").toFile());
        }
    }
    static void beam(Path dir)throws Exception {
        int n=256;
        var mask=new BufferedImage(n,n,BufferedImage.TYPE_INT_ARGB);
        for(int x=0;x<n;x++)for(int y=0;y<n;y++){
            double t=(x+.5)/n,s=abs((y+.5)/n-.5)/(.007+.118*t);
            double opacity=pow(1-t,.57)*min(1,max(0,(1-s)*9))*(.86-.28*min(1,s));
            mask.setRGB(x,y,((int)(opacity*255)<<24)|0xffffff);
        }
        ImageIO.write(mask,"png",dir.resolve("spell_beam.png").toFile());
    }
    public static void main(String[] args)throws Exception {
        Path dir=Path.of("src/main/resources/assets/steel_heritage/textures/particle");
        beam(dir);
        venomBubble(dir);
        groundFire(dir);
        steam(dir,"drop",255,
            ".....##.....",".....##.....","....####....","....####....",
            "...######...","...######...","..##++####..","..###+####..",
            "..+######+..","...++++++...","....----....","............");
        steam(dir,"puff",222,
            "............","....###.....","...#####....","..######++..",
            ".########++.",".+#######++.",".++####+++..","..+++++++-..",
            "...-+++--...","....----....","............","............");
        steam(dir,"wisp",168,
            ".....##.....","....####....","..####++..#.",".##++....##.",
            ".#+.....##++",".++....##+++","......##++-.","..++...+--..",
            "..+++.......","...++--..+..",".........+..","............");
        steam(dir,"fleck",112,
            "...##.......","...#+....##.",".........++.","............",
            "......#.....",".+....++....",".++.......+.","..........+.",
            "............",".....++.....",".....+......","............");
        for(String name:"ring arc shard star leaf flame disc mist bubble".split(" ")){
            int n=128;
            var mask=new BufferedImage(n,n,BufferedImage.TYPE_INT_ARGB);
            for(int y=0;y<n;y++)for(int x=0;x<n;x++){
                double sum=0;
                for(int j=0;j<4;j++)for(int i=0;i<4;i++)
                    sum+=coverage(name,(x*4+i+.5)/(2*n)-1,(y*4+j+.5)/(2*n)-1);
                int rgb=name.equals("flame")?0xff5314:0xffffff;
                if(name.equals("flame")){
                    double u=2.*x/n-1,v=2.*y/n-1;
                    double inner=abs(u+.09*sin(5*v))/.33;
                    if(inner<1 && v>-.28+inner)rgb=0xffdf66;
                    if(inner<.55 && v>.18+inner)rgb=0xffffdf;
                }
                mask.setRGB(x,y,((int)round(255*sum/16)<<24)|rgb);
            }
            ImageIO.write(mask,"png",dir.resolve("spell_"+name+".png").toFile());
        }
    }
}
