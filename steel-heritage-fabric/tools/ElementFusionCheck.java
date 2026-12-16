package steel.heritage;

import java.util.*;
import steel.heritage.WandEffects.Tone;

public final class ElementFusionCheck {
    static final SpellMotion NORMAL=new SpellMotion(2.5f,1,1.25f,1,1,Set.of());
    static List<Tone[]> recipes(){
        Tone[] tones=Tone.values();
        Arrays.sort(tones,Comparator.comparing(Tone::name));
        List<Tone[]> result=new ArrayList<>();
        for(boolean repeated:new boolean[]{false,true}) {
            for(Tone a:tones)for(Tone b:tones)
                if(a.name().compareTo(b.name())<=0 && (a==b)==repeated)result.add(new Tone[]{a,b});
            for(Tone a:tones)for(Tone b:tones)for(Tone c:tones)
                if(a.name().compareTo(b.name())<=0 && b.name().compareTo(c.name())<=0 && (a==b||b==c)==repeated)
                    result.add(new Tone[]{a,b,c});
        }
        return result;
    }
    static final class Sample implements ElementMotion.Plot {
        int count;
        long hash;
        int flames,airborne;
        double flameRadius;
        final EnumSet<ElementMotion.Shape> shapes=EnumSet.noneOf(ElementMotion.Shape.class);
        public void shape(ElementMotion.Shape shape,double x,double y,double z,double size,double angle,double tilt,int rgb){
            if(Double.isInfinite(tilt))throw new AssertionError("invalid tilt");
            if(size>.001)shapes.add(shape);
            if(shape.floorFlame()&&size>.001){
                flames++;
                if(y-size>.05)airborne++;
                flameRadius+=Math.hypot(x,z);
            }
            block(x,y,z,size,angle,rgb);
            hash=hash*31+shape.ordinal()+Double.doubleToLongBits(tilt);
            hash=hash*31+Double.doubleToLongBits(angle);
        }
        @Override public void conduit(net.minecraft.world.phys.Vec3 start,net.minecraft.world.phys.Vec3 end,double radius,RiftGeometry.Surface surface,double time){
            ElementMotion.Plot.super.conduit(start,end,radius,surface,time);
            hash=hash*31+surface.ordinal()+Double.doubleToLongBits(time);
        }
        public void block(double x,double y,double z,double size,double angle,int rgb){
            if(!Double.isFinite(x+y+z+size+angle)||size<0||++count>620)throw new AssertionError();
            hash=hash*31+Double.doubleToLongBits(x+2*y+3*z+size);
        }
        long fingerprint(ElementFusion fusion){
            return fingerprint(fusion,null);
        }
        long fingerprint(ElementFusion fusion,ModifierMotion layer){
            hash=1;
            for(int i=0;i<=20;i++){
                count=0;
                fusion.draw(this,i*.05);
                if(i==10 && count==0)throw new AssertionError();
                // The separately timed glyph layer can outlive the element.
                if(layer!=null){
                    count=0;
                    layer.draw(this,layer.ticks*i*.05);
                    if(count>480||i==10&&count==0)throw new AssertionError("glyph budget");
                }
            }
            return hash;
        }
    }
    public static void main(String[] args){
        net.minecraft.SharedConstants.tryDetectVersion();
        net.minecraft.server.Bootstrap.bootStrap();
        var boosted=new SpellMotion(5,2,.625f,3,1,Set.of("Ward","Focus","Stasis"));
        var steam=new ElementFusion(new Tone[]{Tone.Fire,Tone.Water},NORMAL);
        var zap=new ElementFusion(new Tone[]{Tone.Lightning,Tone.Water},NORMAL);
        if(steam.gain()>=zap.gain()||steam.ticks()<=zap.ticks()||steam.spins()||zap.spins())
            throw new AssertionError("steam should be softer and longer than lightning");
        var layer=new ModifierMotion(boosted);
        var unique=new HashSet<Long>();
        var sample=new Sample();
        sample.fingerprint(new ElementFusion(new Tone[]{Tone.Ice,Tone.Water,Tone.Lightning},NORMAL));
        if(!sample.shapes.containsAll(List.of(ElementMotion.Shape.SHARD,ElementMotion.Shape.RING,
                ElementMotion.Shape.BUBBLE,ElementMotion.Shape.STAR)))throw new AssertionError("lost ingredient shapes");
        var rain=new Sample();
        steam.draw(rain,.25);
        if(!rain.shapes.contains(ElementMotion.Shape.DROP)||rain.shapes.stream().noneMatch(ElementMotion.Shape::floorFlame)
                ||rain.shapes.contains(ElementMotion.Shape.PUFF))throw new AssertionError("expected rain before steam");
        var splash=new Sample();
        steam.draw(splash,.46);
        if(!splash.shapes.containsAll(List.of(ElementMotion.Shape.DROP,ElementMotion.Shape.PUFF))
                ||splash.shapes.stream().noneMatch(ElementMotion.Shape::floorFlame))throw new AssertionError("expected staggered impacts");
        var vapor=new Sample();
        steam.draw(vapor,.88);
        if(!vapor.shapes.equals(EnumSet.of(ElementMotion.Shape.WISP,ElementMotion.Shape.FLECK)))
            throw new AssertionError("expected dispersing steam");
        var storm=new ElementFusion(new Tone[]{Tone.Fire,Tone.Air},NORMAL);
        var ground=new Sample();
        var pulling=new Sample();
        var lifted=new Sample();
        storm.draw(ground,.13);
        storm.draw(pulling,.42);
        storm.draw(lifted,.73);
        if(ground.flames!=9||ground.airborne!=0||pulling.flames!=9||pulling.flameRadius>=ground.flameRadius
                ||lifted.airborne!=11||lifted.flameRadius<=pulling.flameRadius)
            throw new AssertionError("Fire + Air must pull ground flames inward before lifting and spreading them");
        boolean single=false,twin=false;
        for(int seed=0;seed<64;seed++){
            boolean split=ElementMotion.twinFunnels(seed);
            single|=!split;
            twin|=split;
            var fireWind=new ElementFusion(new Tone[]{Tone.Air,Tone.Fire},NORMAL,seed);
            new Sample().fingerprint(fireWind);
            var start=new Sample();
            var peak=new Sample();
            fireWind.draw(start,.13);
            fireWind.draw(peak,.73);
            if(start.flames!=9 || start.airborne!=0 || peak.airborne!=(split?13:11))
                throw new AssertionError("Firestorm lost or duplicated ground flames");
        }
        if(!single || !twin)throw new AssertionError("missing firestorm variation");
        for(int ticks:new int[]{24,38,60}){
            int duration=SpellMotion.visualTicks(ticks);
            if(DarkFields.totality(0,ticks)!=0 || DarkFields.totality(duration,ticks)!=0
                    || DarkFields.totality(Math.round(.5*duration)-1,ticks)<.95)
                throw new AssertionError("Eclipse terrain timing");
        }
        // Check the impact frame on both sides of the break, including the hold.
        var snow=PairMotion.choose(Tone.Ice,Tone.Lightning,42);
        var before=new Sample();
        var after=new Sample();
        snow.draw(before,.489);
        snow.draw(after,.491);
        if(!before.shapes.contains(ElementMotion.Shape.ICEBERG)
                || after.shapes.contains(ElementMotion.Shape.ICEBERG)
                || !after.shapes.contains(ElementMotion.Shape.ICE_DROP))throw new AssertionError("Thundersnow");
        // The incoming direction, never the viewer, fixes the local moon axis.
        for(var face:ImpactFace.values()){
            var incoming=face.orient(new net.minecraft.world.phys.Vec3(.6,-.3,.8));
            float yaw=LightPair.eclipseYaw(face,incoming);
            if(Math.abs(Math.cos(yaw)+.6)>1e-5 || Math.abs(Math.sin(yaw)-.8)>1e-5
                    || !Float.isFinite(LightPair.eclipseYaw(face,face.normal)))
                throw new AssertionError("Eclipse axis "+face);
        }
        for(double time:new double[]{.25,.5,.75}){
            var moons=new ArrayList<net.minecraft.world.phys.Vec3>();
            PairMotion.choose(Tone.Dark,Tone.Light,24).draw(new ElementMotion.Plot(){
                public void block(double x,double y,double z,double h,double a,int c){}
                public void shape(ElementMotion.Shape type,double x,double y,double z,double r,double a,double tilt,int c){
                    if(type==ElementMotion.Shape.DISC && c==0x070314)
                        moons.add(new net.minecraft.world.phys.Vec3(x,y-LightPair.ECLIPSE_Y,z));
                }
            },time);
            if(moons.size()!=2 || moons.getFirst().add(moons.getLast()).lengthSqr()>1e-8
                    || moons.getFirst().distanceTo(moons.getLast())<2
                    || Math.abs(moons.getLast().z-1.19*Math.cos(Math.PI*time))>1e-6)
                throw new AssertionError("Eclipse moon separation "+moons);
        }
        var total=new Sample();
        PairMotion.choose(Tone.Light,Tone.Dark,24).draw(total,.5);
        if(total.shapes.contains(ElementMotion.Shape.BEAM))throw new AssertionError("Unblocked eclipse ray");
        for(Tone tone:new Tone[]{Tone.Light,Tone.Fire}){
            int[] hits={0};
            PairMotion.choose(Tone.Lightning,tone,12).draw((x,y,z,h,angle,rgb)->{
                if(tone==Tone.Light?rgb!=0xffffff:(rgb>>16)!=255 || (rgb&255)>120)
                    throw new AssertionError("Bolt color "+tone);
                hits[0]++;
            },.15);
            if(hits[0]<100)throw new AssertionError("Missing strike");
        }
        class VoidFrame implements ElementMotion.Plot {
            int cores,rocks,arcs,forks,tears,planes;
            double roll;
            public void shape(ElementMotion.Shape type,double x,double y,double z,double h,double yaw,double tilt,int rgb){
                if(type.rift())tears++;
                if(type==ElementMotion.Shape.VOID_CORE)cores++;
                if(type.stratum()){
                    if(type.ordinal()!=ElementMotion.Shape.STRATUM0.ordinal()+rocks++)throw new AssertionError("slice order");
                    roll=yaw;
                }
                if(type==ElementMotion.Shape.VOID_PLANE){
                    if(h<=0 || roll!=yaw || QuenchVolume.get(type).portal.length==0)throw new AssertionError("plane");
                    planes++;
                }
            }
            public void block(double x,double y,double z,double h,double yaw,int rgb){
                if((rgb>>16)!=255 || (rgb>>8&255)<160 || (rgb&255)>64)
                    throw new AssertionError("Non-yellow gate discharge");
                if(h<.02)forks++;
                else arcs++;
            }
        }
        var slopes=new HashSet<Boolean>();
        for(int seed=0;seed<16;seed++){
            var orbit=new VoidFrame();
            PairMotion.choose(Tone.Earth,Tone.Void,seed).draw(orbit,.5);
            if(orbit.tears!=0 || orbit.rocks!=4 || orbit.planes!=3)throw new AssertionError("sliced boulder");
            slopes.add(orbit.roll>0);
            var gates=new VoidFrame();
            PairMotion.choose(Tone.Lightning,Tone.Void,seed).draw(gates,.5);
            if(gates.cores!=3 || gates.arcs==0 || gates.forks==0)throw new AssertionError("Jump Gates");
        }
        if(slopes.size()!=2)throw new AssertionError("Missing cut direction");
        for(Tone tone:Tone.values()){
            if(tone==Tone.Divine)continue;
            var base=new Sample();
            var enhanced=new Sample();
            var doubled=new ElementFusion(new Tone[]{tone,tone},NORMAL,1);
            for(int step=1;step<20;step++){
                double t=step/20.;
                base.count=enhanced.count=0;
                new ElementMotion(base,tone,t,1).draw(tone);
                doubled.draw(enhanced,t);
            }
            // A doubled spire and crossed portal replace their single silhouettes.
            var expected=base.shapes.clone();
            if(tone==Tone.Earth){
                expected.remove(ElementMotion.Shape.BOULDER);
                expected.add(ElementMotion.Shape.PINNACLE);
            }
            if(tone==Tone.Void){
                expected.clear();
                for(var shape:base.shapes)
                    expected.add(ElementMotion.Shape.values()[ElementMotion.Shape.CROSS0.ordinal()+shape.riftFrame()]);
            }
            if(!enhanced.shapes.containsAll(expected) || base.hash==enhanced.hash)
                throw new AssertionError("double element lost base or upgrade "+tone);
        }
        int dedicated=0;
        for(Tone a:Tone.values())for(Tone b:Tone.values()){
            if(a.ordinal()>=b.ordinal())continue;
            var pair=PairMotion.choose(a,b,1);
            if(pair==null)continue;
            if(a==Tone.Divine || b==Tone.Divine)throw new AssertionError("solo only");
            dedicated++;
            var reversed=PairMotion.choose(b,a,1);
            if(!pair.equals(reversed))throw new AssertionError("pair order");
            var variations=new HashSet<Long>();
            for(int seed=0;seed<16;seed++){
                variations.add(sample.fingerprint(new ElementFusion(new Tone[]{a,b},NORMAL,seed)));
                var cast=PairMotion.choose(a,b,seed);
                for(int step=0;step<=40;step++){
                    var frame=new Sample();
                    cast.draw(frame,step/40.);
                    if(frame.count>600)throw new AssertionError("budget "+cast);
                }
            }
            if(variations.size()!=16)throw new AssertionError("Repeated casts "+a+" "+b+" "+variations.size());
        }
        if(dedicated!=64)throw new AssertionError("Missing pair "+dedicated);
        System.out.println(dedicated+" dedicated pairs checked plus steam and firestorm");
        int longest=0,shortest=100,spinning=0;
        for(Tone[] recipe:recipes()){
            var fusion=new ElementFusion(recipe,NORMAL);
            if(fusion.spins())spinning++;
            shortest=Math.min(shortest,fusion.ticks());
            if(fusion.gain()<=0||fusion.gain()>1)throw new AssertionError("gain");
            longest=Math.max(longest,fusion.ticks());
            long id=sample.fingerprint(fusion);
            if(!unique.add(id))throw new AssertionError("duplicate "+Arrays.toString(recipe));
            if(recipe.length==2){
                long alternate=sample.fingerprint(new ElementFusion(recipe,NORMAL,1234567L));
                if(alternate==id || alternate!=sample.fingerprint(new ElementFusion(recipe,NORMAL,1234567L)))
                    throw new AssertionError("fusion variation "+Arrays.toString(recipe));
            }
            var upgraded=new ElementFusion(recipe,boosted);
            if(fusion.ticks()>=upgraded.ticks()||id==sample.fingerprint(upgraded,layer))
                throw new AssertionError("modifier");
            Collections.reverse(Arrays.asList(recipe));
            if(id!=sample.fingerprint(new ElementFusion(recipe,NORMAL)))throw new AssertionError("order");
        }
        System.out.println(spinning+" rotating, shortest "+shortest);
        if(spinning==0||spinning>=unique.size()/2||longest>50||shortest>=20)throw new AssertionError();
        if(unique.size()!=546)throw new AssertionError(unique.size());
        System.out.println(unique.size()+" unique fusions, longest "+longest+" ticks");
    }
}
