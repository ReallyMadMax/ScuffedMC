package steel.heritage;

import java.util.Set;
import net.minecraft.world.phys.Vec3;
import steel.heritage.ModifierMotion.Phase;
import steel.heritage.WandEffects.Tone;
import steel.heritage.ElementMotion.Shape;
import steel.heritage.ModifierMotion.Rune;

/** Endpoint isolation and geometry checks for floor, wall and vertical shots. */
public final class ModifierPhaseCheck {
    public static void main(String[] args){
        net.minecraft.SharedConstants.tryDetectVersion();
        net.minecraft.server.Bootstrap.bootStrap();
        for(int duration:new int[]{80,120,800}){
            double previous=0;
            for(int frame=0;frame<=duration;frame++){
                double t=WandVolume.sustainedTime(frame,duration);
                if(t<previous || t>1 || (frame>=9 && frame<=duration-9 && (t<.35 || t>.65)))
                    throw new AssertionError("Lingering formation phase "+frame+" / "+duration);
                previous=t;
            }
            if(previous!=1)throw new AssertionError("Lingering expiration");
        }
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
        var shield=new SpellMotion(3.75f,1,1,1,1,Set.of("Barrier","Size","Power"));
        var support=new SpellMotion(2.5f,1,1,1,1,Set.of("Mend","Wall"));
        if(new ModifierMotion(shield,Phase.UTILITY).ticks!=0 ||
                new ModifierMotion(shield,Phase.BURST).ticks==0 ||
                new ModifierMotion(support,Phase.UTILITY).ticks==0)
            throw new AssertionError("Utility glyphs and damaging bursts must stay separate");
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
        checkFusionBeams();
        checkWaterDirection();
        var axis=new Vec3(0,0,12);
        for(var tones:new WandEffects.Tone[][]{{WandEffects.Tone.Void},{WandEffects.Tone.Dark},
                {WandEffects.Tone.Fire},{WandEffects.Tone.Fire,WandEffects.Tone.Water}}){
            double[] widths=new double[3];
            for(int i=0;i<3;i++){
                int index=i;
                var beam=new ChannelMotion(tones,axis,new float[]{2.5f,5f,7.5f}[i],10,true);
                beam.draw((x,y,z,size,roll,rgb)->widths[index]+=size,.4,0);
            }
            if(widths[0]<=0 || Math.abs(widths[1]/widths[0]-2)>.001 || Math.abs(widths[2]/widths[0]-3)>.001)
                throw new AssertionError("Channel width "+java.util.Arrays.toString(tones));
        }
        new ChannelMotion(new WandEffects.Tone[]{WandEffects.Tone.Void},axis,2.5f,10,true)
            .draw((x,y,z,size,roll,rgb)->{
                if(x!=0 || y!=0 || z!=6)throw new AssertionError("Bounce offset");
            },.4,0);
        System.out.println("Modifier event and channel beam checks passed");
    }

    private static void checkWaterDirection(){
        for(var delta:new Vec3[]{new Vec3(0,12,0),new Vec3(0,-12,0),new Vec3(-9,0,0),new Vec3(4,3,-8)}){
            for(var other:Tone.values()){
                if(other==Tone.Water || other==Tone.Earth || other==Tone.Fire || other==Tone.Divine)continue;
                var beam=new ChannelMotion(new Tone[]{Tone.Water,other},delta,2.5f,80,true);
                var check=new ElementMotion.Plot(){
                    int drops;
                    public void block(double x,double y,double z,double size,double angle,int rgb){}
                    public void shape(Shape shape,double x,double y,double z,double size,double yaw,double pitch,int rgb){
                        if(shape!=Shape.ICE_DROP && shape!=Shape.DROP)return;
                        var forward=new Vec3(-Math.sin(yaw)*Math.sin(pitch),-Math.cos(pitch),-Math.cos(yaw)*Math.sin(pitch));
                        if(!(forward.dot(delta.normalize())>.999999))throw new AssertionError(other+" drop direction");
                        drops++;
                    }
                };
                beam.draw(check,.4,0);
                if(check.drops==0)throw new AssertionError(other+" lost its drops");
            }
        }
    }

    private static void checkFusionBeams(){
        var signatures=new java.util.HashSet<Long>();
        Long steam=null;
        var delta=new Vec3(0,0,11.5);
        for(var a:WandEffects.Tone.values())for(var b:WandEffects.Tone.values()){
            if(a.ordinal()>=b.ordinal() || a==WandEffects.Tone.Divine || b==WandEffects.Tone.Divine)continue;
            var forward=new ChannelMotion(new WandEffects.Tone[]{a,b},delta,2.5f,60);
            var reverse=new ChannelMotion(new WandEffects.Tone[]{b,a},delta,2.5f,60);
            long signature=0;
            var motion=new java.util.HashSet<Long>();
            for(int frame=0;frame<12;frame++){
                var u=new ElementFusionCheck.Sample();
                var v=new ElementFusionCheck.Sample();
                forward.draw(u,frame/12.,0);
                reverse.draw(v,frame/12.,0);
                if(u.hash!=v.hash || u.count!=v.count || u.count==0 || u.count>600)
                    throw new AssertionError(a+" + "+b+" order or geometry");
                motion.add(u.hash);
                signature=signature*31+u.hash;
            }
            if(a==WandEffects.Tone.Fire && (b==WandEffects.Tone.Water || b==WandEffects.Tone.Ice)){
                if(steam!=null){
                    if(steam!=signature)throw new AssertionError("Steam mismatch");
                    continue;
                }
                steam=signature;
            }
            if(motion.size()<10 || !signatures.add(signature))throw new AssertionError(a+" + "+b+" repeated motion");
        }
        if(signatures.size()!=65)throw new AssertionError("Unexpected number of reaction beams");
    }
}
