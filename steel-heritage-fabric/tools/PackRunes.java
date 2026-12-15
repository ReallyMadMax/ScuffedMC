import java.awt.image.BufferedImage;
import java.nio.file.*;
import javax.imageio.ImageIO;
import java.util.*;

/** Compile the fixed-layout rune chart into lossless, addressable game sprites.
 * Run with the pinned JDK from the project root: java tools/PackRunes.java chart.jpeg */
class PackRunes {
    static final String[] ELEMENTS="fire water earth air ice lightning void light dark nature venom cosmic".split(" ");
    static final String[] TIERS="common uncommon rare epic legendary mythic divine unique".split(" ");
    static final int[] X={195,292,389,486,583,680,778,875,972,1069,1166,1263};
    static final int[] Y={183,247,311,375,439,503,567,652};
    static final int CELL=96;
    static final int[] END={700,700,700,689,700,700,690,690,690,700,700,690};

    // Chart gutter and rounded stone borders are outside the source rectangles.
    // Key only background connected to the perimeter, preserving dark tile interiors.
    static BufferedImage sprite(BufferedImage chart,int row,int col){
        int w=row<4?52:84, h=row<7?52:END[col]-605;
        int top=row<7?Y[row]-26:605;
        var out=new BufferedImage(w,h,BufferedImage.TYPE_INT_ARGB);
        boolean[] seen=new boolean[w*h];
        var pending=new ArrayDeque<Integer>();
        for(int p=0;p<w*h;p++){
            int x=p%w,y=p/w;
            out.setRGB(x,y,chart.getRGB(X[col]-w/2+x,top+y));
            if(x==0||x==w-1||y==0||y==h-1)pending.add(p);
        }
        while(!pending.isEmpty()){
            int p=pending.removeFirst();
            if(seen[p])continue;
            seen[p]=true;
            int x=p%w,y=p/w,c=out.getRGB(x,y);
            int r=(c>>16)&255,g=(c>>8)&255,b=c&255;
            int d=Math.max(Math.abs(r-49),Math.max(Math.abs(g-59),Math.abs(b-71)));
            if(d>16)continue;
            out.setRGB(x,y,0);
            if(x>0)pending.add(p-1);
            if(x<w-1)pending.add(p+1);
            if(y>0)pending.add(p-w);
            if(y<h-1)pending.add(p+w);
        }
        // Ignore isolated JPEG flecks along the cell boundaries.
        Arrays.fill(seen,false);
        int[] group=new int[w*h];
        for(int start=0;start<w*h;start++){
            if(seen[start]||out.getRGB(start%w,start/w)==0)continue;
            int n=0;
            pending.add(start);
            while(!pending.isEmpty()){
                int p=pending.removeFirst(),x=p%w,y=p/w;
                if(seen[p]||out.getRGB(x,y)==0)continue;
                seen[p]=true;
                group[n++]=p;
                for(int b=Math.max(0,y-1);b<=Math.min(h-1,y+1);b++)
                    for(int a=Math.max(0,x-1);a<=Math.min(w-1,x+1);a++)pending.add(b*w+a);
            }
            if(n<6)for(int k=0;k<n;k++)out.setRGB(group[k]%w,group[k]/w,0);
        }
        return out;
    }
    public static void main(String[] args)throws Exception{
        var chart=ImageIO.read(Path.of(args[0]).toFile());
        if(chart.getWidth()!=1344||chart.getHeight()!=756)throw new IllegalArgumentException("Expected 1344x756 rune chart");
        var root=Path.of("src/main/resources/assets/steel_heritage/textures/gui");
        var atlas=new BufferedImage(CELL*12,CELL*8,BufferedImage.TYPE_INT_ARGB);
        var g=atlas.createGraphics();
        var entries=new StringJoiner(",\n");
        for(int i=0;i<8;i++)for(int j=0;j<12;j++){
            var tile=sprite(chart,i,j);
            int w=tile.getWidth(),h=tile.getHeight(),x=j*CELL+(CELL-w)/2,y=i*CELL+(CELL-h)/2;
            g.drawImage(tile,x,y,null);
            entries.add("    \"%s/%s\": {\"x\":%d,\"y\":%d,\"w\":%d,\"h\":%d,\"columns\":%d,\"rows\":%d}".formatted(
                TIERS[i],ELEMENTS[j],x,y,w,h,i<4?1:2,i==7?2:1));
        }
        g.dispose();
        ImageIO.write(atlas,"PNG",root.resolve("element_runes.png").toFile());
        Files.writeString(root.resolve("element_runes.json"),"{\n  \"texture\":\"steel_heritage:textures/gui/element_runes.png\",\n  \"sprites\":{\n"+entries+"\n  }\n}\n");
    }
}
