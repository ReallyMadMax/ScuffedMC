package steel.heritage;

import java.util.ArrayList;
import net.minecraft.resources.Identifier;
import static steel.heritage.CastParticle.Motion.*;
import java.util.List;
import net.minecraft.client.Minecraft;
import net.minecraft.client.multiplayer.ClientLevel;
import net.minecraft.core.particles.DustParticleOptions;
import net.minecraft.core.particles.ParticleOptions;
import net.minecraft.core.particles.ParticleTypes;
import net.minecraft.sounds.SoundEvent;
import net.minecraft.sounds.SoundEvents;
import net.minecraft.sounds.SoundSource;
import net.minecraft.world.phys.Vec3;

/** Server announces one cast. All the geometry and sound cues run locally. */
final class PowerEffects {
    private static final List<PowerEffects> active = new ArrayList<>();
    private static final double TAU = Math.PI*2;
    private static final int MAX_SHOWS = 24;
    private final String job;
    private final CastSignature signature;
    private final CastSignature.Timing timing;
    private final int tier, tint;
    private final int id, owner;
    private int duration;
    private int[] garden = new int[0];
    private final Vec3 anchor;
    private final DustParticleOptions dust;
    private final ParticleOptions spark;
    private int age, radius, stage;
    private static final class Star {
        final int id;
        Vec3 target;
        Star(int id, Vec3 target) { this.id=id; this.target=target; }
    }
    private List<Star> strikes;
    private Vec3 volleyCenter;
    private Vec3 previousStrike, jumpStart;
    private int previousAge = -100;
    private final List<Vec3> volleyTargets=new ArrayList<>();
    private int archers, volleyAge;
    private Vec3 center;
    private ClientLevel level;
    private static int budget;
    private static final ParticleOptions FROST = new DustParticleOptions(0x75dbff,1.6f);
    private static final float[] CHORD = {.75f,1f,1.25f,1.5f};

    static void clear() { active.clear(); SustainedCast.clear(); CaveEcho.clear(); }
    static void end(String[] parts) {
        int id = Integer.parseInt(parts[2]), caster = Integer.parseInt(parts[3]);
        active.removeIf(fx -> fx.radius==0 && fx.arrowStarts==null && fx.id == id && fx.owner == caster && fx.job.equals(parts[1]));
    }

    private Vec3 engineAxis, engineFront;
    static void engine(String[] parts){
        int caster=Integer.parseInt(parts[1]);
        for(var fx:active){
            if(fx.owner!=caster || fx.id!=24 || !fx.job.equals("Mining"))continue;
            Vec3 at=new Vec3(Double.parseDouble(parts[2]),Double.parseDouble(parts[3]),Double.parseDouble(parts[4]));
            if(!Double.isFinite(at.lengthSqr()))return;
            fx.engineFront=at;
            fx.engineAxis=new Vec3(Integer.parseInt(parts[5]),0,Integer.parseInt(parts[6])).normalize();
        }
    }

    private void locomotive(){
        if(engineFront==null)return;
        center=engineFront;
        Vec3 side=new Vec3(-engineAxis.z,0,engineAxis.x);
        Vec3 stack=center.subtract(engineAxis).add(0,1.9,0);
        for(int i=0;i<5;i++){
            point(polar(stack,i*TAU/5,.32,0),ParticleTypes.CAMPFIRE_COSY_SMOKE);
        }
        for(int sign:new int[]{-1,1}){
            Vec3 track=center.add(side.scale(sign*1.1)).add(0,-2.25,0);
            line(track,track.subtract(engineAxis.scale(5.5)),32,FROST);
            for(int wheel=0;wheel<3;wheel++){
                Vec3 hub=center.add(side.scale(sign*1.43)).subtract(engineAxis.scale(.8+wheel*1.45)).add(0,-1.48,0);
                for(int j=0;j<12;j++){
                    double b=j*TAU/12+age*.25;
                    point(hub.add(engineAxis.scale(.56*Math.cos(b))).add(0,.56*Math.sin(b),0),j%3==0?spark:dust);
                }
            }
        }
        ring(center,.8,.1,15,ParticleTypes.ELECTRIC_SPARK);
        if(age%8==0)sound(SoundEvents.PISTON_EXTEND,1.6f,age%16==0?.74f:1.1f);
        if(age%40==4)sound(SoundEvents.BELL_BLOCK,1.5f,1.3f);
    }

    static void gate(String[] parts) {
        var fx=new PowerEffects(new String[]{"fx","Survival","23","-1",parts[1],parts[2],parts[3],parts[0].equals("arrival")?"12":"20"},
                ClassTree.forJob("Survival").node(23));
        if(active.size()>=MAX_SHOWS)active.removeFirst();
        active.add(fx);
    }

    private boolean gateway(){
        center=anchor;
        if(!Double.isFinite(center.lengthSqr()))return true;
        if(duration==12){
            if(age==0)sound(SoundEvents.ENDERMAN_TELEPORT,1.65f,1.3f);
            if(age==4)sound(SoundEvents.AMETHYST_BLOCK_CHIME,1.7f,1.15f);
            ring(center,1.3-age*.09,age*.19,32,ParticleTypes.END_ROD);
            ring(center,.5+age*.22,.1,36,dust);
            return ++age>=duration;
        }
        if(age==0 && level.getGameTime()%80<20)sound(SoundEvents.PORTAL_AMBIENT,.35f,1.3f);
        double angle=age*TAU/20;
        for(int i=0;i<48;i++){
            double b=i*TAU/48;
            Vec3 v=anchor.add(1.65*Math.sin(b),1.75+1.65*Math.cos(b),.15*Math.sin(b*4+angle));
            point(v,i%5==0?ParticleTypes.FLAME:dust);
            if(i%4==0)line(v,v.add(0,.1,.45*Math.sin(angle+b)),3,ParticleTypes.PORTAL);
        }
        ring(anchor,1.9,.1,30,ParticleTypes.WAX_ON);
        return ++age>=duration;
    }

    static void solar(String[] parts) {
        var world=Minecraft.getInstance().level;
        if(world==null)return;
        boolean burst=parts[0].equals("nova");
        var fx=new PowerEffects(new String[]{"fx","Mage","23","-1","0","0","0",burst?"10":"40"},
                ClassTree.forJob("Mage").node(23));
        fx.garden=new int[Math.min(96,parts.length-1)];
        for(int i=0;i<fx.garden.length;i++){
            int id=Integer.parseInt(parts[i+1]);
            fx.garden[i]=id;
            var mob=world.getEntity(id);
            if(mob!=null)fx.volleyTargets.add(mob.position().add(0,1,0));
        }
        if(fx.volleyTargets.isEmpty())return;
        if(active.size()>=MAX_SHOWS)active.removeFirst();
        active.add(fx);
    }

    private boolean solarPulse() {
        center=volleyTargets.getFirst();
        if(duration==10){
            if(age==0)sound(SoundEvents.GENERIC_EXPLODE.value(),2,.76f);
            for(Vec3 location:volleyTargets){
                if(age==0)point(location,ParticleTypes.EXPLOSION);
                ring(location,.7*(1+age),.12*age,32,ParticleTypes.FLAME);
                ring(location,.4*(1+age),.25*age,16,ParticleTypes.FIREWORK);
            }
        }else{
            if(age==0)sound(SoundEvents.TNT_PRIMED,1.6f,1.2f);
            for(int id:garden){
                var mob=level.getEntity(id);
                if(mob==null || !mob.isAlive())continue;
                Vec3 v=mob.position().add(0,mob.getBbHeight()+.35,0);
                ring(v,1-age*.023,0,14,age%8<4?ParticleTypes.FLAME:ParticleTypes.END_ROD);
                line(v,v.add(0,.65,0),5,dust);
            }
        }
        return ++age>=duration;
    }

    private int[] musicians = new int[0];

    static void band(String[] parts) {
        int owner=Integer.parseInt(parts[1]), talent=Integer.parseInt(parts[2]);
        for(var show:active) {
            if(!show.job.equals("Bard") || show.owner!=owner || show.id!=talent)continue;
            int[] ids=new int[Math.min(24,parts.length-3)];
            for(int i=0;i<ids.length;i++)ids[i]=Integer.parseInt(parts[i+3]);
            show.musicians=ids;
        }
    }

    private void conduct(boolean crown) {
        if(age%10==0)sound(SoundEvents.NOTE_BLOCK_BASEDRUM.value(),.55f,crown?.68f:.95f);
        if(age%20==5)sound(SoundEvents.NOTE_BLOCK_HAT.value(),.45f,1.3f);
        if(crown && age%5==0)sound(SoundEvents.NOTE_BLOCK_CHIME.value(),.32f,CHORD[age/5%4]);
        if(age%2!=0)return;
        for(int i=0;i<musicians.length && budget>180;i++){
            var mob=level.getEntity(musicians[(i+age/2)%musicians.length]);
            if(mob==null || !mob.isAlive())continue;
            var head=mob.position().add(0,mob.getBbHeight()+.55,0);
            double phase=age%20*.05;
            if(phase<.6){
                var note=center.add(0,1.6,0).lerp(head,phase/.6).add(0,2*Math.sin(phase*Math.PI/.6),0);
                point(note,spark);
                ring(note,.2,0,5,dust);
            } else {
                ring(head,phase-.2,.15,9,dust);
                point(head,spark);
            }
        }
    }

    static void shadows(String[] parts) {
        int caster=Integer.parseInt(parts[1]);
        for(var show:active){
            if(!show.job.equals("Assassin") || show.owner!=caster)continue;
            if(parts[0].equals("extend") && show.id==23){
                show.duration=Math.clamp(Integer.parseInt(parts[2]),show.duration,600);
            }else if(parts[0].equals("clouds") && show.id==Integer.parseInt(parts[2])){
                show.duration=Math.max(show.duration,Integer.parseInt(parts[3]));
                int start=parts[4].equals("1")?0:show.garden.length;
                int[] ids=java.util.Arrays.copyOf(show.garden,start+parts.length-5);
                for(int i=5;i<parts.length;i++)ids[start+i-5]=Integer.parseInt(parts[i]);
                show.garden=ids;
            }else if(parts[0].equals("garden") && show.id==26){
                int[] ids=new int[Math.min(parts.length-2,96)];
                for(int i=0;i<ids.length;i++)ids[i]=Integer.parseInt(parts[i+2]);
                show.garden=ids;
            }
        }
    }

    private void gardenClouds(double a) {
        if(garden.length==0)return;
        for(int i=0;i<garden.length && budget>45;i++){
            var mob=level.getEntity(garden[(i+age/2)%garden.length]);
            if(mob==null || !mob.isAlive())continue;
            Vec3 root=mob.position().add(0,mob.getBbHeight()+.3,0);
            for(int k=0;k<18;k++){
                double angle=TAU*k/18+a;
                double radius=1+.32*Math.cos(5*angle+a);
                point(polar(root,angle,radius,.18*Math.sin(angle*3)),k%4==0?spark:dust);
                if(k%3==0)point(polar(root,angle,.7,-(age+k)%22*.08),ParticleTypes.WITCH);
            }
            if(age%20<10){
                Vec3 orb=root.lerp(center.add(0,1,0),age%20*.1).add(0,Math.sin(age%20*.314)*2,0);
                ring(orb,.22,.1,6,ParticleTypes.SCULK_SOUL);
            }
        }
        if(age%40==0)sound(SoundEvents.SOUL_ESCAPE.value(),.75f,.82f);
    }

    static void targets(String[] parts) {
        String tree=switch(parts[0]){
            case "rays" -> "Cleric";
            case "shadows" -> "Assassin";
            default -> "Paladin";
        };
        int owner=Integer.parseInt(parts[1]),id=Integer.parseInt(parts[2]);
        var world=Minecraft.getInstance().level;
        if(world==null)return;
        for(var show:active){
            if(show.owner!=owner || show.id!=id || !show.job.equals(tree))continue;
            show.volleyTargets.clear();
            for(int i=3;i<parts.length && i<35;i++){
                var target=world.getEntity(Integer.parseInt(parts[i]));
                if(target!=null)show.volleyTargets.add(target.position().add(0,1,0));
            }
            if(tree.equals("Paladin") && id==18 && !show.volleyTargets.isEmpty()){
                show.jumpStart=show.age-show.previousAge<=7?show.previousStrike:null;
                show.previousStrike=show.volleyTargets.getFirst();
                show.previousAge=show.age;
            }
            show.volleyAge=0;
        }
    }

    private void counterstrike() {
        boolean holy=job.equals("Cleric");
        if(volleyAge==0)sound(holy?SoundEvents.BELL_RESONATE:SoundEvents.ENDERMAN_TELEPORT,1.4f,holy?1.45f:.75f);
        for(var v:volleyTargets){
            if(budget<=0)break;
            if(holy){
                Vec3 sun=id==26?center.add(0,9,0):v.add(0,16,0);
                line(sun,v,36,ParticleTypes.END_ROD);
                line(sun.add(.12,0,.12),v,22,dust);
                ring(v,volleyAge*.36,-.7,20,ParticleTypes.FLAME);
            }else{
                for(int sign:new int[]{-1,1}){
                    Vec3 blade=v.add(sign*1.5,1.4,.4);
                    line(blade,v.add(-sign*1.5,-1,-.4),16,dust);
                    line(blade,v,7,ParticleTypes.SCULK_SOUL);
                }
            }
        }
        if(++volleyAge>=4)volleyTargets.clear();
    }

    private void thunder() {
        if(volleyTargets.isEmpty())return;
        if(volleyAge==0){
            sound(SoundEvents.LIGHTNING_BOLT_THUNDER,.6f,1.28f);
            sound(SoundEvents.TRIDENT_THUNDER.value(),1.5f,1.4f);
        }
        Vec3 last=center.add(0,1.4,0);
        if(id==17 || id==18){
            var player=Minecraft.getInstance().level.getEntity(owner);
            if(player==null)return;
            var forward=player.getLookAngle();
            Vec3 shield=center.add(0,1.15,0).add(forward.scale(.72));
            last=id==18 && jumpStart!=null?jumpStart:shield;
            if(id==17)bolt(shield.add(0,17,0),shield,14);
            if(volleyAge==0)sound(SoundEvents.SHIELD_BLOCK.value(),1.3f,id==17?.75f:1.5f);
            ring(shield,.24+volleyAge*.14,0,16,ParticleTypes.ELECTRIC_SPARK);
        }
        for(int i=0;i<volleyTargets.size() && budget>0;i++){
            Vec3 target=volleyTargets.get(i);
            if(id!=17 && id!=18 && (i==0 || i%4==volleyAge%4))bolt(target.add(0,14,0),target,10);
            bolt(last,target,6);
            if(volleyAge<4)ring(target,.4+volleyAge*.22,-.75,10,dust);
            last=target;
        }
        if(++volleyAge>=6)volleyTargets.clear();
    }

    private void bolt(Vec3 from, Vec3 to, int segments) {
        Vec3 v=from;
        for(int i=1;i<=segments;i++){
            double seed=i*17+age+from.z;
            Vec3 next=i==segments?to:from.lerp(to,i/(double)segments)
                .add(.54*Math.sin(seed),.35*Math.cos(seed*7),.47*Math.sin(seed*5));
            line(v,next,5,ParticleTypes.ELECTRIC_SPARK);
            line(v,next,3,FROST);
            if(volleyAge==0 || volleyAge==3)line(v,next,3,ParticleTypes.END_ROD);
            if(i%4==0)line(next,next.add(Math.cos(seed),-.8,Math.sin(seed)),5,dust);
            v=next;
        }
    }

    private double volleyPhase;

    static void volley(String[] parts) {
        if (Minecraft.getInstance().level == null || (parts.length-9)%3 != 0) return;
        int owner=Integer.parseInt(parts[1]), id=Integer.parseInt(parts[2]);
        int count=Integer.parseInt(parts[3]), offset=Integer.parseInt(parts[8]);
        var center=new Vec3(Double.parseDouble(parts[4]),Double.parseDouble(parts[5]),Double.parseDouble(parts[6]));
        double phase=Double.parseDouble(parts[7]);
        if (!Double.isFinite(center.lengthSqr()) || !Double.isFinite(phase) || offset<0 || count<1) return;
        for(var show:active){
            if(show.owner!=owner || show.id!=id || !show.job.equals("Archer") || (id!=24 && id!=26))continue;
            if(offset==0){
                show.volleyCenter=center;
                show.volleyPhase=phase;
                show.archers=count;
                show.volleyAge=0;
                show.volleyTargets.clear();
            }
            if(offset!=show.volleyTargets.size() || phase!=show.volleyPhase)return;
            for(int i=9;i<parts.length && show.volleyTargets.size()<count;i+=3){
                show.volleyTargets.add(center.add(Integer.parseInt(parts[i])/256.,
                        Integer.parseInt(parts[i+1])/256.,Integer.parseInt(parts[i+2])/256.));
            }
        }
    }

    private Vec3 launch(int i) {
        int row=i/20;
        double angle=TAU*(i%20+row*.5)/20+volleyPhase;
        return polar(volleyCenter,angle,8+row*1.95,6+row*2.1);
    }

    private void formation() {
        if(volleyCenter==null)return;
        int beat=volleyAge++;
        if(beat==0){
            Vec3 origin=center;
            center=volleyCenter;
            sound(SoundEvents.ARROW_SHOOT,1.8f,1.05f+(age%40)*.01f);
            if(id==26 && age%40<10)sound(SoundEvents.PHANTOM_FLAP,1.5f,.8f);
            center=origin;
        }
        if(beat>=10)return;
        // Each figure lasts five ticks. The tip follows the exact server segment.
        for(int i=beat%5;i<archers && budget>0;i+=5){
            Vec3 start=launch(i);
            double distance=start.distanceToSqr(Minecraft.getInstance().gameRenderer.mainCamera().position());
            if(distance>64*64 || distance<9)continue;
            double angle=TAU*(i%20+(i/20)*.5)/20+volleyPhase;
            Minecraft.getInstance().particleEngine.add(new SpectralFigure(level,start,id==26,angle,SpectralFigure.ARCHER));
            budget--;
        }
        int total=volleyTargets.size();
        for(int j=0;j<total && budget>0;j++){
            int i=(j+beat*23)%total;
            Vec3 start=launch(i), end=volleyTargets.get(i);
            Vec3 tip=start.lerp(end,(beat+1)*.1);
            point(tip,ParticleTypes.ELECTRIC_SPARK);
            point(start.lerp(end,(beat+.4)*.1),dust);
            if(total<=65)point(start.lerp(end,beat*.1),dust);
        }
    }

    static void starfall(String[] parts) {
        var world=Minecraft.getInstance().level;
        if(world==null)return;
        var fx=new PowerEffects(new String[]{"fx","Archer","25","0","0","0","0","9"},
                ClassTree.forJob("Archer").node(25));
        fx.strikes=new ArrayList<>();
        for(int i=1;i<parts.length && i<=96;i++){
            var enemy=world.getEntity(Integer.parseInt(parts[i]));
            if(enemy!=null)fx.strikes.add(new Star(enemy.getId(),enemy.getBoundingBox().getCenter()));
        }
        if(fx.strikes.isEmpty())return;
        var eye=Minecraft.getInstance().gameRenderer.mainCamera().position();
        fx.strikes.sort(java.util.Comparator.comparingDouble(star -> eye.distanceToSqr(star.target)));
        if(active.size()>=MAX_SHOWS)active.removeFirst();
        active.add(fx);
    }

    private boolean fallingStars() {
        center=strikes.getFirst().target;
        if(age==0)sound(SoundEvents.ARROW_SHOOT,2f,1.6f);
        if(age==5)sound(SoundEvents.AMETHYST_BLOCK_CHIME,2f,.7f);
        for(var star:strikes){
            if(budget<=0)break;
            if(age<=5) {
                var enemy=level.getEntity(star.id);
                if(enemy!=null)star.target=enemy.getBoundingBox().getCenter();
                int left=5-age;
                Vec3 tip=star.target.add(0,left*left,0);
                double length=age==0?Math.max(0,level.getMaxY()+1-tip.y):2*left+1;
                line(tip,tip.add(0,Math.min(length,36),0),14,dust);
                for(int k=0;k<3;k++)line(tip,polar(tip,k*TAU/3+age*.5,.65,1),4,ParticleTypes.END_ROD);
                if(age==0)ring(tip,1.4,0,12,ParticleTypes.ELECTRIC_SPARK);
            }else ring(star.target,(age-5)*.48,-.5,16,ParticleTypes.ELECTRIC_SPARK);
        }
        return ++age>=duration;
    }

    static void impact(String[] parts) {
        int id=Integer.parseInt(parts[2]);
        if(id!=18 && (id<21 || id>26))return;
        int radius=Math.clamp(Integer.parseInt(parts[6]),1,100);
        int stage=Math.clamp(Integer.parseInt(parts[7]),0,5);
        var fx=new PowerEffects(new String[]{"fx","Fighter",parts[2],parts[1],parts[3],parts[4],parts[5],"32"},
                ClassTree.forJob("Fighter").node(id));
        fx.radius=radius;
        fx.stage=stage;
        if(active.size()>=MAX_SHOWS)active.removeFirst();
        active.add(fx);
    }

    private static final int SPIKES=32;
    private int[] ground;
    private boolean slam() {
        center=anchor;
        if(age==0){
            ground=new int[SPIKES];
            java.util.Arrays.fill(ground,(int)Math.floor(anchor.y));
            sound(SoundEvents.ANVIL_LAND,1.6f,.72f);
            sound(SoundEvents.GENERIC_EXPLODE.value(),1.3f,.88f);
            ring(anchor,1,.3,24,ParticleTypes.CLOUD);
        }
        if(age%4==0)sound(SoundEvents.STONE_BREAK,.8f,1.35f-age*.025f);
        int r=age+1;
        for(int i=0;i<SPIKES;i++){
            if(ground[i]==Integer.MIN_VALUE)continue;
            double a=i*TAU/SPIKES;
            Vec3 at=polar(anchor,a,r,0);
            if(id==21){
                var top=net.minecraft.core.BlockPos.containing(at.x,ground[i],at.z);
                if(!level.getBlockState(top).isAir()){ground[i]=Integer.MIN_VALUE;continue;}
                int drop=0;
                while(drop<=16 && level.getBlockState(top.below(drop+1)).isAir())drop++;
                if(drop>16){ground[i]=Integer.MIN_VALUE;continue;}
                ground[i]-=drop;
                at=new Vec3(at.x,ground[i],at.z);
            }
            double height=1.2+.65*Math.cos(i*5.+r)+Math.min(radius,18)*.04;
            Vec3 tip=polar(at,a,id==22?-.85:.45,height);
            line(at,tip,4,dust);
            line(polar(at,a+.5*Math.PI,.28,0),tip,3,id==21?FROST:ParticleTypes.CRIT);
            point(tip,ParticleTypes.ELECTRIC_SPARK);
        }
        return ++age>=radius;
    }

    private boolean shockwave() {
        if(id==18 || id==21 || id==22)return slam();
        center=anchor;
        boolean shield=id==23 || id==25;
        if(age==0){
            sound(shield?SoundEvents.WARDEN_SONIC_BOOM:SoundEvents.GENERIC_EXPLODE.value(),2f,.55f+stage*.1f);
            sound(shield?SoundEvents.SHIELD_BLOCK.value():SoundEvents.ANVIL_LAND,1.5f,.7f+stage*.12f);
            ring(center,1,.3,18,ParticleTypes.CLOUD);
        }
        int duration=shield?radius/4:14;
        double progress=(age+1.)/duration;
        double r=shield?4*(age+1):radius*(1-Math.pow(1-progress,2));
        var eye=Minecraft.getInstance().gameRenderer.mainCamera().position();
        for(int i=0;i<96;i++){
            double a=(i+age*.37)*TAU/96;
            Vec3 v=polar(anchor,a,r,.2);
            if(v.distanceToSqr(eye)>1024)continue;
            point(v,dust);
            if(i%3==0){
                double height=shield?2+Math.cos(8*a):(.8+stage*.6)*(1.2-progress)*(1+.4*Math.sin(13*a));
                line(v,polar(anchor,a,r+1,height),4,i%2==0?ParticleTypes.ELECTRIC_SPARK:dust);
                point(v.add(0,height,0),shield?ParticleTypes.END_ROD:ParticleTypes.CRIT);
            }
        }
        return ++age>=duration;
    }

    static void add(String[] parts) {
        ClassTree tree = ClassTree.forJob(parts[1]);
        int id = Integer.parseInt(parts[2]);
        if (tree == null || tree.nodes().stream().noneMatch(n -> n.id()==id)) return;
        // A Bard can renew the same body several times in two seconds.
        // Keep one aura per transformed player, leaving the musical notes intact.
        if ((parts[1].equals("Fighter") && id == 26)
                || (parts[1].equals("Druid") && switch (id) {
                    case 13, 15, 19, 23, 25, 27, 28 -> true;
                    default -> false;
                })) end(parts);
        if (active.size() >= MAX_SHOWS) active.removeFirst();
        active.add(new PowerEffects(parts, tree.node(id)));
    }

    private PowerEffects(String[] parts, ClassTree.Talent talent) {
        job = parts[1];
        signature = CastSignature.valueOf(job);
        timing = signature.timing(talent.id());
        tint = talent.tint();
        tier = talent.crown() ? 2 : talent.major() ? 1 : 0;
        id = talent.id();
        owner = Integer.parseInt(parts[3]);
        anchor = new Vec3(Double.parseDouble(parts[4]),Double.parseDouble(parts[5]),Double.parseDouble(parts[6]));
        duration = Math.clamp(Integer.parseInt(parts[7]),1,6000);
        dust = new DustParticleOptions(talent.tint() & 0xffffff,1.2f);
        spark = switch(job) {
            case "Mining" -> ParticleTypes.ELECTRIC_SPARK;
            case "Enchanting" -> ParticleTypes.ENCHANT;
            case "Survival" -> ParticleTypes.CLOUD;
            case "Mage" -> switch(id) {
                case 3,7,8,11,12,14,17,18,21,22,28 -> ParticleTypes.SNOWFLAKE;
                case 24,26 -> ParticleTypes.ELECTRIC_SPARK;
                default -> ParticleTypes.FLAME;
            };
            case "Bard" -> ParticleTypes.NOTE;
            case "Druid" -> id%2==0 ? ParticleTypes.CHERRY_LEAVES : ParticleTypes.SOUL_FIRE_FLAME;
            case "Paladin" -> ParticleTypes.ELECTRIC_SPARK;
            case "Cleric" -> ParticleTypes.WAX_ON;
            case "Assassin" -> ParticleTypes.SCULK_SOUL;
            case "Fighter" -> ParticleTypes.CRIT;
            default -> ParticleTypes.END_ROD;
        };
    }

    static void tick(Minecraft mc) {
        if (mc.level==null || mc.player==null) {clear();return;}
        SustainedCast.tick(mc);
        budget = 280;
        CaveEcho.tick(mc.level);
        // Rotate the budget between overlapping casts so a single tree cannot starve the others.
        if (active.size()>1) active.addLast(active.removeFirst());
        active.removeIf(show -> show.step(mc.level));
    }

    private boolean shaping;
    static void shape(String[] parts) {
        int kind=parts[1].equals("1")?15:13;
        var fx=new PowerEffects(new String[]{"fx","Druid",Integer.toString(kind),"-1",parts[2],parts[3],parts[4],"16"},
                ClassTree.forJob("Druid").node(kind));
        fx.shaping=true;
        if(active.size()>=MAX_SHOWS)active.removeFirst();
        active.add(fx);
    }
    private boolean shapeStep() {
        center=anchor;
        if(age==0)sound(id==15?SoundEvents.ENDER_DRAGON_FLAP:SoundEvents.GRASS_PLACE,1.3f,id==15?1.8f:.6f);
        double t=(age+1.)/duration;
        for(int i=0;i<8;i++){
            Vec3 v=polar(anchor,TAU*(t+i/8.),1.5*(1-t),2*t);
            point(v,id==15?ParticleTypes.CHERRY_LEAVES:ParticleTypes.HAPPY_VILLAGER);
            point(v,dust);
        }
        if(age%4==0)ring(anchor,.3+t*1.8,.08,22,ParticleTypes.CLOUD);
        return ++age>=duration;
    }

    private int guardUntil;
    static void guard(String[] parts){
        int caster=Integer.parseInt(parts[1]),id=Integer.parseInt(parts[2]);
        for(var show:active){
            if(show.owner==caster && show.id==id && show.job.equals("Paladin"))show.guardUntil=show.age+11;
        }
    }
    private void shieldSurface(Vec3 look){
        if(age%3!=0)return;
        if(id==2){
            ring(center,4,.13,52,ParticleTypes.END_ROD);
            ring(center,3.6,.08,40,dust);
        }else if(id==4 || id==6){
            Vec3 forward=new Vec3(look.x,0,look.z).normalize();
            Vec3 side=new Vec3(-forward.z,0,forward.x);
            for(int i=-5;i<=5;i++){
                Vec3 edge=center.add(forward.scale(2.5-i*i*.045)).add(side.scale(i*.78));
                line(edge,edge.add(0,2.75,0),6,dust);
                point(edge.add(0,2.75,0),ParticleTypes.END_ROD);
            }
        }else{
            for(int i=0;i<8;i++){
                double angle=i*TAU/8+age*.014;
                for(int j=0;j<13;j++){
                    double arc=j*TAU/52;
                    point(polar(center,angle,5*Math.cos(arc),5*Math.sin(arc)),j%5==0?ParticleTypes.END_ROD:dust);
                }
            }
            ring(center,5,.12,48,dust);
        }
    }
    private String lightCue;
    private Vec3 campTarget;
    private static final ParticleOptions CAMP_FLARE=new DustParticleOptions(0xff9737,2.7f);
    private static final ParticleOptions CAMP_ALERT=new DustParticleOptions(0xff3024,1.5f);
    static void camp(String[] parts){
        int id=switch(parts[1]){
            case "pin" -> 2;
            case "signal" -> 4;
            case "watch" -> 20;
            case "wind" -> 17;
            case "meal" -> 5;
            case "train" -> 19;
            case "caravan" -> 15;
            default -> -1;
        };
        if(id<0 || active.size()>=MAX_SHOWS)return;
        var fx=new PowerEffects(new String[]{"fx","Survival",Integer.toString(id),"-2",parts[2],parts[3],parts[4],"20"},
            ClassTree.forJob("Survival").node(id));
        fx.campTarget=new Vec3(Double.parseDouble(parts[5]),Double.parseDouble(parts[6]),Double.parseDouble(parts[7]));
        if(!Double.isFinite(fx.anchor.lengthSqr()+fx.campTarget.lengthSqr()))return;
        active.add(fx);
    }
    private void signalPoint(ParticleOptions particle, Vec3 pos){
        if(budget<=0)return;
        budget--;
        level.addAlwaysVisibleParticle(particle,true,pos.x,pos.y,pos.z,0,.035,0);
    }
    private boolean campStep(){
        center=anchor;
        double t=age/20.;
        if(id==15){
            if(age==0)sound(SoundEvents.BELL_BLOCK,.85f,1.24f);
            if(age==7)sound(SoundEvents.AMETHYST_BLOCK_CHIME,1f,.85f);
            if(age%2==0)ring(center,.6+3*t,.1,24,ParticleTypes.CLOUD);
            for(int i=0;i<4;i++){
                double angle=i*TAU/4+2.8*t;
                Vec3 ribbon=polar(center,angle,3*(1-t),.28+1.7*Math.sin(Math.PI*t));
                point(ribbon,ParticleTypes.END_ROD);
                point(ribbon.add(0,.12,0),dust);
            }
        }else if(id==19){
            if(age==0)sound(SoundEvents.BELL_BLOCK,1f,1.6f);
            if(age==6)sound(SoundEvents.AMETHYST_BLOCK_CHIME,1.1f,.96f);
            if(age%2==0)ring(center,1.3-.8*t,2*t,16,ParticleTypes.REVERSE_PORTAL);
            for(int i=0;i<3;i++)point(polar(center,TAU*i/3+age*.48,.9,2.2*t),ParticleTypes.END_ROD);
        }else if(id==5){
            if(age==0)sound(SoundEvents.AMETHYST_BLOCK_CHIME,.8f,1.4f);
            if(age==6)sound(SoundEvents.EXPERIENCE_ORB_PICKUP,.55f,1.3f);
            if(age%4==0)ring(center,.48+.32*t,.48+t*.9,6,ParticleTypes.HAPPY_VILLAGER);
            if(age%5==0)point(polar(center,TAU*t,.4,.55+t),ParticleTypes.HEART);
        }else if(id==4){
            if(age%3==0){
                for(int i=0;i<42;i++){
                    double y=i+t;
                    double angle=TAU*t+.53*y;
                    signalPoint(i%3==0?ParticleTypes.CAMPFIRE_SIGNAL_SMOKE:CAMP_FLARE,
                        polar(center,angle,.28+.018*y,y));
                }
                for(int j=0;j<18;j++){
                    signalPoint(ParticleTypes.END_ROD,polar(center,TAU*j/18,1.6+t*2,41+t*2));
                    signalPoint(CAMP_FLARE,polar(center,TAU*j/18,1.3+t*2,40+t*2));
                }
            }
        }else if(id==20){
            if(age==0 || age==6)sound(SoundEvents.BELL_BLOCK,1.4f,age==0?.72f:1.15f);
            if(age%2==0){
                ring(center,1+t*3,.08,28,CAMP_ALERT);
                Vec3 tip=center.lerp(campTarget,Math.min(1.,t*2));
                line(center,tip,18,CAMP_ALERT);
                ring(campTarget,.78,-.8+t*2.4,16,ParticleTypes.FLAME);
            }
        }else if(id==17){
            if(age==0)sound(SoundEvents.PHANTOM_FLAP,.6f,1.75f);
            for(int i=0;i<3;i++)point(polar(center,i*TAU/3+age*.55,.9+t,t*1.8),ParticleTypes.CLOUD);
        }else{
            if(age==0)sound(SoundEvents.AMETHYST_BLOCK_CHIME,.9f,1.3f);
            if(age%4==0)ring(center,1+t,.12,18,dust);
            for(int i=0;i<4;i++)point(polar(center,i*TAU/4,.5+t,.2+t),i==3?CAMP_ALERT:ParticleTypes.END_ROD);
        }
        return ++age>=20;
    }
    private Vec3 workshopTarget;
    static void work(String[] parts){
        int id=switch(parts[1]){
            case "coal" -> 5;
            case "plug" -> 11;
            case "smelt" -> 20;
            case "rail" -> 18;
            case "gold" -> 23;
            case "midas","gild" -> 25;
            default -> -1;
        };
        if(id<0)return;
        var fx=new PowerEffects(new String[]{"fx","Mining",Integer.toString(id),"-2",parts[2],parts[3],parts[4],"18"},
            ClassTree.forJob("Mining").node(id));
        fx.workshopTarget=new Vec3(Double.parseDouble(parts[5])+.5,Double.parseDouble(parts[6])+.5,Double.parseDouble(parts[7])+.5);
        if(!Double.isFinite(fx.anchor.lengthSqr()+fx.workshopTarget.lengthSqr()))return;
        if(active.size()>=MAX_SHOWS)return;
        active.add(fx);
    }
    private boolean workshopStep(){
        double t=age/(duration-1.);
        center=workshopTarget;
        if(id==25 && workshopTarget.distanceToSqr(anchor.add(.5,.5,.5))<.01){
            if(age==0)sound(SoundEvents.AMETHYST_BLOCK_CHIME,1.7f,.55f);
            if(age==5)sound(SoundEvents.BELL_BLOCK,.65f,1.6f);
            if(age%2==0)ring(center,.4+age*.68,-.32,48,ParticleTypes.WAX_ON);
            for(int j=0;j<6;j++)point(polar(center,j*TAU/6+age*.3,1-t,3*t),ParticleTypes.END_ROD);
            return ++age>=duration;
        }
        if(id==23 || id==25){
            double arc=Math.sin(t*Math.PI);
            center=anchor.add(.5,.5,.5).lerp(workshopTarget,t*t).add(0,1.55*arc,0);
            double angle=age*.71+anchor.z;
            point(center,ParticleTypes.WAX_ON);
            for(int side:new int[]{-1,1}){
                Vec3 v=polar(center,angle,.22*arc*side,.22*Math.sin(angle)*side);
                point(v,side<0?ParticleTypes.END_ROD:dust);
            }
            if(age==0)ring(center,.42,0,10,ParticleTypes.WAX_ON);
            if(age==duration-1)sound(SoundEvents.EXPERIENCE_ORB_PICKUP,.21f,1.1f+.12f*Math.floorMod((int)anchor.x,7));
            return ++age>=duration;
        }
        if(id==18){
            center=center.add(0,-.37,0);
            if(age==0)sound(SoundEvents.ANVIL_LAND,.25f,1.65f);
            if(age<4)for(int i=0;i<4;i++){
                double angle=i*TAU/4+TAU/8;
                point(polar(center,angle,.38+age*.06,.05*age),ParticleTypes.ELECTRIC_SPARK);
            }
            return ++age>=4;
        }
        if(id==5){
            center=anchor.add(.5,.5,.5).lerp(workshopTarget,t).add(0,2.4*Math.sin(Math.PI*t),0);
            if(age==0 || age==duration-1)sound(SoundEvents.ANVIL_LAND,.32f,1.2f+(float)t*.6f);
            for(int j=0;j<9;j++)point(polar(center,j*TAU/9+age,.16,.11*Math.sin(j*2+age)),j%3==0?ParticleTypes.FLAME:ParticleTypes.SMOKE);
        }else if(id==11){
            if(age==0)sound(SoundEvents.FIRE_EXTINGUISH,.8f,1.2f);
            if(age<8)ring(center,.65,.04*age,12,ParticleTypes.SMOKE);
            if(age<3)ring(center,.7,.1,9,ParticleTypes.LAVA);
        }else{
            if(age==0)sound(SoundEvents.ANVIL_LAND,.48f,1.65f);
            for(int j=0;j<3;j++)point(polar(center,age*.56+j*TAU/3,.6*(1-t),t-.35),ParticleTypes.FLAME);
            if(age==12)ring(center,.42,.32,12,ParticleTypes.END_ROD);
        }
        return ++age>=duration;
    }
    static void radiance(String[] parts){
        int id=switch(parts[1]){
            case "trail" -> 3;
            case "heart","store" -> 13;
            case "repel" -> 11;
            case "bell" -> 18;
            case "brand" -> 14;
            default -> -1;
        };
        if(id<0)return;
        var fx=new PowerEffects(new String[]{"fx","Cleric",Integer.toString(id),"-2",parts[2],parts[3],parts[4],id==18?"36":"12"},
            ClassTree.forJob("Cleric").node(id));
        if(!Double.isFinite(fx.anchor.lengthSqr()))return;
        fx.lightCue=parts[1];
        if(active.size()>=MAX_SHOWS)active.removeFirst();
        active.add(fx);
    }
    private boolean radianceStep(){
        center=anchor;
        switch(lightCue){
            case "trail" -> {
                if(age%3==0)ring(center,.23,.1+age*.02,6,dust);
                point(center.add(0,.09+.035*age,0),ParticleTypes.END_ROD);
            }
            case "bell" -> {
                if(age==0)sound(SoundEvents.BELL_RESONATE,1.2f,.72f);
                for(int k=0;k<3;k++){
                    double r=(age-5*k)*.94;
                    if(r<=0 || r>24)continue;
                    ring(center,r,.45+k*.25,64,k==0?ParticleTypes.END_ROD:dust);
                    if(age%3==0)ring(center,r,-.12,18,ParticleTypes.WAX_ON);
                }
            }
            case "brand" -> {
                var crown=center.add(0,2.4,0);
                for(int i=0;i<8;i++){
                    double a=TAU*i/8+age*.07;
                    line(polar(crown,a,.26,0),polar(crown,a,.57,.21),4,ParticleTypes.FLAME);
                }
                ring(crown,.24,0,12,dust);
            }
            case "repel" -> ring(center,.32+age*.21,.18+age*.07,22,ParticleTypes.WAX_ON);
            default -> {
                boolean store=lightCue.equals("store");
                if(age==0)sound(SoundEvents.AMETHYST_BLOCK_CHIME,.6f,store?1.8f:1.25f);
                if(!store && age%4==0)point(center.add(0,1.94,0),ParticleTypes.HEART);
                for(int k=0;k<4;k++)point(polar(center,k*TAU/4+age*.48,
                    store?1.4-age*.11:.52,store?2.1-age*.11:.26+.15*age),store?ParticleTypes.END_ROD:LIFE);
            }
        }
        return ++age>=duration;
    }
    private int silenced=-1;
    static void silence(String[] parts) {
        int id=Integer.parseInt(parts[3]);
        if(id!=7 && id!=21)return;
        var fx=new PowerEffects(new String[]{"fx","Paladin",parts[3],parts[1],"0","0","0",id==21?"60":"22"},
                ClassTree.forJob("Paladin").node(id));
        fx.silenced=Integer.parseInt(parts[2]);
        if(active.size()>=MAX_SHOWS)active.removeFirst();
        active.add(fx);
    }
    private boolean silenceStep() {
        var target=level.getEntity(silenced);
        if(target==null || !target.isAlive())return true;
        Vec3 head=target.position().add(0,target.getBbHeight()+.45,0);
        Vec3 eye=Minecraft.getInstance().gameRenderer.mainCamera().position();
        Vec3 right=head.subtract(eye).cross(new Vec3(0,1,0)).normalize();
        if(age==0){
            sound(id==21?SoundEvents.TRIDENT_THUNDER.value():SoundEvents.BELL_RESONATE,1f,1.3f);
            sound(SoundEvents.AMETHYST_BLOCK_CHIME,1f,.62f);
        }
        if(age<6){
            bolt(center.add(0,1.3,0),head,12);
            ring(head,.25+age*.2,-.2*age,18,ParticleTypes.ELECTRIC_SPARK);
        }
        if(age%3==0){
            double r=.42+.08*Math.cos(age*.3);
            for(int sign:new int[]{-1,1}){
                Vec3 axis=right.scale(sign*r).add(0,r,0);
                line(head.subtract(axis),head.add(axis),10,sign<0?dust:ParticleTypes.END_ROD);
            }
            ring(head,.85,-.8+.3*Math.sin(age*.3),20,dust);
        }
        return ++age>=duration;
    }

    private boolean warning;
    private static final ParticleOptions DANGER = new DustParticleOptions(0xff202e,1.7f);
    static void danger(String enemy) {
        var fx=new PowerEffects(new String[]{"fx","Paladin","11",enemy,"0","0","0","13"},
                ClassTree.forJob("Paladin").node(11));
        fx.warning=true;
        if(active.size()>=MAX_SHOWS)active.removeFirst();
        active.add(fx);
    }
    private boolean asleep;
    private static final ParticleOptions DREAM = new DustParticleOptions(0xbad9ff,.8f);
    static void lullaby(String[] parts) {
        var fx=new PowerEffects(new String[]{"fx","Bard","4",parts[1],"0","0","0","10"},
                ClassTree.forJob("Bard").node(4));
        fx.asleep=true;
        if(active.size()>=MAX_SHOWS)active.removeFirst();
        active.add(fx);
    }
    private boolean lullabyStep() {
        var mob=level.getEntity(owner);
        if(mob==null)return true;
        Vec3 v=mob.position().add(0,mob.getBbHeight()+.3+.055*age,0);
        if(age==0 || age==5){
            var axis=Minecraft.getInstance().gameRenderer.mainCamera().position().subtract(v).multiply(1,0,1).normalize().cross(new Vec3(0,1,0));
            var a=v.add(axis.scale(-.15));
            var b=v.add(axis.scale(.15));
            line(a,b,5,DREAM);
            line(b,a.add(0,.29,0),7,DREAM);
            line(a.add(0,.29,0),b.add(0,.29,0),5,DREAM);
        }
        return ++age>=duration;
    }

    private boolean bassWave;
    static void bass(String[] parts) {
        var fx=new PowerEffects(new String[]{"fx","Bard","5","-1",parts[1],parts[2],parts[3],"15"},
                ClassTree.forJob("Bard").node(5));
        fx.bassWave=true;
        if(active.size()>=MAX_SHOWS)active.removeFirst();
        active.add(fx);
    }
    private boolean bassStep() {
        center=anchor;
        if(age==0)sound(SoundEvents.GENERIC_EXPLODE.value(),1,.55f);
        double t=(age+1.)/duration;
        for(int j=0;j<48;j++){
            double a=j*TAU/48;
            Vec3 v=polar(anchor,a,t*10,.22);
            point(v,dust);
            if(j%2==0)line(v,v.add(0,(1-t)*(1.4+Math.sin(8*a+age)),0),5,ParticleTypes.FIREWORK);
            if(j%4==0)point(v,ParticleTypes.NOTE);
        }
        return ++age>=duration;
    }

    private ParticleOptions tone;
    private int reprise=-1;
    private Vec3 seat;
    static void refrain(String[] parts) {
        int id=Integer.parseInt(parts[1]);
        if(id!=23 && id!=25)return;
        var fx=new PowerEffects(new String[]{"fx","Bard",parts[1],parts[2],parts[4],parts[5],parts[6],"14"},
                ClassTree.forJob("Bard").node(id));
        fx.reprise=Integer.parseInt(parts[3]);
        if(fx.reprise<0 || fx.reprise>2 || !Double.isFinite(fx.anchor.lengthSqr()))return;
        if(active.size()>=MAX_SHOWS)active.removeFirst();
        active.add(fx);
    }

    // Let the same musician who owns this beat throw its note toward the target.
    private boolean repriseStep() {
        var actor=level.getEntity(owner);
        if(actor==null)return true;
        if(age==0){
            center=actor.position();
            double angle=level.getGameTime()*.016+(level.getGameTime()/11%(id==25?4:2))*TAU/(id==25?4:2);
            seat=polar(center,angle,2.45,1.75);
            sound(reprise==1?SoundEvents.NOTE_BLOCK_CHIME.value():
                    reprise==2?SoundEvents.NOTE_BLOCK_BELL.value():SoundEvents.NOTE_BLOCK_PLING.value(),
                    .55f,CHORD[(int)(level.getGameTime()/11%4)]);
            if(budget>0 && seat.distanceToSqr(Minecraft.getInstance().gameRenderer.mainCamera().position())>=9){
                Minecraft.getInstance().particleEngine.add(new SpectralFigure(level,seat,id==25,angle,SpectralFigure.MINSTREL));
                budget--;
            }
        }
        ParticleOptions glint=reprise==1?ParticleTypes.HAPPY_VILLAGER:
                reprise==2?ParticleTypes.ELECTRIC_SPARK:ParticleTypes.CRIT;
        double t=Math.min(1.,age/9.);
        Vec3 tip=seat.lerp(anchor,t).add(0,1.8*Math.sin(Math.PI*t),0);
        if(age<10){
            point(tip,ParticleTypes.NOTE);
            for(int j=0;j<9;j++){
                double q=Math.max(0,t-j*.018);
                Vec3 v=seat.lerp(anchor,q).add(0,1.8*Math.sin(Math.PI*q),0);
                point(v,j%3==0?glint:dust);
            }
        }else{
            ring(anchor,.27+(age-10)*.22,.12*(age-10),16,glint);
        }
        return ++age>=duration;
    }

    static void tune(String[] parts) {
        var fx=new PowerEffects(new String[]{"fx","Bard","13","-1",parts[1],parts[2],parts[3],"12"},
                ClassTree.forJob("Bard").node(13));
        double pitch=Double.parseDouble(parts[4]);
        int[] colors={0x49dfcc,0x93ed64,0xffd053,0xff8263,0xee61c6,0xbc8aff,0x8abaff};
        fx.tone=new DustParticleOptions(colors[Math.clamp((int)((pitch-.5)*5),0,colors.length-1)],1.15f);
        if(active.size()>=MAX_SHOWS)active.removeFirst();
        active.add(fx);
    }
    private boolean noteStep() {
        double t=(age+1.)/duration;
        Vec3 v=anchor.add(0,.52+t,0);
        if(age==0)point(v,ParticleTypes.NOTE);
        if(age%3==0)ring(v,.15+.72*t,0,13,tone);
        for(int j=0;j<3;j++)point(polar(v,t*TAU+j*TAU/3,.27,.12),tone);
        return ++age>=duration;
    }

    private boolean smoking;
    static void smoke(String[] parts) {
        var fx=new PowerEffects(new String[]{"fx","Assassin","2","-1",parts[1],parts[2],parts[3],"12"},
                ClassTree.forJob("Assassin").node(2));
        fx.smoking=true;
        if(active.size()>=MAX_SHOWS)active.removeFirst();
        active.add(fx);
    }
    private boolean smokeStep() {
        center=anchor;
        if(age==0)sound(SoundEvents.ENDERMAN_TELEPORT,.85f,.6f);
        double t=(age+1.)/duration;
        for(int j=0;j<22;j++) {
            double a=j*TAU/22+t;
            Vec3 v=polar(anchor,a,t*2.5,.1+t*(1.6+Math.sin(4*a)));
            point(v,ParticleTypes.LARGE_SMOKE);
            if(j%3==0)point(v,ParticleTypes.PORTAL);
        }
        return ++age>=duration;
    }

    private Vec3 venomEnd;
    private static final ParticleOptions VENOM = new DustParticleOptions(0x9dfc39,1.15f);
    static void venom(String[] parts) {
        int kind=Integer.parseInt(parts[1]);
        if(kind!=14 && kind!=17 && kind!=18 && kind!=21 && kind!=22)return;
        var fx=new PowerEffects(new String[]{"fx","Assassin",parts[1],"-1",parts[2],parts[3],parts[4],kind==21?"4":"12"},
                ClassTree.forJob("Assassin").node(kind));
        fx.venomEnd=new Vec3(Double.parseDouble(parts[5]),Double.parseDouble(parts[6]),Double.parseDouble(parts[7]));
        if(active.size()>=MAX_SHOWS)active.removeFirst();
        active.add(fx);
    }
    private boolean venomStep() {
        center=anchor;
        double t=(age+1.)/duration;
        if(id==21) {
            double angle=level.getGameTime()*.035;
            for(int j=0;j<16;j++){
                double a=angle+j*TAU/16;
                double r=2.25+1.65*Math.cos(a*6);
                point(polar(anchor,a,r,.14),j%2==0?VENOM:ParticleTypes.WITCH);
                if(age==0)point(polar(anchor,a,4,.1),dust);
            }
        } else {
            if(age==0)sound(id==18?SoundEvents.EVOKER_CAST_SPELL:SoundEvents.BREWING_STAND_BREW,.7f,1.38f);
            Vec3 v=anchor.lerp(venomEnd,t).add(0,.92+1.25*Math.sin(t*Math.PI),0);
            ring(v,.18+.15*Math.sin(t*TAU),0,6,VENOM);
            point(v,ParticleTypes.WITCH);
            if(age==duration-1)ring(venomEnd,1,.3,26,ParticleTypes.HAPPY_VILLAGER);
        }
        return ++age>=duration;
    }

    private double hailRadius;
    static void hail(String[] parts) {
        var fx=new PowerEffects(new String[]{"fx","Mage","11","-1",parts[1],parts[2],parts[3],"10"},
                ClassTree.forJob("Mage").node(11));
        fx.hailRadius=Math.clamp(Double.parseDouble(parts[4]),2,6);
        if(!Double.isFinite(fx.hailRadius))return;
        if(active.size()>=MAX_SHOWS)active.removeFirst();
        active.add(fx);
    }
    private boolean hailStep() {
        center=anchor;
        if(age==0)sound(SoundEvents.GLASS_BREAK,1.5f,.72f);
        if(age==3)sound(SoundEvents.AMETHYST_BLOCK_CHIME,1.1f,1.5f);
        double t=(age+1)/10.;
        ring(anchor,t*hailRadius,.12,28,ParticleTypes.SNOWFLAKE);
        for(int j=0;j<8;j++) {
            Vec3 tip=polar(anchor,j*TAU/8,t*hailRadius,1.6*Math.sin(Math.PI*t));
            line(tip,tip.add(0,-.4,0),4,FROST);
            point(tip,ParticleTypes.END_ROD);
        }
        return ++age>=duration;
    }

    private Vec3 frostAim;
    static void frost(String[] parts) {
        int kind = Integer.parseInt(parts[1]);
        if(kind!=0 && kind!=1 && kind!=14 && kind!=17 && kind!=18 && kind!=22) return;
        var fx = new PowerEffects(new String[]{"fx","Mage",parts[1],parts[2],parts[3],parts[4],parts[5],"4"},
                ClassTree.forJob("Mage").node(kind));
        fx.frostAim=new Vec3(Double.parseDouble(parts[6]),Double.parseDouble(parts[7]),Double.parseDouble(parts[8])).normalize();
        if(kind==0)active.removeIf(previous -> previous.frostAim!=null && previous.owner==fx.owner);
        if(active.size()>=MAX_SHOWS)active.removeFirst();
        active.add(fx);
    }
    private boolean frostStep() {
        var target=level.getEntity(owner);
        center=anchor.add(0,target==null?.3:target.getBbHeight()/2,0);
        if(id==14 && target instanceof net.minecraft.world.entity.projectile.Projectile projectile) {
            projectile.setPos(anchor);
            projectile.setDeltaMovement(Vec3.ZERO);
        }
        if(id==18 || id==22) {
            double a=level.getGameTime()*.05;
            for(int j=0;j<6;j++){
                Vec3 v=polar(center,a+j*TAU/6,.93,0);
                if(age==0) {
                    line(center.add(0,1.6,0),v,7,FROST);
                    line(v,center.add(0,-1,0),6,FROST);
                }
                point(v,ParticleTypes.SNOWFLAKE);
            }
        } else if(id==1) {
            if(age==0)sound(SoundEvents.AMETHYST_BLOCK_CHIME,1.1f,.87f);
            ring(center,.9-age*.2,.1,18,ParticleTypes.END_ROD);
        } else if(id==0) {
            if(age==0) sound(SoundEvents.GLASS_BREAK,.7f,1.6f);
            ring(center,.25+.25*age,0,22,ParticleTypes.SNOWFLAKE);
            if(age==0 && frostAim.lengthSqr()>.5)line(center,center.add(frostAim.scale(6)),24,FROST);
        } else {
            double angle=(level.getGameTime()%40)*TAU/40;
            for(int j=0;j<4;j++) {
                double a=angle+j*TAU/4;
                Vec3 v=polar(center,a,.42,.25*Math.sin(2*a));
                point(v,j%2==0?FROST:ParticleTypes.SNOWFLAKE);
            }
            if(age==0 && frostAim.lengthSqr()>.5)
                line(center,center.add(frostAim.scale(4)),14,ParticleTypes.END_ROD);
        }
        return ++age>=duration;
    }

    private Vec3 emberEnd;
    private double emberRadius;
    static void ember(String[] parts) {
        boolean path = parts[0].equals("ember");
        boolean wick = parts[0].equals("wick");
        int talent = path ? Integer.parseInt(parts[1]) : wick ? 13 : 20;
        if (path && talent != 4 && talent != 13 && talent != 15 && talent != 16 && talent != 19 && talent != 27) return;
        var fx = new PowerEffects(new String[]{"fx","Mage",Integer.toString(talent),"-1",
                path ? parts[2] : "0",path ? parts[3] : "0",path ? parts[4] : "0",path || wick ? "10" : "5"},
                ClassTree.forJob("Mage").node(talent));
        fx.emberEnd = path ? new Vec3(Double.parseDouble(parts[5]),Double.parseDouble(parts[6]),
                Double.parseDouble(parts[7])) : Vec3.ZERO;
        if (path) fx.emberRadius = Math.clamp(Double.parseDouble(parts[8]),0,14);
        else {
            fx.garden = new int[wick ? 1 : parts.length - 1];
            for(int i=0;i<fx.garden.length;i++) fx.garden[i]=Integer.parseInt(parts[i+1]);
            if (wick) fx.emberRadius = Integer.parseInt(parts[2]);
        }
        if(active.size()>=MAX_SHOWS)active.removeFirst();
        active.add(fx);
    }

    private boolean emberStep() {
        center = anchor;
        double t = (age+1)/10.;
        if (garden != null && garden.length > 0) {
            Vec3 previous = null;
            for(int entity : garden) {
                var mob = level.getEntity(entity);
                if(mob==null || !mob.isAlive()) continue;
                center = mob.position().add(0,mob.getBbHeight()+.32,0);
                if (id==13) {
                    double left = Math.max(0,emberRadius-age)/160.;
                    if(age==0) sound(SoundEvents.TNT_PRIMED,.35f,(float)(1.8-left));
                    for(int j=0;j<left*24;j++)
                        point(polar(center,TAU*j/24,.58,0),ParticleTypes.FLAME);
                    point(polar(center,TAU*left,.58,.05),ParticleTypes.END_ROD);
                    point(center,ParticleTypes.SMOKE);
                } else {
                    Vec3 link = center.add(0,-.83,0);
                    if(previous!=null) {
                        if(age==0) line(previous,link,18,dust);
                        point(previous.lerp(link,t*2),ParticleTypes.FLAME);
                    }
                    previous=link;
                }
            }
        } else if (id==13) {
            if(age==0) {
                sound(SoundEvents.GENERIC_EXPLODE.value(),2,emberRadius>5?.68f:1.1f);
                point(anchor.add(0,1,0),ParticleTypes.EXPLOSION);
            }
            double r=emberRadius*Math.sqrt(t);
            ring(anchor,r,.22,64,ParticleTypes.FLAME);
            for(int j=0;j<12;j++) {
                Vec3 ray=polar(anchor,j*TAU/12+t*.35,r*.75,.3+r*(1-t));
                point(ray,ParticleTypes.FIREWORK);
                point(ray,ParticleTypes.LARGE_SMOKE);
            }
        } else if (id==27 && anchor.equals(emberEnd)) {
            if(age==0) ring(anchor,.85,.05,16,ParticleTypes.FLAME);
        } else {
            if(age==0) sound(id==4?SoundEvents.FIRECHARGE_USE:SoundEvents.ENDERMAN_TELEPORT,.8f,1.4f);
            for(int j=0;j<6;j++) {
                Vec3 v=anchor.lerp(emberEnd,(age+j/6.)/10.);
                if(id!=4) v=v.add(0,.93,0);
                point(polar(v,t*TAU*2+j,.24,Math.sin(t*TAU+j)*.35),id==16?ParticleTypes.LARGE_SMOKE:ParticleTypes.FLAME);
                point(v,id==19?ParticleTypes.END_ROD:dust);
            }
            if(id==16) for(Vec3 end:new Vec3[]{anchor,emberEnd})
                ring(end,t*3,t*2,15,ParticleTypes.LARGE_SMOKE);
        }
        return ++age>=duration;
    }

    private Vec3 horizonEnd;
    static void horizon(String[] parts) {
        var fx = new PowerEffects(new String[]{"fx","Archer","23","-1",parts[1],parts[2],parts[3],"16"},
            ClassTree.forJob("Archer").node(23));
        fx.horizonEnd = new Vec3(Double.parseDouble(parts[4]), Double.parseDouble(parts[5]), Double.parseDouble(parts[6]));
        double length = fx.horizonEnd.distanceTo(fx.anchor);
        if (!Double.isFinite(length) || Math.abs(length - 128) > .1) return;
        if (active.size() >= MAX_SHOWS) active.removeFirst();
        active.add(fx);
    }

    private boolean splitHorizon() {
        center = anchor;
        Vec3 axis = horizonEnd.subtract(anchor).normalize();
        Vec3 side = axis.cross(Math.abs(axis.y) > .96 ? new Vec3(1,0,0) : new Vec3(0,1,0)).normalize();
        Vec3 up = axis.cross(side);
        if (age == 0) sound(SoundEvents.WARDEN_SONIC_BOOM, 2.3f, 1.1f);
        if (age == 2) sound(SoundEvents.TRIDENT_THUNDER.value(), 1.3f, 1.5f);
        if (age == 7) sound(SoundEvents.AMETHYST_BLOCK_RESONATE, 1.25f, .7f);
        if (age < 5) {
            line(anchor.add(axis.scale(2)), horizonEnd, 114, ParticleTypes.END_ROD);
            for (int sign : new int[]{-1,1}) {
                for (int i=0; i<60; i++) {
                    double t = i * .34 - age * .82;
                    Vec3 delta = side.scale(Math.cos(t)).add(up.scale(Math.sin(t))).scale(sign * (.18 + .12 * age));
                    point(anchor.add(axis.scale(2+i*1.8)).add(delta), sign > 0 ? FROST : dust);
                }
            }
        }
        for (int plane=0; plane<4; plane++) {
            Vec3 base = anchor.add(axis.scale(3+plane*5+age*.42));
            double radius = .24 + .16*age + plane*.08;
            for (int i=0; i<30; i++) {
                double t = i*TAU/30 + plane*.72;
                Vec3 radial = side.scale(Math.cos(t)).add(up.scale(Math.sin(t)));
                point(base.add(radial.scale(radius)), i%5==0 ? spark : dust);
            }
        }
        return ++age >= duration;
    }

    private Vec3 surface;
    static void ricochet(String[] parts) {
        int id = Integer.parseInt(parts[1]);
        if (id != 15 && id != 19) return;
        var fx = new PowerEffects(new String[]{"fx","Archer",parts[1],"-1",parts[3],parts[4],parts[5],"13"},
            ClassTree.forJob("Archer").node(id));
        fx.surface = new Vec3(Double.parseDouble(parts[6]), Double.parseDouble(parts[7]), Double.parseDouble(parts[8]));
        if (!Double.isFinite(fx.anchor.lengthSqr()) || fx.surface.lengthSqr() != 1) return;
        fx.stage = Math.clamp(Integer.parseInt(parts[2]), 1, 2);
        if (active.size() >= MAX_SHOWS) active.removeFirst();
        active.add(fx);
    }

    private boolean bounce() {
        center = anchor;
        if (age == 0) {
            sound(SoundEvents.AMETHYST_BLOCK_CHIME, 1.5f, stage == 1 ? .98f : 1.6f);
            sound(SoundEvents.SHIELD_BLOCK.value(), .95f, stage == 1 ? 1.4f : 1.95f);
        }
        Vec3 u = surface.y == 0 ? new Vec3(0,1,0) : new Vec3(1,0,0);
        Vec3 v = surface.cross(u);
        double radius = (.22 + age * .14) * (stage == 1 ? .8 : 1.2);
        for (int i=0; i<32; i++) {
            double phi = i * TAU / 32 + age * .065;
            Vec3 ray = u.scale(Math.cos(phi)).add(v.scale(Math.sin(phi)));
            Vec3 edge = anchor.add(ray.scale(radius)).add(surface.scale(age*.025));
            point(edge, stage == 1 ? FROST : dust);
            if (i%4 == 0) line(edge, edge.add(ray.scale(.22)).add(surface.scale(age*.11)), 4, ParticleTypes.END_ROD);
        }
        return ++age >= duration;
    }

    private static final ParticleOptions LIFE=new DustParticleOptions(0xff8295,.8f);
    private int linkA, linkB;
    static void tether(String[] parts) {
        int owner = Integer.parseInt(parts[1]);
        boolean healing=parts[0].equals("hearts");
        String tree=healing?"Cleric":"Archer";
        int talent=healing?0:5;
        for (var fx : active) {
            if (fx.owner == owner && fx.id == talent && fx.job.equals(tree) && (!healing || fx.linkA!=0)) {
                fx.linkA = Integer.parseInt(parts[2]);
                fx.linkB = Integer.parseInt(parts[3]);
                fx.duration = fx.age + 6;
                return;
            }
        }
        var fx = new PowerEffects(new String[]{"fx", tree, Integer.toString(talent), parts[1], "0", "0", "0", "6"},
            ClassTree.forJob(tree).node(talent));
        fx.linkA = Integer.parseInt(parts[2]);
        fx.linkB = Integer.parseInt(parts[3]);
        if (active.size() >= MAX_SHOWS) active.removeFirst();
        active.add(fx);
    }

    private boolean drawTether() {
        var left = level.getEntity(linkA);
        var right = level.getEntity(linkB);
        if (left == null || right == null) return true;
        Vec3 a = left.position().add(0, left.getBbHeight() * .55, 0);
        Vec3 b = right.position().add(0, right.getBbHeight() * .55, 0);
        Vec3 axis = b.subtract(a).cross(new Vec3(0,1,0)).normalize();
        for (int i=0; i<=24; i++) {
            double phase = i * TAU / 8 + age * .32;
            Vec3 strand = axis.scale(Math.sin(phase) * .12).add(0, Math.cos(phase) * .12, 0);
            Vec3 mid = a.lerp(b, i / 24.);
            if(job.equals("Cleric")){
                var player=Minecraft.getInstance().player;
                if(player!=null && player.getEyePosition().distanceToSqr(mid)<3.24)continue;
                if(age%3==0)point(mid.add(strand), LIFE);
                if(i%4==0 && age%4==0)point(mid.subtract(strand), ParticleTypes.END_ROD);
                if((age%24)==i && age%6==0)point(mid,ParticleTypes.HEART);
            }else {point(mid.add(strand),dust);point(mid.subtract(strand),FROST);}
        }
        if (age % 12 == 0) sound(SoundEvents.AMETHYST_BLOCK_CHIME, .55f, 1.45f);
        return ++age >= duration;
    }

    private List<Vec3> arrowStarts;

    static void recall(String[] parts) {
        int id = Integer.parseInt(parts[2]);
        if ((id != 2 && id != 10 && id != 17) || parts.length > 21 || parts.length % 3 != 0) return;
        var fx = new PowerEffects(new String[]{"fx", "Archer", parts[2], parts[1], "0", "0", "0", "60"},
            ClassTree.forJob("Archer").node(id));
        fx.arrowStarts = new ArrayList<>();
        for (int i = 3; i < parts.length; i += 3) {
            Vec3 start = new Vec3(Double.parseDouble(parts[i]), Double.parseDouble(parts[i+1]), Double.parseDouble(parts[i+2]));
            if (!Double.isFinite(start.lengthSqr())) return;
            fx.arrowStarts.add(start);
        }
        if (active.size() >= MAX_SHOWS) active.removeFirst();
        active.add(fx);
    }

    private boolean recallFlight() {
        Vec3 target = center.add(0, .95, 0);
        if (age == 0) sound(SoundEvents.PHANTOM_FLAP, 1.2f, id == 17 ? 1.95f : .95f);
        if (age == 1) sound(SoundEvents.ARROW_SHOOT, .85f, 1.7f);
        boolean arrived = true;
        for (Vec3 start : arrowStarts) {
            Vec3 delta = target.subtract(start);
            double distance = delta.length();
            if (age * 1.5 > distance + 2) continue;
            arrived = false;
            Vec3 dir = delta.normalize();
            double progress = Math.min(distance, age * 1.5);
            Vec3 tip = start.add(dir.scale(progress));
            line(start.add(dir.scale(Math.max(0, progress - 2.8))), tip, 8, dust);
            point(tip, ParticleTypes.END_ROD);
        }
        if (arrived) sound(SoundEvents.AMETHYST_BLOCK_CHIME, .9f, 1.55f);
        return arrived || ++age >= duration;
    }

    private boolean wind() {
        if (!Double.isFinite(anchor.lengthSqr())) return true;
        center = anchor;
        if (id == 10) {
            if (age == 0) sound(SoundEvents.AMETHYST_BLOCK_CHIME, .9f, 1.8f);
            for (int i = 0; i < 3; i++) {
                double angle = i * TAU / 3;
                line(anchor, polar(anchor, angle, .25 * age, .2 * age), 9, dust);
            }
        } else if (id == 4) {
            if (age == 0) sound(SoundEvents.BELL_RESONATE, 1.2f, 1.35f);
            ring(anchor, age + .5, .05, 64, dust);
            ring(anchor, age + .5, .45, 32, ParticleTypes.END_ROD);
        } else {
            if (age == 0) sound(SoundEvents.PHANTOM_FLAP, 1.15f, id == 7 ? .75f : 1.4f);
            if (age == 2) sound(SoundEvents.AMETHYST_BLOCK_CHIME, .9f, 1.65f);
            if (age < 9) ring(anchor, .35 + age * .38, .15, 26, ParticleTypes.CLOUD);
            double height = id == 7 ? 10 : id == 12 ? 6 : 2;
            for (int arm = 0; arm < 3; arm++) {
                for (int i = 0; i < 7; i++) {
                    double t = ((age + i * .34) % 18) / 18;
                    double angle = arm * TAU / 3 + t * TAU * 1.4;
                    Vec3 at = polar(anchor, angle, .55 + t * 1.25, t * height);
                    point(at, i == 6 ? ParticleTypes.END_ROD : i % 2 == 0 ? FROST : dust);
                }
            }
            if (id == 12 && age % 4 == 0) ring(anchor, 3.8, .1, 38, dust);
        }
        return ++age >= duration;
    }

    private boolean step(ClientLevel world) {
        if (level!=null && level!=world) return true;
        level = world;
        if(horizonEnd != null) return splitHorizon();
        if(surface != null) return bounce();
        if(owner==-1 && id==29 && job.equals("Enchanting")) {
            center=anchor;
            if(age==0)sound(SoundEvents.AMETHYST_BLOCK_RESONATE,1.15f,1.25f);
            if(age==4)sound(SoundEvents.AMETHYST_BLOCK_CHIME,1f,1.85f);
            double t=age/18.;
            if(age%2==0)ring(center,.45+t*2,.2+t*.9,22,ParticleTypes.ELECTRIC_SPARK);
            for(int i=0;i<6;i++) {
                var tip=polar(center,i*TAU/6+t*1.7,.35+t*1.6,.15+2*t);
                point(tip,ParticleTypes.END_ROD);
                line(tip,tip.add(0,.4-.4*t,0),4,dust);
            }
            return ++age>=duration;
        }
        if(owner==-1 && id==19 && job.equals("Enchanting")) {
            center=anchor;
            double phase=age*TAU/20;
            for(int i=0;i<2;i++) {
                var rune=polar(anchor,phase+i*Math.PI,.57,.52+age*.037);
                point(rune,dust);
                if(age%3==0)point(rune,ParticleTypes.ENCHANT);
            }
            if(age%5==0)point(polar(anchor,-phase,.38,1.15),ParticleTypes.END_ROD);
            return ++age>=duration;
        }
        if(owner==-1 && job.equals("Archer"))return wind();
        if(owner==-1 && job.equals("Survival"))return gateway();
        if(shaping)return shapeStep();
        if(asleep)return lullabyStep();
        if(bassWave)return bassStep();
        if(reprise>=0)return repriseStep();
        if(tone!=null)return noteStep();
        if(smoking)return smokeStep();
        if(venomEnd!=null)return venomStep();
        if(hailRadius>0)return hailStep();
        if(frostAim!=null)return frostStep();
        if(campTarget!=null)return campStep();
        if(workshopTarget!=null)return workshopStep();
        if(lightCue!=null)return radianceStep();
        if(emberEnd!=null)return emberStep();
        if(owner==-1 && job.equals("Mage"))return solarPulse();
        if(owner==-1 && job.equals("Cleric")){
            center=anchor;
            if(age==0)sound(SoundEvents.TOTEM_USE,.43f,id==23?1.1f:1.5f);
            if(age==8)sound(SoundEvents.BELL_BLOCK,.8f,1.6f);
            for(int j=0;j<8;j++){
                double t=j*TAU/8+age*.22;
                Vec3 v=polar(center,t,.4+age*.07,age*.22);
                line(v,polar(center,t-.8,.35+age*.07,age*.22-1),8,dust);
                point(v,ParticleTypes.TOTEM_OF_UNDYING);
            }
            ring(center,.2+age*.18,.15,36,ParticleTypes.END_ROD);
            return ++age>=duration;
        }
        if(strikes!=null)return fallingStars();
        if(radius>0)return !Double.isFinite(anchor.lengthSqr()) || shockwave();
        var caster = world.getEntity(owner);
        if (caster==null) return true;
        center = job.equals("Paladin") && id==25 ? anchor : caster.position();
        if (!Double.isFinite(anchor.lengthSqr())) return true;
        if(silenced>=0)return silenceStep();
        if(warning){
            if(age==0)sound(SoundEvents.BELL_BLOCK,.9f,1.9f);
            if(age%5<3){
                ring(center,.7+age*.035,1.1,18,DANGER);
                line(center.add(0,2.6,0),center.add(0,3.5,0),8,DANGER);
                point(center.add(0,2.25,0),DANGER);
            }
            return ++age>=duration;
        }
        if (linkA != 0) return drawTether();
        if (arrowStarts != null) return recallFlight();
        Vec3 castOrigin = job.equals("Archer") && id==21 ? anchor : center;
        if (age==0) {
            float pitch = tier==0 ? .94f + (id%5)*.035f : 1f;
            AbilitySound.play(castOrigin,tier,signature.cue(tier,id),SoundSource.PLAYERS,.72f+tier*.14f,pitch);
        }
        if (budget>0 && age<=timing.finish()) {
            flourish(castOrigin);
            signature.draw(castOrigin,id,tier,age,duration,timing,(pos,tip) -> point(pos,tip ? spark : dust));
        }
        if (id<23 || id>26) {
            if(job.equals("Paladin")){
                if(id==8){
                    if(age==0)sound(SoundEvents.GOAT_HORN_SOUND_VARIANTS.get(2).value(),1.25f,.95f);
                    ring(center,.4+age*.83,.65,54,dust);
                    if(age%2==0)ring(center,.2+age*.58,1.2,32,ParticleTypes.ELECTRIC_SPARK);
                    return ++age>=duration;
                }
                if(guardUntil>age)shieldSurface(caster.getLookAngle());
                if(!volleyTargets.isEmpty())thunder();
            }
            if (job.equals("Archer") && id == 21) {
                center = anchor;
                if (age == 0) sound(SoundEvents.PHANTOM_SWOOP, 2.5f, 1.55f);
                if (age % 6 == 0) sound(SoundEvents.PHANTOM_FLAP, 2.1f, 1.25f);
                ring(anchor, 1.65, .08, 32, dust);
                for (int i=0; i<4; i++) {
                    double angle = i * TAU / 4 + age * .12;
                    line(polar(anchor,angle,1.2,.12), polar(anchor,angle,1.9,.12), 5, ParticleTypes.END_ROD);
                    point(polar(anchor,angle,1.6,(age%12)*.1),FROST);
                }
                return ++age >= duration;
            }
            if(job.equals("Survival") && id==11) {
                if(age==0)sound(SoundEvents.FISHING_BOBBER_THROW,.7f,.8f);
                if(age%2==0)line(center.add(0,1.4,0),anchor,24,dust);
                if(age%6==0)ring(anchor,.38,0,10,ParticleTypes.HAPPY_VILLAGER);
                return ++age>=duration;
            }
            if(job.equals("Mining") && (id==17 || id==27)){
                if(age==0)sound(id==17?SoundEvents.BELL_BLOCK:SoundEvents.ANVIL_LAND,.46f,id==17?1.45f:1.7f);
                if(age==6 || age==12)sound(SoundEvents.AMETHYST_BLOCK_CHIME,.55f,.85f+age*.055f);
                if(age<18)ring(center,.4+age*.13,.18,26,dust);
                if(age%5==0)ring(center,1.2,.3,12,spark);
                return ++age>=duration;
            }
            if (age<10) {
                if(age==timing.hit())ring(center,1.05,.12,18,dust);
                if (job.equals("Mage") || job.equals("Archer")) {
                    line(caster.getEyePosition().add(0,-.45,0),anchor,22,spark);
                }
            } else if(age%8==0 && !SustainedCast.contains(job,id,owner)) ring(center,1.3,.15,10,dust);
            return ++age>=duration;
        }
        boolean crown=id>=25 && id<=26;
        boolean right=id%2==0;
        double a=age*.115;
        if (age==timing.pulse() || age==timing.finish()) {
            SoundEvent voice=switch(job) {
                case "Archer" -> right ? SoundEvents.PHANTOM_FLAP : SoundEvents.ARROW_SHOOT;
                case "Fighter" -> right ? SoundEvents.RAVAGER_ROAR : SoundEvents.SHIELD_BLOCK.value();
                case "Cleric" -> right ? SoundEvents.BEACON_POWER_SELECT : SoundEvents.BELL_BLOCK;
                case "Assassin" -> right ? SoundEvents.BREWING_STAND_BREW : SoundEvents.ENDERMAN_TELEPORT;
                case "Bard" -> right ? SoundEvents.NOTE_BLOCK_BASEDRUM.value() : SoundEvents.NOTE_BLOCK_CHIME.value();
                case "Druid" -> right ? SoundEvents.GRASS_PLACE : SoundEvents.ENDER_DRAGON_FLAP;
                case "Mage" -> right ? SoundEvents.NOTE_BLOCK_HAT.value() : SoundEvents.BLAZE_SHOOT;
                case "Mining" -> right ? SoundEvents.MINECART_RIDING : SoundEvents.EXPERIENCE_ORB_PICKUP;
                case "Survival" -> right ? SoundEvents.PHANTOM_FLAP : SoundEvents.FIRE_EXTINGUISH;
                case "Enchanting" -> right ? SoundEvents.AMETHYST_BLOCK_RESONATE : SoundEvents.ENCHANTMENT_TABLE_USE;
                default -> right ? SoundEvents.TRIDENT_RETURN : SoundEvents.SHIELD_BLOCK.value();
            };
            sound(voice,.24f,(crown?.63f:.83f)+age*.021f);
        }
        int elapsed=age-timing.hit();
        int expansion=timing.finish()-timing.hit();
        if (elapsed>=0 && elapsed<expansion && elapsed%2==0)
            ring(center,.9+4.2*(1-Math.pow(1-elapsed/(double)expansion,2)),.15,32,dust);
        if (age==duration-1) {
            sound(job.equals("Mage")&&!right ? SoundEvents.DRAGON_FIREBALL_EXPLODE : SoundEvents.BEACON_ACTIVATE,.75f,.85f);
            ring(job.equals("Mage")&&!right ? anchor : center,4,1.2,64,ParticleTypes.FIREWORK);
        }
        if(job.equals("Archer") && (id==24 || id==26))formation();
        if(job.equals("Paladin") && right)thunder();
        if(!volleyTargets.isEmpty() && (job.equals("Cleric") || job.equals("Assassin")))counterstrike();
        if(job.equals("Bard") && right)conduct(crown);
        if(job.equals("Bard") && !right && age%5==0){
            int seats=crown?4:2;
            for(var ally:world.players()){
                if(ally.isSpectator() || ally.position().distanceToSqr(center)>24*24)continue;
                for(int i=0;i<seats && budget>0;i++){
                    double angle=i*TAU/seats+age*.016;
                    var seat=polar(ally.position(),angle,2.45,1.35+.42*Math.sin(age*.18+i));
                    if(seat.distanceToSqr(Minecraft.getInstance().gameRenderer.mainCamera().position())<9)continue;
                    Minecraft.getInstance().particleEngine.add(new SpectralFigure(level,seat,crown,angle,SpectralFigure.MINSTREL));
                    budget--;
                }
            }
        }
        // Keep event-driven cues above at full speed. Settle decorative loops once
        // the independent aura has taken over, with a final surge before expiry.
        if(age>=100 && duration>400 && duration-age>20 && SustainedCast.contains(job,id,owner)) {
            if(signature==CastSignature.Assassin && id==26) {
                if(age%2==0)gardenClouds(a);
                return ++age>=duration;
            }
            if(signature==CastSignature.Mining && id==24) {
                if(age%2==0)locomotive();
                return ++age>=duration;
            }
            if(signature==CastSignature.Mage || (signature==CastSignature.Archer && id==25)) {
                if(age%6!=0)return ++age>=duration;
            } else {
                if(age%10==0)afterglow(a);
                return ++age>=duration;
            }
        }
        if(job.equals("Enchanting") && id>=24 && age>100 && age%6!=0) return ++age>=duration;
        if (age%2==0) switch(job) {
            case "Mining" -> {
                if (id==26) {
                    if(age==2)sound(SoundEvents.ENDERMAN_TELEPORT,1.1f,.7f);
                    for(int k=0;k<4;k++){
                        double height=(age*.25+k)%4;
                        ring(center,1.6+.4*Math.sin(a+k),height,24,k%2==0?spark:dust);
                    }
                    for(int k=0;k<12;k++){
                        double b=k*TAU/12+a;
                        Vec3 v=polar(center,b,1+age*.13,.15);
                        line(v,polar(center,b,1,3.8),6,ParticleTypes.REVERSE_PORTAL);
                    }
                } else if(id==25){
                    for(int i=0;i<12;i++){
                        double b=TAU*i/12;
                        double r=10-((age+i*6)%40)*.24;
                        Vec3 root=polar(center,b,r,.18);
                        line(root,polar(center,b,r+1,.18),6,dust);
                        point(root,spark);
                        point(root.add(0,Math.sin(r*.31)*2,0),ParticleTypes.WAX_ON);
                    }
                    ring(center,1.5,2.8+Math.sin(a)*.3,32,ParticleTypes.WAX_ON);
                    if(age%24==0)sound(SoundEvents.EXPERIENCE_ORB_PICKUP,.6f,1+age%72*.01f);
                } else if (right) {
                    locomotive();
                } else {
                    for(int j=0;j<9;j++){
                        double r=12-(age+j*4)%40*.28;
                        Vec3 v=polar(center,j*TAU/9+a*.2,r,1+.1*r);
                        line(v,v.add(0,.5,0),6,dust);point(v,spark);
                    }
                    ring(center,age%60*.4,.2,60,dust);
                }
            }
            case "Survival" -> {
                if (right) {
                    if(crown){
                        for(int j=0;j<6;j++){
                            double theta=j*TAU/6+a*.2;
                            Vec3 start=polar(center,theta,4.7,.2);
                            for(int i=1;i<=8;i++){
                                double u=i/8.;
                                Vec3 next=polar(center,theta+u*1.9,4.7-3*u,-u*4);
                                line(start,next,3,i%3==0?ParticleTypes.END_ROD:FROST);
                                if(i==1)point(start,spark);
                                start=next;
                            }
                        }
                        for(int j=0;j<7;j++){
                            double theta=j*TAU/7+a*.18;
                            Vec3 tip=polar(center,theta,1.2,3);
                            line(tip,tip.add(0,.68,0),5,ParticleTypes.WAX_ON);
                            line(tip,polar(center,theta+TAU/7,1.2,3),6,dust);
                        }
                        if(age%60==0)sound(SoundEvents.PHANTOM_FLAP,1.55f,.72f);
                    }else{
                        ring(center,1.2,-.2,20,spark);
                        if(age%6==0)ring(center,.9,.1,12,FROST);
                        if(age%24==0)sound(SoundEvents.AMETHYST_BLOCK_CHIME,1.65f,1.7f);
                    }
                } else {
                    if (crown) {
                        if(age%8==0) ring(anchor,4.8,.1,42,ParticleTypes.WAX_ON);
                        for(int j=0;j<6;j++) {
                            double b=j*TAU/6+a*.22;
                            Vec3 v=polar(anchor,b,3.6,4.9+Math.cos(a+b));
                            point(v,ParticleTypes.FLAME);
                            point(v.add(0,.2,0),dust);
                        }
                        if(age==16)sound(SoundEvents.BELL_BLOCK, .8f,1.25f);
                        break;
                    }
                    for(int j=0;j<60;j++){
                        double b=j*TAU/60;
                        point(anchor.add(2*Math.cos(b),2+2*Math.sin(b),.4*Math.sin(3*b+a)),j%2==0?dust:ParticleTypes.FLAME);
                    }
                    ring(anchor,3,.2,32,dust);
                }
            }
            case "Enchanting" -> {
                if(id==23){
                    forbiddenPage();
                    break;
                }
                if(id==26) {
                    double wave=(age%60)/60.;
                    double reach=1.1+wave*4.3;
                    if(age%60==0)sound(SoundEvents.AMETHYST_BLOCK_RESONATE,.5f,.86f);
                    if(age%60==12)sound(SoundEvents.BOOK_PAGE_TURN,.55f,1.32f);
                    if(age%4==0)ring(center,reach,.08,36,PAGE_BLUE);
                    for(int j=0;j<4;j++){
                        double angle=a*.7+TAU*j/4;
                        for(int k=0;k<14;k++){
                            double phase=angle-k*.085;
                            double r=2.25+.42*Math.sin(a+k*.13);
                            Vec3 arc=polar(center,phase,r,.2+3.9*(1-k/14.)+.3*Math.sin(angle));
                            point(arc,k==0?ParticleTypes.END_ROD:k%3==0?dust:PAGE_BLUE);
                        }
                        Vec3 crest=polar(center,angle*1.5,reach,.2+Math.sin(Math.PI*wave));
                        point(crest,ParticleTypes.ELECTRIC_SPARK);
                        line(crest,crest.add(0,.45,0),4,spark);
                    }
                    break;
                }
                if(id==24){
                    for(int side:new int[]{-1,1}){
                        for(int k=0;k<22;k++){
                            double y=k*.25;
                            point(polar(center,side*(a+y),1.5+.25*Math.sin(a+y),y),FROST);
                        }
                    }
                    if(age%40==0)sound(SoundEvents.AMETHYST_BLOCK_RESONATE,.7f,1.45f);
                }
                if(crown && !right) {
                    for(int j=0;j<4;j++) {
                        Vec3 leaf=polar(center,j*TAU/4+a*.15,4,2.5);
                        line(leaf,leaf.add(0,2,0),14,dust);
                        for(int k=0;k<5;k++)line(leaf.add(0,k*.4,0),leaf.add(1,k*.4,.5),7,spark);
                    }
                }
                for(int i=0;i<6;i++){
                    double b=i*TAU/6+a*.4;
                    Vec3 v=polar(center,b,3,2+Math.sin(a+i));
                    line(v,polar(center,b+TAU/3,3,2+Math.sin(a+i+1)),8,dust);
                    for(int j=0;j<6;j++)point(v.add(0,j*.25,0),spark);
                }
                if(right && age%8==0)ring(center,2+Math.sin(a),1+age%40*.15,12,ParticleTypes.END_ROD);
            }
            case "Mage" -> {
                if (right) clock(crown?7:4,a);
                else if (crown) {
                    for (int j=0;j<3;j++) {
                        Vec3 v=polar(anchor,j*TAU/3,10,4);
                        sun(v,1.25,a);
                        line(v,polar(anchor,(j+1)*TAU/3,10,4),18,spark);
                        line(v,v.add(0,-4,0),9,dust);
                    }
                } else sun(anchor.add(0,4,0),Math.min(2.2,.4+age*.08)*Math.min(1,(duration-age)/14.),a);
            }
            case "Bard" -> {
                for(int j=0;j<(crown?5:3);j++) {
                    double t=a+j*TAU/(crown?5:3);
                    Vec3 v=polar(center,t,right?4:2.6,2+Math.sin(3*t));
                    line(v,v.add(0,1,0),5,dust);
                    point(v,spark);
                    line(v.add(0,1,0),v.add(.45,.7,0),4,dust);
                }
                if(age%10==0) sound(SoundEvents.NOTE_BLOCK_HARP.value(),.4f,CHORD[age/10%4]);
                if(right){
                    for(int j=0;j<18;j++){
                        Vec3 v=polar(center,j*TAU/18,4,0);
                        line(v,v.add(0,.5+Math.abs(Math.sin(a+j))*2.6,0),6,j%3==0?spark:dust);
                    }
                }
                ring(center,1+age%24*.25,.1,22,dust);
            }
            case "Archer" -> {
                if(id==23){
                    Vec3 eye=caster.getEyePosition();
                    Vec3 axis=caster.getLookAngle();
                    Vec3 side=axis.cross(new Vec3(0,1,0)).normalize();
                    Vec3 up=axis.cross(side);
                    if (age<60) {
                        for(int j=0;j<3;j++){
                            double radius=(1.05-age*.016)*(1+j*.75);
                            Vec3 origin=eye.add(axis.scale(3+j*3));
                            for(int k=0;k<22;k++){
                                double b=k*TAU/22+a*(j+1);
                                point(origin.add(side.scale(Math.cos(b)*radius)).add(up.scale(Math.sin(b)*radius)),k%5==0?spark:dust);
                            }
                        }
                    }
                    if (age == 48) sound(SoundEvents.AMETHYST_BLOCK_CHIME, 1, 1.9f);
                }else{
                    if (id==25){
                        for(int i=0;i<5;i++) {
                            Vec3 v=polar(anchor,a*.24+i*TAU/5,4,7);
                            line(v,polar(anchor,a*.24+(i+2)*TAU/5,4,7),16,dust);
                            line(v,v.add(0,-(age%20)*.3,0),8,spark);
                        }
                    }else if(crown)wings(a,6);
                }
            }
            case "Paladin","Fighter" -> {
                if(job.equals("Fighter") && !right){
                    double r = crown ? 5 : 3;
                    for (int j=0;j<8;j++){
                        double b=j*TAU/8+a*.1;
                        Vec3 top=polar(center,b,r,3.5);
                        Vec3 bottom=polar(center,b,r,.4);
                        line(top,bottom,10,dust);
                        line(top,polar(center,b+TAU/8,r,3.5),9,spark);
                        if(crown)line(top,center.add(0,6,0),10,ParticleTypes.WAX_ON);
                    }
                }else if(!right){
                    for(int j=0;j<6;j++){
                        double b=j*TAU/6+a*.1;
                        Vec3 v=polar(center,b,4,0);
                        line(v,v.add(0,crown?6:3,0),10,dust);
                        line(v.add(0,3,0),polar(center,b+TAU/6,4,3),8,spark);
                    }
                }else if(job.equals("Paladin")){
                    if(!crown) {
                        for(int j=0;j<6;j++){
                            Vec3 mark=polar(center,a*.2+j*TAU/6,3,.6+Math.sin(a+j)*.3);
                            line(mark,mark.add(.3,.38,0),6,FROST);
                            line(mark.add(.3,.38,0),mark.add(0,.7,0),6,spark);
                        }
                    }
                    if(crown){
                        ring(center,2.5,4+.2*Math.sin(a),30,dust);
                        for(int j=0;j<6;j++){
                            Vec3 tip=polar(center,a*.25+j*TAU/6,2.5,4);
                            line(tip,tip.add(0,.7,0),6,spark);
                        }
                    }
                }else{
                    for(int k=0;k<5;k++){
                        double b=k*TAU/5+a*.4;
                        Vec3 v=polar(center,b,crown?1.8:.8,crown?2.6:.9);
                        line(v,polar(center,b-.5,crown?2:1,crown?.3:2.6),8,k%2==0?dust:spark);
                    }
                }
            }
            case "Cleric" -> {
                if(right){
                    Vec3 aperture = center.add(0,crown?9:5,0);
                    ring(aperture,2.5,0,36,ParticleTypes.FLAME);
                    for(int j=0;j<8;j++)line(polar(aperture,j*TAU/8+a*.2,2,0),polar(aperture,j*TAU/8+a*.2,4+Math.sin(a),0),8,dust);
                }else wings(a,crown?7:4);
                for(int j=0;j<5;j++){
                    Vec3 v=polar(center,j*TAU/5-a*.2,3,0);
                    line(v,v.add(0,right?16:5,0),12,j%2==0?spark:dust);
                }
                ring(center,3,5,32,ParticleTypes.END_ROD);
            }
            case "Druid" -> {
                if(right){
                    double h=Math.min(age*.2,crown?16:10);
                    for(int i=0;i<7;i++){
                        Vec3 v=polar(anchor,i*TAU/7,.8,0),fork=v.add(0,h*.55,0);
                        line(v,fork,10,dust);
                        Vec3 tip=polar(anchor,i*TAU/7,5,h+Math.sin(i)*2);
                        line(fork,tip,9,dust);ring(tip,2,0,7,spark);
                    }
                }else{
                    for(int i=0;i<12;i++){
                        Vec3 v=polar(center,a*.5+i*TAU/12,5,1+Math.sin(i+a));
                        line(v,polar(center,a*.5+i*TAU/12-.2,5,1.5+Math.sin(i+a)),6,dust);
                        point(v,spark);
                    }
                }
            }
            case "Assassin" -> {
                if(id==26)gardenClouds(a);
                if(id==24){
                    Vec3 head=center.add(0,3+.2*Math.sin(a),0);
                    if(age==14)sound(SoundEvents.SPLASH_POTION_BREAK,1f,.65f);
                    for(int i=0;age<26 && i<garden.length && budget>36;i++){
                        var target=level.getEntity(garden[(i+age)%garden.length]);
                        if(target==null || !target.isAlive())continue;
                        Vec3 chest=target.position().add(0,target.getBbHeight()*.6,0);
                        if(age<=14){
                            for(int j=0;j<10;j++){
                                double t=Math.max(0,(age-j*.3)/14.);
                                Vec3 drop=head.lerp(chest,t).add(0,2*Math.sin(Math.PI*t),0);
                                point(polar(drop,a+j*.5,.16,0),j%2==0?ParticleTypes.WITCH:spark);
                                point(drop,dust);
                            }
                        }else{
                            ring(chest.add(0,(age-15)*.085,0),.3+(age-15)*.12,.08,16,ParticleTypes.WITCH);
                        }
                    }
                    if(age%6==0)for(int j=0;j<9;j++){
                        double b=j*TAU/9+a*.12;
                        Vec3 tip=polar(head,b,1.8,.9);
                        line(polar(head,b-TAU/18,1.5,0),tip,8,dust);
                        line(polar(head,b+TAU/18,1.5,0),tip,8,dust);
                        point(tip,ParticleTypes.WITCH);
                    }
                    if(age%40==0)sound(SoundEvents.BREWING_STAND_BREW,.65f,.85f);
                }
                if(id==25 && age%6==0){
                    for(int k=0;k<6;k++){
                        double b=TAU*k/6+a*.3;
                        Vec3 shade=polar(center,b,4,.2);
                        line(shade,shade.add(0,1.9,0),15,ParticleTypes.LARGE_SMOKE);
                        for(int side:new int[]{-1,1})point(shade.add(side*.17,1.7,0),FROST);
                    }
                }
                if(!right)for(int j=0;j<5;j++){
                    double b=j*TAU/5+a*.45;
                    for(int i=0;i<12;i++){
                        double r=right?2+Math.sin(i*.3)*3:4-i*.23;
                        point(polar(center,b+i*.13,r,i*.32),i%3==0?spark:dust);
                    }
                }
            }
        }
        return ++age>=duration;
    }

    private void afterglow(double phase) {
        Vec3 root=switch(signature) {
            case Druid -> id==24 || id==26 ? anchor : center;
            case Survival -> id==25 ? anchor : center;
            default -> center;
        };
        if(root.distanceToSqr(Minecraft.getInstance().gameRenderer.mainCamera().position())>64*64)return;
        switch(signature) {
            case Fighter, Paladin -> {
                double r=id==25 ? 5 : 2.2;
                for(int j=0;j<6;j++){
                    Vec3 edge=polar(root,phase*.12+j*TAU/6,r,.15);
                    line(edge,edge.add(0,.55+.25*Math.sin(phase+j),0),4,dust);
                }
            }
            case Druid -> {
                if(id==26 || id==24) {
                    for(int j=0;j<5;j++) {
                        Vec3 leaf=polar(root,phase*.16+j*TAU/5,4,id==26 ? 12 : 8);
                        sprite(leaf,signature.fragment(),SHARD,tint,.19f,22,.09f,new Vec3(.06,0,.02));
                    }
                }
            }
            case Survival -> {
                if(id==25)ring(root,4.8,.14,16,ParticleTypes.WAX_ON);
                else if(id==26)ring(root,2.4,-.4,12,FROST);
            }
            case Bard -> point(polar(root,phase,2.3,2.1),ParticleTypes.NOTE);
            case Cleric -> ring(root,1.8,3.1+.25*Math.sin(phase),14,ParticleTypes.END_ROD);
            case Mining, Enchanting -> {
                for(int j=0;j<4;j++)point(polar(root,phase*.3+j*TAU/4,2,1+.5*Math.sin(phase+j)),spark);
            }
            default -> { /* The persistent crest and orbit carry these casts. */ }
        }
    }

    private void sun(Vec3 v,double r,double a) {
        for (int i=0;i<32;i++) {
            double y=(i+.5)/16-1;
            point(polar(v,i*2.4+a,r*Math.sqrt(1-y*y),y*r),i%3==0?dust:spark);
        }
        for(int j=0;j<3;j++) {
            double b=j*TAU/3+a;
            line(polar(v,b,r,0),polar(v,b-.45,r*1.8,Math.sin(b)*r),6,ParticleTypes.FLAME);
        }
        point(v,ParticleTypes.LAVA);
    }

    private void clock(double r,double a) {
        Vec3 v=anchor.add(0,.16,0);
        ring(v,r,0,56,FROST);
        for(int j=0;j<12;j++)line(polar(v,j*TAU/12,r*.82,0),polar(v,j*TAU/12,r,0),4,spark);
        line(v,polar(v,-a,r*.9,0),16,ParticleTypes.END_ROD);
        line(v,polar(v,-a/12,r*.55,0),12,dust);
        if(id==26){
            Vec3 hub=anchor.add(0,5,0);
            Vec3 tangent=new Vec3(Math.cos(a*.06),0,Math.sin(a*.06));
            for(int i=0;i<60;i++){
                double b=i*TAU/60;
                Vec3 radial=tangent.scale(Math.sin(b)).add(0,Math.cos(b),0);
                Vec3 edge=hub.add(radial.scale(2.65));
                point(edge,FROST);
                if(i%5==0)line(edge,hub.add(radial.scale(2.18)),4,ParticleTypes.ELECTRIC_SPARK);
            }
            line(hub,hub.add(tangent.scale(-Math.sin(a)*2.3)).add(0,Math.cos(a)*2.3,0),14,ParticleTypes.ELECTRIC_SPARK);
            line(hub,hub.add(tangent.scale(-Math.sin(a/12)*1.55)).add(0,Math.cos(a/12)*1.55,0),10,dust);
        }
        if(age%20==0)sound(SoundEvents.AMETHYST_BLOCK_CHIME,.45f,age%40==0?.6f:1.4f);
    }

    private void sprite(Vec3 at, Identifier mask, CastParticle.Motion kind, int color,
                        float size, int ticks, float spin, Vec3 velocity) {
        if (budget<=0) return;
        budget--;
        Minecraft.getInstance().particleEngine.add(new CastParticle(level,at,mask,kind,color,size,ticks,spin,velocity));
    }

    private void flourish(Vec3 at) {
        boolean pulse=tier==2 && age==timing.pulse();
        boolean echo=pulse || (tier==2 && age==timing.finish());
        if (!echo && age!=Math.min(timing.hit(),duration-1)) return;
        if (Minecraft.getInstance().gameRenderer.mainCamera().position().distanceToSqr(at)>64*64) return;
        float turn=id%2==0 ? .065f : -.065f;
        float scale=tier==2 ? 6.5f : tier==1 ? 4f : 2.1f;
        if(!pulse) {
            sprite(at.add(0,.09,0),signature.rim(id),FLOOR,tint,echo ? scale*1.25f : scale,
                    10+6*tier,turn,Vec3.ZERO);
        }
        if(!echo && tier>0) {
            int life=timing.finish()-timing.hit()+6;
            Vec3 high=at.add(0,tier==2 ? 4.3 : 3.1,0);
            Vec3 rise=new Vec3(0,.027,0);
            sprite(high,signature.crest(id),CREST,tint,tier==2 ? 1.7f : 1.05f,life,0,rise);
            if(tier==2) sprite(high,signature.rim(id+1),HALO,0xffedce,2.55f,life-2,-turn,rise);
        }
        if(pulse) {
            // Give the echo a different silhouette from the opening seal.
            switch(signature) {
                case Mage, Enchanting, Bard -> {
                    for(int side : new int[]{-1,1})
                        sprite(at.add(0,3.8,0),signature.rim(id),ORBIT,tint,4.3f,18,turn*side,new Vec3(0,.04,0));
                }
                case Fighter, Mining, Paladin -> {
                    for(int i=0;i<6;i++) {
                        double a=i*TAU/6;
                        sprite(polar(at,a,3.5,.36),signature.rim(id),HALO,tint,.92f,16,turn,
                                polar(Vec3.ZERO,a,.073,.11));
                    }
                }
                case Druid, Cleric, Survival -> {
                    for(int i=0;i<3;i++)
                        sprite(at.add(0,1.7*i+.5,0),signature.rim(id+i),FLOOR,tint,4.8f-i,22,turn,new Vec3(0,.17,0));
                }
                case Archer, Assassin -> {
                    for(int i=0;i<8;i++) {
                        double a=i*TAU/8;
                        sprite(polar(at,a,4,5),signature.fragment(),SHARD,tint,.85f,15,turn,
                                polar(Vec3.ZERO,a,-.28,-.34));
                    }
                }
            }
        }
        int count=4+tier*5;
        var scatter=new java.util.Random(31L*owner+id*97L+age);
        for(int i=0;i<count && budget>0;i++) {
            double a=(i+scatter.nextDouble()*.32)*TAU/count+age*.38;
            double speed=(.13+.08*tier)*(.65+scatter.nextDouble()*.7);
            double up=switch(signature) {
                case Fighter, Mining -> .1+.15*scatter.nextDouble();
                case Cleric, Enchanting, Druid -> .38+.22*scatter.nextDouble();
                default -> .18+.31*scatter.nextDouble();
            };
            Vec3 v=polar(Vec3.ZERO,a+turn*6,speed,up);
            Vec3 start=polar(at,a,echo ? 2.8 : 1.1,.3);
            if(pulse) {
                start=start.add(0,4.2,0);
                v=new Vec3(-v.x,-up*.7,-v.z);
            }
            sprite(start,signature.fragment(),SHARD,i%3==0 ? 0xfff5e1 : tint,
                    (.12f+tier*.07f)*(.7f+scatter.nextFloat()*.6f),
                    9+tier*4,turn*(i%2==0 ? 2 : -2),v);
        }
    }

    private void wings(double a,double span) {
        for(int s : new int[]{-1,1})for(int j=1;j<=9;j++){
            double u=j/9.;
            Vec3 v=center.add(s*u*span,1.5+u*(3+Math.sin(a)),Math.sin(u*3)*2);
            line(v,v.add(-s*.6,-1.8+u,0),5,j%3==0?spark:dust);
        }
    }
    private static final ParticleOptions PAGE_GOLD = new DustParticleOptions(0xffb832, 1.28f);
    private static final ParticleOptions PAGE_BLUE = new DustParticleOptions(0x48dbff, 1.28f);

    private void forbiddenPage() {
        double t=age/(double)duration;
        double open=Math.min(1,Math.min(age/14.,(duration-age)/14.));
        double spin=.48*Math.sin(t*TAU);
        Vec3 spine=center.add(0,2.65+.2*Math.sin(t*TAU),0);
        Vec3 axis=new Vec3(Math.cos(spin),0,Math.sin(spin));
        Vec3 normal=new Vec3(-axis.z,0,axis.x);
        if(age==0 || age==24 || age==48)sound(SoundEvents.BOOK_PAGE_TURN,.95f,.7f+age*.016f);
        if(age==62)sound(SoundEvents.AMETHYST_BLOCK_RESONATE,1.3f,.7f);
        if(age==70)sound(SoundEvents.ENCHANTMENT_TABLE_USE,1f,1.6f);
        line(spine,spine.add(0,1.85,0),14,ParticleTypes.END_ROD);
        for(int side:new int[]{-1,1}){
            var ink=side<0?PAGE_GOLD:PAGE_BLUE;
            double fold=(1-open)*1.35+.25;
            Vec3 wing=axis.scale(side*1.72*Math.cos(fold)).add(normal.scale(1.72*Math.sin(fold))).add(0,.32,0);
            Vec3 edge=spine.add(wing);
            line(spine,edge,15,ink);
            line(spine.add(0,1.85,0),edge.add(0,1.85,0),15,ink);
            line(edge,edge.add(0,1.85,0),15,ink);
            for(int k=1;k<=5;k++){
                Vec3 row=spine.add(0,k*.3,0);
                line(row.add(wing.scale(.18)),row.add(wing.scale(k%2==0?.82:.65)),5,ParticleTypes.ENCHANT);
            }
            // Opposite colours circle the wielder and meet at the spine.
            double theta=side*t*TAU*2;
            double radius=2.1*Math.sin(t*Math.PI);
            for(int j=0;j<8;j++)point(polar(center,theta-side*j*.056,radius,.25+t*2.7-j*.045),ink);
        }
        double turn=(age%24)*Math.PI/24;
        Vec3 leaf=axis.scale(Math.cos(turn)*1.48*open).add(normal.scale(Math.sin(turn)*1.48));
        line(spine.add(leaf),spine.add(leaf).add(0,1.8,0),9,ParticleTypes.ENCHANT);
        if(age>=62)ring(center,(age-60)*.18,1.3,30,ParticleTypes.ELECTRIC_SPARK);
    }

    private Vec3 polar(Vec3 v,double a,double r,double y) {return v.add(Math.sin(a)*r,y,Math.cos(a)*r);}
    private void ring(Vec3 v,double r,double y,int n,ParticleOptions color) {
        for(int i=0;i<n;i++)point(polar(v,i*TAU/n,r,y),color);
    }
    private void line(Vec3 from,Vec3 to,int n,ParticleOptions color) {
        for(int i=0;i<n;i++)point(from.lerp(to,(double)i/n),color);
    }
    private void point(Vec3 pos,ParticleOptions color) {
        if(budget<=0)return;
        double clearance=.75;
        if(job.equals("Survival") && id==26){
            var eye=Minecraft.getInstance().gameRenderer.mainCamera().position();
            if(eye.distanceToSqr(center)<5. && pos.y>center.y+.2 && pos.y<center.y+3.8) return;
            clearance=5.;
        }
        if(job.equals("Enchanting") && id>=23 && id<=26) {
            var camera=Minecraft.getInstance().gameRenderer.mainCamera().position();
            // Keep the wearer's sight line clear. Observers still see the full spell.
            if(center.distanceToSqr(camera)<10 && pos.y>center.y+.24 && pos.y<center.y+4.0) return;
            clearance=5.;
        }
        if(job.equals("Mining") && (id==23 || id==25))clearance=5.;
        if((job.equals("Cleric") && (id==23 || id==25)) || (job.equals("Assassin") && (id==24 || id==26)))clearance=8.;
        if(job.equals("Bard") && (id==23 || id==25)){
            // Keep the musician silhouettes readable when looking down the note's path.
            clearance=color==ParticleTypes.NOTE || color==ParticleTypes.HAPPY_VILLAGER ? 11. : 5.;
        }
        if(pos.distanceToSqr(Minecraft.getInstance().gameRenderer.mainCamera().position())<clearance)return;
        budget--;
        level.addParticle(color,pos.x,pos.y,pos.z,0,0,0);
    }
    private void sound(SoundEvent sound,float volume,float pitch) {
        Vec3 source = (job.equals("Druid") && (id==24 || id==26)) ? anchor : center;
        AbilitySound.play(source,tier,sound,SoundSource.PLAYERS,volume,pitch);
    }
}
