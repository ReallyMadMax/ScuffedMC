package steel.heritage;

import static java.lang.Math.*;
import java.util.function.DoubleBinaryOperator;
import steel.heritage.ElementMotion.Plot;

/** Fold connected strokes over terrain edges in spell-local coordinates. */
final class SurfacePlot implements Plot {
    private final Plot mesh;
    private final DoubleBinaryOperator height;
    private final double radius;
    private final boolean anchored;
    private int budget=256;
    private boolean stroke,atStart;
    private Point first,last;
    private record Point(double x,double y,double z,double half,int color,double floor){}

    SurfacePlot(Plot mesh,DoubleBinaryOperator height,double radius,boolean anchored){
        this.mesh=mesh;
        this.height=height;
        this.radius=radius;
        this.anchored=anchored;
    }

    @Override public void beginStroke(){
        first=last=null;
        stroke=atStart=true;
    }
    @Override public void endStroke(boolean closed){
        if(closed && first!=null && last!=null)join(last,first);
        first=last=null;
        stroke=false;
    }

    @Override public void shape(ElementMotion.Shape shape,double x,double y,double z,double size,double angle,double tilt,int rgb){
        double floor=height.applyAsDouble(x,z);
        boolean rooted=shape.floorFlame() || shape==ElementMotion.Shape.ICEBERG
                || shape==ElementMotion.Shape.PINNACLE || shape==ElementMotion.Shape.BOULDER || shape==ElementMotion.Shape.STONE
                || shape==ElementMotion.Shape.VENOM_FOAM || shape==ElementMotion.Shape.DIVINE_SWORD
                || shape==ElementMotion.Shape.SABRE || shape==ElementMotion.Shape.GREATSWORD
                || shape==ElementMotion.Shape.ICE_SPIRE;
        if(!Double.isFinite(floor)){
            if(anchored || rooted || y<.22)return;
            floor=0;
        }
        double lift=anchored?1:clamp(1-(rooted?y-size:y)*.85,0,1);
        mesh.shape(shape,x,max(floor+.02,y+lift*floor),z,size,angle,tilt,rgb);
    }

    @Override public void block(double x,double y,double z,double half,double spin,int color){
        double floor=height.applyAsDouble(x,z);
        if(!Double.isFinite(floor)){
            if(!anchored && y>=.22)mesh.block(x,y,z,half,spin,color);
            atStart=false;
            last=null;
            return;
        }
        double lift=anchored?1:clamp(1-y*.85,0,1);
        double projected=max(floor+.02,y+lift*floor);
        mesh.block(x,projected,z,half,spin,color);
        // Join neighboring roots but never pull free-floating sparks down a cliff.
        if(!stroke && (y>.19 || !anchored && y>.12)){
            last=null;
            return;
        }
        var point=new Point(x,projected-floor,z,half,color,floor);
        if(last!=null)join(last,point);
        if(stroke && atStart)first=point;
        atStart=false;
        last=point;
    }

    private void join(Point a,Point b){
        if(budget<=0 || (!stroke && a.floor==b.floor))return;
        double dx=b.x-a.x,dz=b.z-a.z;
        double distance=hypot(dx,dz);
        if(!stroke && (distance>.19 || abs(a.y-b.y)>.09))return;
        double half=.92*min(a.half,b.half);
        if(half*radius<.008 || distance<1e-6)return;
        // Trace short intervals so a single segment can step over multiple risers.
        int n=clamp((int)ceil(distance*radius*10),1,64);
        double prev=a.floor,from=0;
        for(int i=1;i<=n && budget>0;i++){
            double lo=(i-1.)/n,hi=(double)i/n;
            double next=i==n?b.floor:height.applyAsDouble(a.x+dx*hi,a.z+dz*hi);
            if(!Double.isFinite(next))return;
            if(next==prev)continue;
            for(int k=0;k<8;k++){
                double mid=(lo+hi)*.5;
                double h=height.applyAsDouble(a.x+dx*mid,a.z+dz*mid);
                if(!Double.isFinite(h))return;
                if(h==prev)lo=mid;else hi=mid;
            }
            // Move the vertical run onto the exposed (lower) side of the face.
            double edge=prev<next?lo:hi;
            double foot=clamp(edge+copySign(.78*half/distance,prev-next),0,1);
            double low=min(prev,next),high=max(prev,next);
            double y=a.y+(b.y-a.y)*edge;
            double x=a.x+dx*foot,z=a.z+dz*foot;
            int tint=ElementFusion.mix(a.color,b.color,edge);
            int steps=clamp((int)ceil((high-low)/(1.55*half)),1,32);
            for(int j=0;j<=steps && budget>0;j++){
                mesh.block(x,low+y+(high-low)*j/steps,z,half,0,tint);
                budget--;
            }
            fill(a,b,from,foot,prev,half,distance);
            from=foot;
            prev=next;
        }
        if(from>0 || prev!=a.floor)fill(a,b,from,1,prev,half,distance);
    }

    // Keep normal spacing on flat strokes. Only close gaps beside a riser.
    private void fill(Point a,Point b,double start,double end,double floor,double half,double distance){
        int n=min(24,(int)ceil(abs(end-start)*distance/(1.55*half)));
        for(int j=1;j<n && budget>0;j++){
            double f=start+(end-start)*j/n;
            mesh.block(a.x+(b.x-a.x)*f,floor+a.y+(b.y-a.y)*f,a.z+(b.z-a.z)*f,
                half,0,ElementFusion.mix(a.color,b.color,f));
            budget--;
        }
    }
}
