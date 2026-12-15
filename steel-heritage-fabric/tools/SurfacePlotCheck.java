package steel.heritage;

import java.util.ArrayList;
import java.util.function.DoubleBinaryOperator;

public final class SurfacePlotCheck {
    record Pixel(double x,double y,double z){}
    static final ArrayList<Pixel> pixels=new ArrayList<>();
    static SurfacePlot plot(DoubleBinaryOperator heights){
        pixels.clear();
        return new SurfacePlot((x,y,z,h,a,c)->pixels.add(new Pixel(x,y,z)),heights,1,true);
    }
    static void point(SurfacePlot plot,double x,double z){
        plot.block(x,.045,z,.04,0,0x77ffff);
    }
    static void checkStep(double height,boolean reverse){
        SurfacePlot p=plot((x,z)->x<0?0:height);
        p.beginStroke();
        point(p,reverse?.28:-.28,0);
        point(p,reverse?-.28:.28,0);
        p.endStroke(false);
        for(double y=.045;y<=height+.045;y+=.01){
            final double target=y;
            if(pixels.stream().noneMatch(q->q.x<0&&q.x>-.05&&Math.abs(q.y-target)<.04))
                throw new AssertionError("open edge "+target);
        }
    }
    public static void main(String[] args){
        for(boolean reverse:new boolean[]{true,false}){
            checkStep(.5,reverse);
            checkStep(1,reverse);
        }
        var p=plot((x,z)->Math.abs(x)<.08?Double.NaN:x<0?0:1);
        p.beginStroke();
        point(p,-.25,0);point(p,.25,0);
        p.endStroke(false);
        if(pixels.size()!=2)throw new AssertionError("bridged missing floor");
        p=plot((x,z)->x<0?0:.5);
        p.beginStroke();
        point(p,-.2,0);point(p,-.2,.4);point(p,.2,.4);point(p,.2,0);
        int open=pixels.size();
        p.endStroke(true);
        if(open<8||pixels.size()<=open)throw new AssertionError("open loop");
        p=plot((x,z)->0);
        p.beginStroke();
        point(p,-.28,0);point(p,.28,0);
        p.endStroke(false);
        if(pixels.size()!=2)throw new AssertionError("changed flat stroke");
        pixels.clear();
        var ground=new SurfacePlot((x,y,z,h,a,c)->pixels.add(new Pixel(x,y-h,z)),
                (x,z)->x==0?Double.NaN:x*.5,1,false);
        for(int x=-1;x<=1;x++)ground.sprite(ElementMotion.Shape.BURN0,x,.25,0,.25,0,0xffffff);
        if(!pixels.equals(java.util.List.of(new Pixel(-1,-.5,0),new Pixel(1,.5,0))))
            throw new AssertionError("floating or buried ground fire");
        pixels.clear();
        var sword=new SurfacePlot((x,y,z,h,a,c)->pixels.add(new Pixel(x,y-h/3,z)),
                (x,z)->x*.5,1,false);
        for(int x=-1;x<=1;x++)sword.shape(ElementMotion.Shape.DIVINE_SWORD,x,.25,0,.75,0,0,0xffffff);
        if(!pixels.equals(java.util.List.of(new Pixel(-1,-.5,0),new Pixel(0,0,0),new Pixel(1,.5,0))))
            throw new AssertionError("sword burial depth must follow the surface");
        System.out.println("Step connections, ground fire and sword placement passed");
    }
}
