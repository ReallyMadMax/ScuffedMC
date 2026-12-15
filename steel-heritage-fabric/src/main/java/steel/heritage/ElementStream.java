package steel.heritage;

import net.minecraft.client.gui.GuiGraphicsExtractor;
import static java.lang.Math.*;
import static steel.heritage.WandScreen.*;

/** Sample the whole conduit from socket to hub, in screen-space pixels. */
final class ElementStream {
    private static void dot(GuiGraphicsExtractor g,int x,int y,int size,int argb){
        int u=x-size/2,v=y-size/2;
        g.fill(u,v,u+size,v+size,argb);
    }
    private static double fract(double x){return x-floor(x);}
    static void retract(GuiGraphicsExtractor g,SocketLayout.Node node){
        int alpha=Math.min(170,node.width()*8);
        int dx=CENTER-node.x();
        for(int i=0;i<Math.abs(dx);i++){
            double f=i/(double)Math.abs(dx);
            int x=node.x()+Integer.signum(dx)*i;
            int y=(int)round(node.y()+(HUB_Y-node.y())*f*f*(3-2*f));
            dot(g,x,y,1,(alpha<<24)|0xc48cf5);
        }
    }

    static void draw(GuiGraphicsExtractor g,int sx,int sy,int slot,boolean full,int rgb,
                     WandEffects.Tone tone,long ms,double progress){
        int width=abs(CENTER-sx),dir=Integer.signum(CENTER-sx);
        double time=ms*.004+slot*1.68+progress*12;
        int prev=sy;
        for(int j=0;j<=width;j++){
            double f=j/(double)width;
            int x=sx+j*dir;
            int y=(int)round(sy+(HUB_Y-sy)*f*f*(3-2*f));
            double a=time-j*.21;
            int wave=(int)round(2*sin(a));
            double life=fract(time*.37+j*.618);
            int lo=min(prev,y),hi=max(prev,y);
            prev=y;
            if(!full || tone==null){
                int c=full?rgb:0xc48cf5;
                g.fill(x,lo-1,x+1,hi+2,0x45000000|c);
                g.fill(x,lo,x+1,hi+1,(full?0xff000000:0xbb000000)|c);
                if(full && fract(time*.32-f*2)<.09)dot(g,x,y,2,0xfffff1df);
                continue;
            }
            if(j<9)continue;
            switch(tone){
                case Fire -> {
                    double flame=sin(j*.68-time*1.8)+.6*cos(j*.33-time*2.4)+.35*sin(j*2-time);
                    int h=(int)(8+flame*3.6);
                    g.fill(x,y-h-3,x+1,y+4,0x44ff3700);
                    g.fill(x,y-h,x+1,y+2,0xfaff4511);
                    g.fill(x,y-h*2/3,x+1,y+1,0xffffa314);
                    g.fill(x,y-h/3,x+1,y+1,0xfffff38a);
                    if(j%5==0)dot(g,x+(int)(life*5),y-5-(int)(life*12),1,0xffffb833);
                }
                case Venom -> {
                    g.fill(x,y-3+wave/2,x+1,y+3,0x833dce13);
                    g.fill(x,y-1+wave/2,x+1,y+1,0xffa7ff2b);
                    if(j%3==0){
                        int u=x+(int)(sin(time+j)*2),v=y-1-(int)(life*14);
                        int alpha=(int)(245*(1-life));
                        dot(g,u,v,5,(alpha/3<<24)|0x54ec16);
                        dot(g,u,v,life<.65?3:1,(alpha<<24)|0x92ff16);
                        dot(g,u,v-1,1,(alpha<<24)|0xeeffaf);
                    }
                }
                case Air -> {
                    for(int k=-1;k<=1;k++){
                        double gust=a*.74+k*.86;
                        int v=y+k*3+(int)round(2.3*sin(gust));
                        int opacity=(int)(145+99*cos(gust*.5));
                        g.fill(x,v-2,x+1,v+3,(opacity/4<<24)|0x93faff);
                        dot(g,x,v,1,(opacity<<24)|0xddffff);
                        if(k==0 && fract(time*.33-j/38.)<.027){
                            for(int n=0;n<16;n++){
                                double angle=n*.34,r=4-n*.17;
                                dot(g,x+(int)round(r*sin(angle)),v-4+(int)round(r*cos(angle)),1,0xbadfffff);
                            }
                        }
                    }
                    if(fract(time*.52-j*.027)<.19)dot(g,x,y+wave,1,0xc0ffffff);
                }
                case Lightning -> {
                    double tick=floor(time*3);
                    int v=y+(int)(sin(floor(j/6.)*23+tick)*4);
                    int last=y+(int)(sin(floor((j-1)/6.)*23+tick)*4);
                    g.fill(x,min(v,last)-2,x+1,max(v,last)+3,0x70ffcb00);
                    g.fill(x,min(v,last),x+1,max(v,last)+1,0xfffffead);
                }
                case Ice -> {
                    g.fill(x,y-2,x+1,y+2,0xee4ecfff);
                    int h=(int)((1+cos(j*.8))*(3+sin(a)));
                    g.fill(x,y-h-1,x+1,y,j%8<4?0xffc8ffff:0xff73eaff);
                    if(j%6==0)dot(g,x,y-h,1,0xffffffff);
                }
                case Water -> {
                    int crest=y+(int)(sin(a*1.7)*2.5);
                    g.fill(x,crest,x+1,y+4,0xc5207aff);
                    dot(g,x,crest,2,0xff66dcff);
                    if(j%4==0)dot(g,x,crest-(int)(sin(life*PI)*5),1,0xffcaffff);
                }
                case Nature -> {
                    dot(g,x,y+wave,2,0xff58c648);
                    dot(g,x,y-wave,1,0xffcdf255);
                    if(j%7==0)dot(g,x,y+wave*2,3,0xff89ed52);
                }
                case Earth -> {
                    if(j%5==0){
                        dot(g,x,y+wave,5,0xff854532);
                        dot(g,x,y+wave-2,4,0xffe2a660);
                        dot(g,x+2,y+wave-5,1,0xfffee3a7);
                    }
                }
                case Void -> {
                    int orbit=(int)round(4*sin(a*1.5));
                    dot(g,x,y,5,0xdc10051b);
                    dot(g,x,y+orbit,2,0xffb769ff);
                    dot(g,x,y-orbit,1,0xffdaacff);
                }
                case Cosmic -> {
                    int orbit=(int)round(5*sin(a*.78));
                    dot(g,x,y+orbit,2,0xffc585ff);
                    dot(g,x,y-orbit,1,0xff74bdff);
                    if(fract(j/21.-time*.28)<.06)dot(g,x,y+orbit,3,0xfffdf5ff);
                }
                case Dark -> {
                    int h=(int)round(4+2*cos(a*1.3));
                    g.fill(x,y+wave-h,x+1,y+wave+h,0xc1311058);
                    dot(g,x,y+wave,4,0xff160c27);
                    dot(g,x,y+wave-h,1,0xff9655db);
                }
                case Light -> {
                    double ray=pow(max(0,cos(a*1.2)),8);
                    int h=1+(int)round(6*ray);
                    g.fill(x,y-h,x+1,y+h+1,0x9ffff7ac);
                    dot(g,x,y,2,0xfffffff5);
                }
                case Divine -> {
                    int lift=(int)round(4+sin(a));
                    dot(g,x,y-lift,2,0xffffc435);
                    dot(g,x,y+lift,2,0xffffc435);
                    if(j%9==0)g.fill(x,y-lift,x+1,y+lift,0xfffffbd5);
                    if(fract(time*.27-j/16.)<.09)dot(g,x,y,3,0xffffec91);
                }
            }
        }
    }
}
