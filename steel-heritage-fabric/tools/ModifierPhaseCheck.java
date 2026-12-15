package steel.heritage;

import java.util.Set;
import net.minecraft.world.phys.Vec3;
import steel.heritage.ModifierMotion.Phase;
import steel.heritage.ModifierMotion.Rune;

/** Endpoint isolation and geometry checks for floor, wall and vertical shots. */
public final class ModifierPhaseCheck {
    public static void main(String[] args){
        net.minecraft.SharedConstants.tryDetectVersion();
        net.minecraft.server.Bootstrap.bootStrap();
        for(var rune:Rune.values()){
            var spell=new SpellMotion(2.5f,1,1.25f,1,1,Set.of(rune.name()));
            for(var phase:new Phase[]{Phase.CAST,Phase.SELF,Phase.HIT,Phase.BURST}){
                var layer=new ModifierMotion(spell,phase);
                boolean visible=switch(rune){
                    case Channel,Reach,Homing,Swift,Sight,Focus,Power,Bounce,Pierce,Relay,Split,Echo -> false;
                    case Stasis -> phase==Phase.HIT;
                    default -> phase==Phase.HIT||phase==Phase.BURST;
                };
                if((layer.ticks>0)!=visible)throw new AssertionError(rune+" "+phase);
            }
        }
        for(String event:new String[]{"trail","bounce","power","pierce","relay","split","echo"}){
            for(Vec3 axis:new Vec3[]{new Vec3(0,1,0),new Vec3(0,0,1),new Vec3(-1,0,0)}){
                var frame=new ElementFusionCheck.Sample();
                var path=new PathMotion(event,axis,2.1,"RHSTF");
                path.draw(frame,.4);
                if(frame.count==0)throw new AssertionError(event);
                if(event.equals("bounce"))path.draw((x,y,z,h,a,c)->{
                    double offset=axis.dot(new Vec3(x,y,z));
                    if(offset<0 || offset>.2)throw new AssertionError("wave outside contact plane");
                },.4);
            }
        }
        for(var a:WandEffects.Tone.values())for(var b:WandEffects.Tone.values()){
            var tones=a==b?new WandEffects.Tone[]{a}:new WandEffects.Tone[]{a,b};
            for(var delta:new Vec3[]{new Vec3(0,12,0),new Vec3(0,-.1,0),new Vec3(160,2,1)}){
                var beam=new ChannelMotion(tones,delta,2.5f,10);
                var frame=new ElementFusionCheck.Sample();
                beam.draw(frame,.4,0);
                if(frame.count==0 || frame.count>600)throw new AssertionError("Beam budget");
            }
        }
        System.out.println("Modifier event and channel beam checks passed");
    }
}
