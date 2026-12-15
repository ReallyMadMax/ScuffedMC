package steel.heritage;

import java.util.HashSet;
import net.minecraft.core.BlockPos;
import java.util.EnumMap;
import steel.heritage.ElementMotion.Shape;
import steel.heritage.WandEffects.Tone;

/** Run with the game and built mod on the classpath. No renderer or world required. */
public final class ElementMotionCheck {
    static final class Sample implements ElementMotion.Plot {
        int count,swords;
        double coreRadius;
        final EnumMap<Shape,Integer> shapes=new EnumMap<>(Shape.class);
        int number(Shape shape){return shapes.getOrDefault(shape,0);}
        record Pose(double x,double y,double z,double size,double angle,double tilt){}
        Pose sword;
        Double haloAngle;
        long hash,path;
        int flames,otherShapes,drops,ripples;
        @Override public void endStroke(boolean closed){if(closed)ripples++;}
        public void shape(ElementMotion.Shape shape,double x,double y,double z,double size,double angle,double tilt,int rgb){
            shapes.merge(shape,1,Integer::sum);
            if(shape==Shape.DISC)coreRadius=size;
            if(shape==ElementMotion.Shape.DIVINE_SWORD){
                swords++;
                sword=new Pose(x,y,z,size,angle,tilt);
            }
            if(shape==ElementMotion.Shape.ARC && haloAngle==null)haloAngle=angle;
            if(shape==ElementMotion.Shape.DROP)drops++;
            if(shape.floorFlame())flames++;
            else otherShapes++;
            block(x,y,z,size,angle,rgb);
        }
        public void block(double x,double y,double z,double size,double angle,int rgb) {
            if(!Double.isFinite(x+y+z+size+angle) || size<0 || ++count>500)
                throw new AssertionError("invalid geometry or budget exceeded");
            path=31*path+Double.doubleToLongBits(x+2*y+3*z);
            hash=31*hash+Double.doubleToLongBits(x+2*y+3*z+size);
        }
    }
    static Sample peak(Tone tone){
        var sample=new Sample();
        new ElementMotion(sample,tone,.6,0).draw(tone);
        return sample;
    }
    static void checkBaseShapes(){
        var earth=peak(Tone.Earth);
        if(earth.number(Shape.BOULDER)!=1 || earth.number(Shape.STONE)<2)
            throw new AssertionError("missing boulder cluster");
        var seed=new Sample();
        new ElementMotion(seed,Tone.Nature,.13,0).draw(Tone.Nature);
        var tree=peak(Tone.Nature);
        if(seed.number(Shape.SPROUT)!=2 || seed.number(Shape.CANOPY)!=0 ||
                tree.number(Shape.OAK)!=1 || tree.number(Shape.SPROUT)!=0)
            throw new AssertionError("expected a sprout followed by a leafy tree");
        if(SpellMotion.visualTicks(20)!=25 || SpellMotion.visualTicks(37)!=47)
            throw new AssertionError("spell animation duration");
        var light=peak(Tone.Light);
        var held=new Sample();
        new ElementMotion(held,Tone.Light,.4,0).draw(Tone.Light);
        if(light.number(Shape.BEAM)!=8 || light.count!=8+9*16+1 || held.hash!=light.hash)
            throw new AssertionError("Light needs eight steady translucent beams and nine voxel rays");
        var dark=peak(Tone.Dark);
        var abyss=peak(Tone.Void);
        if(dark.coreRadius<=0 || abyss.coreRadius!=0 || abyss.count!=1 || abyss.number(Shape.RIFT7)!=1)
            throw new AssertionError("only Dark should use the singularity");
        for(double t:new double[]{.80,.90,.96,.99}){
            var closing=new Sample();
            new ElementMotion(closing,Tone.Void,t,0).draw(Tone.Void);
            if(closing.hash!=abyss.hash || (t>=.90 && closing.number(Shape.RIFT0)!=1))
                throw new AssertionError("Void must close and fade at full height");
        }
        if(DarkFields.extent(0,38)>=DarkFields.extent(2,38) || DarkFields.extent(10,38)!=1 ||
                DarkFields.extent(28,38)<=DarkFields.extent(32,38) || DarkFields.extent(34,38)!=0)
            throw new AssertionError("Dark should spread and contract before the particle expires");
        if(QuenchVolume.get(Shape.RIFT7).portal.length<20 || QuenchVolume.get(Shape.RIFT0).portal.length!=0)
            throw new AssertionError("portal aperture must open and close");
        for(int age=0;age<38;age++){
            double elapsed=(age+1)/SpellMotion.VISUAL_DURATION;
            var frame=new Sample();
            new ElementMotion(frame,Tone.Void,ElementMotion.impactTime(Math.min(1,elapsed/30),elapsed),0).draw(Tone.Void);
            int width=frame.shapes.keySet().iterator().next().riftFrame();
            if(DarkFields.reach(age,30,true)!=width/7. || DarkFields.reach(age,30,false)!=DarkFields.extent(age,38))
                throw new AssertionError("lighting out of sync at tick "+age);
        }
        for(Tone tone:new Tone[]{Tone.Fire,Tone.Lightning,Tone.Light,Tone.Divine}){
            int duration=SpellMotion.visualTicks(ElementMotion.ticks(tone));
            int first=Fireflies.brightness(0,duration);
            int last=Fireflies.brightness(Math.round(duration*.89)-1,duration);
            if(first<=0 || first>=15 || last<=0 || last>=15 ||
                    Fireflies.brightness(duration/2,duration)!=15 || Fireflies.brightness(duration,duration)!=0)
                throw new AssertionError("missing light ramp for "+tone);
        }
        var center=new BlockPos(-3,105,7);
        double edge=DarkFields.factor(center,6,center.east(4));
        if(DarkFields.factor(center,6,center)!=0 || edge<=0 || edge>=1 ||
                edge!=DarkFields.factor(center,6,center.below(4)) ||
                DarkFields.factor(center,6,center.north(6))!=1 ||
                DarkFields.factor(center,6,center.south(9))!=1)
            throw new AssertionError("Dark should fade out symmetrically within its radius");
        var cosmic=peak(Tone.Cosmic);
        for(var shape:new Shape[]{Shape.STAR,Shape.RINGED_PLANET,Shape.OCEAN_PLANET,Shape.LAVA_PLANET})
            if(cosmic.number(shape)!=1)throw new AssertionError("missing orbital shape "+shape);
    }
    static void checkVariation(){
        boolean single=false,twin=false;
        for(Tone tone:Tone.values()){
            var sequences=new HashSet<Long>();
            for(long seed=0;seed<128;seed++){
                long fingerprint=1;
                Sample.Pose planted=null;
                for(int step=1;step<20;step++){
                    double t=step/20.;
                    Sample frame=new Sample(),replay=new Sample();
                    new ElementMotion(frame,tone,t,seed).draw(tone);
                    new ElementMotion(replay,tone,t,seed).draw(tone);
                    if(frame.hash!=replay.hash || !frame.shapes.equals(replay.shapes))
                        throw new AssertionError("unstable frame "+tone);
                    if(tone==Tone.Divine){
                        if(frame.swords!=1 || planted!=null && !planted.equals(frame.sword))
                            throw new AssertionError("sword moved within cast");
                        planted=frame.sword;
                    }
                    if(tone==Tone.Air){
                        single|=frame.count==187;
                        twin|=frame.count==352;
                    }
                    fingerprint=31*fingerprint+frame.hash;
                }
                if(!sequences.add(fingerprint))throw new AssertionError("repeated seed pattern "+tone);
            }
        }
        if(!single || !twin)throw new AssertionError("expected single and twin funnels");
        System.out.println("128 distinct, repeatable casts checked for each base element");
    }
    public static void main(String[] args) {
        net.minecraft.SharedConstants.tryDetectVersion();
        net.minecraft.server.Bootstrap.bootStrap();
        checkBaseShapes();
        checkVariation();
        var regular=SpellMotion.read("wand burst Fire 0 0 0 0 0 0 2.5".split(" "));
        var boosted=SpellMotion.read("wand burst Fire 0 0 0 0 0 0 5 2.0 0.625 60 1 Ward,Power,Power,Stasis".split(" "));
        if(boosted.life(20)<=regular.life(20) || boosted.size()<=regular.size() || boosted.force()<=regular.force())
            throw new AssertionError("modifier response");
        for(float radius:new float[]{3.75f,15f}){
            var sized=SpellMotion.read(("wand burst Fire,Ice 0 0 0 0 0 0 "+radius+" 1 1.25 20 0.3 Size,Bounce").split(" "));
            if(sized.size()!=radius)throw new AssertionError("Gunpowder burst does not reach the perimeter");
        }
        // Sample the bolt alone so modifier particles cannot mask a missing gap.
        int strikes=0;
        boolean visible=false;
        long firstPath=0;
        for(int step=0;step<=100;step++){
            var frame=new Sample();
            var lightning=WandEffects.Tone.Lightning;
            new ElementMotion(frame,lightning,step/100.,0).draw(lightning);
            if(!visible && frame.count>0)strikes++;
            visible=frame.count>0;
            if(step==10)firstPath=frame.path;
            if(step==60 && firstPath==frame.path)throw new AssertionError("identical lightning paths");
        }
        if(strikes!=2)throw new AssertionError("expected two distinct lightning flashes");
        Sample.Pose firstSword=null;
        Double lastHalo=null;
        for(int step=0;step<=33;step++){
            var frame=new Sample();
            var divine=WandEffects.Tone.Divine;
            new ElementMotion(frame,divine,step/33.,0).draw(divine);
            if(frame.swords!=1 || Math.abs(3*frame.sword.y()-frame.sword.size())>1e-9 || (firstSword!=null && !firstSword.equals(frame.sword)))
                throw new AssertionError("Divine sword must stay stationary and one third buried");
            if(frame.haloAngle==null || frame.haloAngle.equals(lastHalo))
                throw new AssertionError("Divine halo must rotate");
            firstSword=frame.sword;
            lastHalo=frame.haloAngle;
        }
        var unique=new HashSet<Long>();
        for(var tone:WandEffects.Tone.values()) {
            for(var spell:new SpellMotion[]{regular,boosted}) {
                long hash=0;
                for(int step=0;step<=100;step++) {
                    var frame=new Sample();
                    new ElementMotion(frame,tone,step/100.,0).draw(tone);
                    if(tone==WandEffects.Tone.Fire && (frame.otherShapes!=0 ||
                            (step>=15 && step<=70 && frame.flames!=9)))
                        throw new AssertionError("expected nine dry ground fires");
                    if(tone==WandEffects.Tone.Water && (frame.flames!=0 || frame.otherShapes!=frame.drops ||
                            (step==50 && (frame.drops==0 || frame.ripples==0))))
                        throw new AssertionError("expected rain and splash rings without fire or steam");
                    if(tone==WandEffects.Tone.Air && (frame.otherShapes!=0 || frame.flames!=0))
                        throw new AssertionError("expected voxel wind");
                    var layer=new ModifierMotion(spell);
                    layer.draw(frame,layer.ticks*step/100.);
                    if(step==50 && frame.count==0)throw new AssertionError(tone);
                    hash=31*hash+frame.hash;
                }
                if(!unique.add(hash))throw new AssertionError("duplicate motion "+tone);
            }
        }
        System.out.println(unique.size()+" unique motion sequences checked");
    }
}
