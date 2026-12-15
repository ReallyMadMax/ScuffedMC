package steel.heritage;

import java.util.HashSet;
import steel.heritage.ElementMotion.Shape;

public class QuenchVolumeCheck {
    public static void main(String[] args) {
        var berg=QuenchVolume.get(Shape.ICEBERG);
        if(berg==null || berg.sides[4].length<100)throw new AssertionError("missing iceberg base");
        for(var panel:berg.sides[4])
            if(Math.abs(panel.y()-berg.half+1)>.001)throw new AssertionError("floating ice");
        var frames=new HashSet<Integer>();
        for(Shape shape:Shape.values()) {
            var model=QuenchVolume.get(shape);
            if(model==null)continue;
            int count=0;
            float low=1,high=-1;
            for(var side:model.sides){
                if(side.length==0)throw new AssertionError("missing side "+shape);
                count+=side.length;
                for(var face:side){
                    low=Math.min(low,face.y()-model.half);
                    high=Math.max(high,face.y()+model.half);
                }
            }
            if(shape.floorFlame()){
                if(Math.abs(low+1)>.001 || high<.1)throw new AssertionError(shape);
                frames.add(java.util.Arrays.deepHashCode(model.sides));
            }
            System.out.println(shape+" "+count+" exterior faces");
        }
        if(frames.size()!=8)throw new AssertionError("missing flame animation");
    }
}
