import org.joml.Vector3f;
import steel.heritage.FamiliarMotion;

/** Run with the asset baker on the classpath. Check the full combined orbit and pose cycle. */
public class FamiliarOrbitCheck {
    public static void main(String[] args){
        float minHeight=Float.POSITIVE_INFINITY,minSeparation=Float.POSITIVE_INFINITY;
        var p=new Vector3f();
        var models=java.util.Arrays.stream(FamiliarMotion.values()).map(BakeFamiliars::new).toList();
        // Prove separation for every pairing by projecting each rig onto the line between mounts.
        for(int ms=0;ms<25920;ms+=32){
            float gap=0;
            for(int side=0;side<2;side++){
                var m=FamiliarMotion.mount(side,true,ms);
                var other=FamiliarMotion.mount(1-side,true,ms);
                var axis=new Vector3f(m.x()-other.x(),m.y()-other.y(),m.z()-other.z()).normalize();
                float nearest=Float.POSITIVE_INFINITY;
                for(var model:models)for(int j=0;j<model.kind.parts();j++){
                    var pose=model.kind.pose(j,ms);
                    float scale=m.span()/48;
                    float padding=.867f*scale*model.kind.scale;
                    for(var c:model.bones.get(j).skin()){
                        pose.transformPosition(p.set(c.x(),-c.y(),c.z())).mul(scale).add(m.x(),m.y(),m.z());
                        minHeight=Math.min(minHeight,p.y-padding);
                        nearest=Math.min(nearest,axis.dot(p)-padding);
                    }
                }
                gap+=nearest;
            }
            minSeparation=Math.min(minSeparation,gap);
        }
        System.out.println("Minimum collar clearance "+(minHeight-13.4f)+", pair clearance "+minSeparation);
        if(minHeight<=13.4f || minSeparation<=0)throw new AssertionError("Overlapping orbit");
    }
}
