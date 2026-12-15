import java.awt.image.BufferedImage;
import javax.imageio.ImageIO;
import java.io.File;
import static java.lang.Math.*;

/** Paired layers for Mythic fire, Unique wings and Divine orbits. */
public final class BakeRarity {
    static final int SIZE=36, FRAMES=32;
    static final int[] ROSE={0x560e36,0x981641,0xe72b59,0xff6080,0xffaf8e,0xffffcd};
    static void wings(BufferedImage sheet,int f){
        double t=TAU*f/FRAMES;
        for(int k=3;k>=0;k--){
            int reach=17-k;
            double tip=5+k*3.8+1.6*sin(t-.3*k);
            for(int dx=4;dx<=reach;dx++){
                double u=(dx-4.)/(reach-4);
                int y=(int)round(11+k+(tip-11-k)*u*u*(3-2*u));
                int thickness=(int)round(2+3*(1-u)+sin(PI*u));
                for(int j=-1;j<=thickness;j++){
                    int shade=j<0||j==thickness?0:j==0?4:j==1?3:j<=thickness/2?2:1;
                    if(j==0 && (u>.88||cos(t*2-u*6-k)>.84))shade=5;
                    int rgba=0xff000000|ROSE[shade];
                    sheet.setRGB(f*SIZE+17-dx,2*SIZE+y+j,rgba);
                    sheet.setRGB(f*SIZE+18+dx,2*SIZE+y+j,rgba);
                }
            }
        }
    }

    // Small gold circlet with a rose-cut stone. Keep the crest above the item
    // so the same silhouette reads against both a solid block and a thin shaft.
    static final String[] CREST={
        "......gg......",
        ".....gwwg.....",
        "g....gppg....g",
        "wg..gprrpg..gw",
        "ggggwrrrrwgggg",
        ".agggprrpggga.",
        ".agwwgppgwwga.",
        "..agggwwggga..",
        "..aaaaaaaaaa.."
    };
    static void crest(BufferedImage sheet,int f){
        for(int y=0;y<CREST.length;y++)for(int x=0;x<14;x++){
            int color=switch(CREST[y].charAt(x)){
                case 'a' -> 0x9d3826;
                case 'g' -> abs(f-x-4)<2?0xfffbd9:0xffb744;
                case 'w' -> 0xfff7c1;
                case 'p' -> 0xff8396;
                case 'r' -> 0xc81750;
                default -> 0;
            };
            if(color!=0)sheet.setRGB(f*SIZE+11+x,3*SIZE+1+y,0xff000000|color);
        }
    }

    // A 30-degree view compresses the circular orbit to half its height.
    static void halo(BufferedImage sheet,int f,int half){
        double t=TAU*f/FRAMES;
        for(int pass=0;pass<2;pass++)for(int i=0;i<=128;i++){
            double a=PI*(i/128.+1-half);
            int x=(int)round(17.5+16*cos(a)),y=(int)round(17.5+8*sin(a));
            double wave=.5+.5*sin(13*a-3*t+1.4*sin(5*a+t));
            double flare=pow(wave,3)*(.65+.35*cos(7*a+2*t));
            int height=(int)round(1+flare*6);
            int ox=f*SIZE+x,oy=half*SIZE+y;
            if(pass==0){
                sheet.setRGB(ox,oy+1,0xeaff176b);
                sheet.setRGB(ox,oy+2,0x70ce0b7c);
                for(int j=1;j<=height;j++){
                    int bend=(int)round(.28*j*sin(6*a+3*t));
                    int color=j==height?0xcfff267a:j<=height*.45?0xffff86c7:0xffff3188;
                    sheet.setRGB(f*SIZE+clamp(x+bend,0,35),oy-j,color);
                }
            }else{
                sheet.setRGB(ox,oy,cos(4*a-2*t)>.2?0xffffffe1:0xffffb7eb);
            }
        }
    }
    // Two tilted paths cross behind the icon and reappear over its lower edges.
    static void divine(BufferedImage sheet,int f){
        double t=TAU*f/FRAMES;
        // Gilded arcs sit behind the moving paths, framing even a cyan item.
        for(int i=0;i<4;i++){
            for(int j=-10;j<=10;j++){
                double a=i*PI/2+j*.034;
                int x=(int)round(17.5+16*cos(a)),y=(int)round(17.5+16*sin(a));
                int color=cos(2*t-j*.2)>.4?0xfffff9bd:0xffffad40;
                sheet.setRGB(f*SIZE+x,4*SIZE+y,color);
            }
        }
        for(int sign:new int[]{-1,1}){
            for(int j=0;j<180;j++){
                double a=TAU*j/180;
                double x=17.5+15*cos(a),y=17.5+10*sin(a)+sign*6*cos(a);
                int row=sin(a)<0?4:5;
                double tail=(t+TAU-a+(sign<0?PI:0))%TAU;
                int color=tail<.5?0xffdfffff:tail<1.3?0xee5efaff:0xda269cfa;
                sheet.setRGB(f*SIZE+(int)round(x),row*SIZE+(int)round(y),color);
            }
        }
        for(int i=0;i<4;i++){
            int cx=i%2==0?6:29,cy=i<2?6:29;
            int radius=cos(2*t+i*PI)>.4?4:3;
            for(int dx=-2;dx<=2;dx++)for(int dy=-radius;dy<=radius;dy++){
                int d=abs(dx)*2+abs(dy);
                if(d>radius)continue;
                int color=d<2?0xffffffff:d<3?0xffffe887:0xffffa420;
                sheet.setRGB(f*SIZE+cx+dx,5*SIZE+cy+dy,color);
            }
            double a=t+i*PI/2;
            int x=(int)round(17.5+15*cos(a));
            int y=(int)round(17.5+10*sin(a)+(i%2==0?6:-6)*cos(a));
            for(int k=-2;k<=2;k++){
                int color=k==0?0xffffffff:abs(k)==1?0xffa4ffff:0xff36caff;
                sheet.setRGB(f*SIZE+x+k,5*SIZE+y,color);
                sheet.setRGB(f*SIZE+x,5*SIZE+y+k,color);
            }
        }
    }

    public static void main(String[] args)throws Exception{
        var atlas=new BufferedImage(SIZE*FRAMES,6*SIZE,BufferedImage.TYPE_INT_ARGB);
        for(int f=0;f<FRAMES;f++){
            halo(atlas,f,0);
            halo(atlas,f,1);
            divine(atlas,f);
            wings(atlas,f);
            crest(atlas,f);
        }
        ImageIO.write(atlas,"png",new File(args[0]));
    }
}
