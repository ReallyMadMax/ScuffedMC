package steel.heritage;

import net.minecraft.client.gui.GuiGraphicsExtractor;
import org.joml.Matrix3x2f;
import static java.lang.Math.*;
import static steel.heritage.WandScreen.*;

/** Rows recede in depth. Each slab has an independent elevation, while
 * the socket tops stay anchored to the menu's actual item coordinates. */
final class BindingPlatform {
    private static int edge(int row,int col){
        return CENTER+round((col-5)*(25+row*.5f));
    }

    static void draw(GuiGraphicsExtractor g,long ms,double t) {
        double clock=ms*.002;
        double power=sin(t*PI);
        for(int row=0;row<8;row++){
            int y=22+row*9+row*row/3;
            int bottom=22+(row+1)*9+(row+1)*(row+1)/3;
            // A continuous stone bed shows through seams between moving slabs.
            g.fill(edge(row,0),y,edge(row,10),bottom+7,0xff25132f);
            for(int col=0;col<10;col++){
                double d=hypot(col-4.5,row-4.);
                double wave=d*1.26-clock-t*PI*5;
                float lift=(float)((1.2+power*6)*(1+sin(wave))*.5);
                int left=edge(row,col),w=edge(row,1)-edge(row,0);
                int h=bottom-y;
                g.pose().pushMatrix();
                g.pose().translate(left,y-lift);
                g.pose().mul(new Matrix3x2f(1,0,(col-4.5f)*.5f/h,1,0,0));
                g.fill(0,h-1,w,h+10,0xff150e23);
                g.fill(1,h,w-1,h+8,0xff331d45);
                g.fill(1,h+5,w-1,h+6,0xffa46b53);
                g.fill(0,0,w,h,0xff160b25);
                piece(g,0,0,w,h-1,474,346,142,60);
                g.fill(0,0,w,1,0x605f4280);
                g.fill(0,0,w,h-1,((int)(lift*12)<<24)|0xa053ff);
                if(row==0||row==7)piece(g,0,row==0?0:h-4,w,4,405,70,44,10);
                if(col==0||col==9)piece(g,col==0?0:w-4,0,4,h,298,175,11,128);
                if(row==0 || row==7){
                    int rim=row==0?1:h-2;
                    g.fill(0,rim,w,rim+1,0xffd19967);
                }
                if(col==0 || col==9){
                    int rim=col==0?2:w-2;
                    g.fill(rim,0,rim+1,h,0xffd19967);
                }
                if((col==0||col==9)&&(row==0||row==7)){
                    int u=col==0?298:944;
                    if(row==0)piece(g,0,0,w,h,u,70,102,100);
                    else {
                        // The inner upper quarter of each lower corner contains
                        // part of a slot on the source sheet. Leave the slab visible there.
                        int split=h/2, inset=round(w*28f/102);
                        piece(g,col==0?0:inset,0,w-inset,split,col==0?u:u+28,316,74,50);
                        piece(g,0,split,w,h-split,u,366,102,50);
                    }
                }
                g.pose().popMatrix();
            }
        }
        // Etched brass dial, rotating ticks and the binding wave.
        for(int i=0;i<200;i++){
            double a=i*PI/100+clock*.19+t*PI;
            int x=(int)round(CENTER+64*cos(a)),y=(int)round(HUB_Y+30*sin(a));
            g.fill(x,y,x+2,y+1,0xbdc28768);
            if(i%5==0){
                int u=(int)round(CENTER+68*cos(a)),v=(int)round(HUB_Y+32*sin(a));
                g.fill(u,v,u+2,v+(i%25==0?3:1),0xffffcf84);
            }
            double r=38+power*17+sin(clock)*3;
            x=(int)round(CENTER+r*cos(a)); y=(int)round(HUB_Y+r*.42*sin(a));
            g.fill(x,y,x+2,y+1,0xc9bc7aff);
            if(t>.65){
                double radius=(t-.65)*390;
                x=(int)round(CENTER+radius*cos(a)); y=(int)round(HUB_Y+radius*.37*sin(a));
                g.fill(x,y,x+3,y+2,((int)(650*(1-t))<<24)|0xffd5ff);
            }
        }
    }

    static void sideSocket(GuiGraphicsExtractor g,SocketLayout.Node node,boolean held){
        int x=node.left(),y=node.top(),w=node.width(),h=node.height();
        if(w<4 || h<4)return;
        g.fill(x,y+2,x+w,y+h+1,0xff241129);
        g.fill(x+1,y+2,x+w-1,y+h,0xff724738);
        piece(g,x,y,w,h-2,471,148,57,57);
        if(held)g.outline(x,y,w,h,0xffffe898);
    }

    static void socket(GuiGraphicsExtractor g,int i,int x,int y){
        int r=i==5?14:12;
        g.fill(x-r,y+6,x+r,y+14,0xff201124);
        g.fill(x-r+1,y+7,x+r-1,y+13,0xff764639);
        g.pose().pushMatrix();
        g.pose().translate(x,y);
        g.pose().mul(new Matrix3x2f(1,0,(x-CENTER)*.0019f,.88f,0,0));
        if(i==0)piece(g,-r,-r,2*r,2*r,639,302,65,65);
        else if(i==5)piece(g,-r,-r,2*r,2*r,638,195,67,66);
        else piece(g,-r,-r,2*r,2*r,471,148,57,57);
        g.pose().popMatrix();
    }
}
