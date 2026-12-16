package steel.heritage;

import java.util.ArrayDeque;
import steel.heritage.ElementMotion.Shape;
import net.minecraft.client.renderer.texture.TextureAtlasSprite;
import net.minecraft.client.Camera;
import net.minecraft.core.BlockPos;
import net.minecraft.client.Minecraft;
import net.minecraft.client.multiplayer.ClientLevel;
import net.minecraft.client.particle.SingleQuadParticle;
import net.minecraft.client.renderer.state.level.QuadParticleRenderState;
import net.minecraft.data.AtlasIds;
import net.minecraft.resources.Identifier;
import net.minecraft.util.LightCoordsUtil;
import net.minecraft.world.phys.Vec3;
import org.joml.Quaternionf;
import org.joml.Vector3f;
import steel.heritage.WandEffects.Tone;

/** One world-space formation per spell, irrespective of frame rate. */
public final class WandVolume extends SingleQuadParticle {
    private static final Identifier WHITE=Identifier.parse("steel_heritage:glint");
    private static final int MAX_FORMATIONS=24;
    private static final ArrayDeque<WandVolume> live=new ArrayDeque<>();
    private static final Quaternionf[] FACES={
        new Quaternionf(), new Quaternionf().rotateY((float)Math.PI),
        new Quaternionf().rotateY(1.5707964f),new Quaternionf().rotateY(-1.5707964f),
        new Quaternionf().rotateX(1.5707964f),new Quaternionf().rotateX(-1.5707964f)
    };
    private static final Identifier[] MASKS=java.util.Arrays.stream(Shape.values())
            .map(s->Identifier.parse("steel_heritage:spell_"+s.name().toLowerCase(java.util.Locale.ROOT)))
            .toArray(Identifier[]::new);
    private TextureAtlasSprite[] sprites;
    private final Tone tone;
    private final boolean darkOrVoid;
    static final int VISIBILITY=256;
    private final SpellSurface surface;
    private final ImpactFace facing;
    private final Vec3 origin;
    private final float perimeter;
    private final int rim;
    interface Motion {
        int ticks();
        void draw(ElementMotion.Plot plot,double t,float partial);
    }
    private final Motion path;
    private final boolean ward;
    private static final ArrayDeque<WandVolume> paths=new ArrayDeque<>();
    private final float radius,weight;
    private final ElementFusion fusion;
    private final boolean impact;
    private final ModifierMotion modifiers;
    private final int elementTicks;
    private final long visualSeed;
    private final float viewYaw;

    private static final java.util.LinkedHashMap<String,WandVolume> auras=new java.util.LinkedHashMap<>();
    static boolean active(String key){
        var v=auras.get(key);
        return v!=null && v.isAlive() && v.level==Minecraft.getInstance().level;
    }
    static void cancel(String key){
        var old=auras.remove(key);
        if(old!=null)old.remove();
    }
    static void renew(String key,Vec3 at,GuardAura motion){
        var mc=Minecraft.getInstance();
        // Circle lease renewals continue the same sound and animation clock.
        if(motion.circle() && active(key)){
            var circle=auras.get(key);
            circle.lifetime=circle.age+motion.ticks();
            return;
        }
        cancel(key);
        auras.values().removeIf(v->!v.isAlive()||v.level!=mc.level);
        while(auras.size()>=96)auras.pollFirstEntry().getValue().remove();
        var volume=new WandVolume(mc.level,at,motion);
        if(motion.circle())volume.startField();
        auras.put(key,volume);
        mc.particleEngine.add(volume);
    }
    static void clear() {
        auras.values().forEach(WandVolume::remove);
        auras.clear();
        live.forEach(WandVolume::remove);
        live.clear();
        GuardMotion.clear();
        ReflectionMotion.clear();
        paths.forEach(WandVolume::remove);
        paths.clear();
    }
    static void path(Vec3 at,Motion motion){
        var mc=Minecraft.getInstance();
        if(mc.level==null||mc.gameRenderer.mainCamera().position().distanceToSqr(at)>VISIBILITY*VISIBILITY)return;
        paths.removeIf(v->!v.isAlive()||v.level!=mc.level);
        while(paths.size()>=96)paths.removeFirst().remove();
        var volume=new WandVolume(mc.level,at,motion);
        paths.addLast(volume);
        mc.particleEngine.add(volume);
    }
    private WandVolume(ClientLevel level,Vec3 at,Motion motion){
        super(level,at.x,at.y,at.z,Minecraft.getInstance().getAtlasManager()
            .getAtlasOrThrow(AtlasIds.PARTICLES).getSprite(WHITE));
        path=motion;
        visualSeed=0;
        viewYaw=0;
        facing=ImpactFace.UP;
        origin=at;
        surface=null;
        perimeter=0;
        rim=0;
        ward=impact=hasPhysics=false;
        tone=null;
        darkOrVoid=motion instanceof ChannelMotion beam && beam.darkOrVoid();
        fusion=null;
        modifiers=null;
        radius=weight=1;
        elementTicks=motion.ticks();
        lifetime=motion instanceof GuardAura?elementTicks:motion instanceof SolarMotion?1:SpellMotion.visualTicks(elementTicks);
        setSize(4,4);
        if(motion instanceof ChannelMotion beam)setBoundingBox(beam.bounds(at));
    }

    private long fieldId;
    static boolean refresh(long field,int ticks){
        for(var v:live)if(v.fieldId==field && v.isAlive() && v.level==Minecraft.getInstance().level){
            v.lifetime=v.age+ticks;
            return true;
        }
        return false;
    }
    boolean lingering(){return fieldId!=0;}
    double fieldLight(long elapsed){
        return Math.clamp(Math.min((elapsed+1)/5.,(lifetime-elapsed)/6.),0.,1.);
    }
    // Solid formations settle once and fracture only at expiry. Rain, bolts and
    // other moving effects keep cycling at their original animation speed.
    static double sustainedTime(double frame,int duration){
        double ramp=Math.min(9,duration*.25);
        if(frame<ramp)return .35*frame/ramp;
        if(frame>duration-ramp)return 1-.35*(duration-frame)/ramp;
        return .35+.30*(frame-ramp)/(duration-2*ramp);
    }
    static ElementFusion emit(Tone[] tones,Vec3 at,SpellMotion spell,ModifierMotion.Phase phase,ImpactFace facing,long field,int duration,Vec3 delta) {
        var mc=Minecraft.getInstance();
        if(mc.level==null || mc.gameRenderer.mainCamera().position().distanceToSqr(at)>VISIBILITY*VISIBILITY)return null;
        live.removeIf(v->!v.isAlive() || v.level!=mc.level);
        while(live.size()>=MAX_FORMATIONS)live.removeFirst().remove();
        var volume=new WandVolume(mc.level,at,tones,spell,phase,facing,delta);
        if(field!=0){
            volume.fieldId=field;
            volume.lifetime=duration;
            volume.startField();
        }
        live.addLast(volume);
        mc.particleEngine.add(volume);
        var elements=java.util.Arrays.asList(tones);
        boolean absorbs=elements.contains(Tone.Dark) || elements.contains(Tone.Void);
        if (volume.impact && absorbs) {
            DarkFields.absorb(mc.level,volume,BlockPos.containing(at),volume.radius,volume.elementTicks,volume.rift());
        }
        if (volume.impact && (!absorbs || volume.eclipse())) for (Tone element : tones) {
            if (element != Tone.Light && element != Tone.Fire && element != Tone.Divine
                    && element != Tone.Lightning) continue;
            // Emit on the exposed side, including for wall and ceiling contacts.
            var pos = BlockPos.containing(at.add(facing.normal.scale(.35)));
            Fireflies.illuminate(mc.level, volume, pos, SpellMotion.visualTicks(volume.elementTicks));
            break;
        }
        return volume.fusion;
    }

    boolean eclipse(){return fusion!=null && fusion.isPair(Tone.Light,Tone.Dark);}

    private boolean rift(){
        return fusion==null || fusion.doubled()?tone==Tone.Void:fusion.isPair(Tone.Earth,Tone.Void) || fusion.isPair(Tone.Nature,Tone.Void) || fusion.isPair(Tone.Fire,Tone.Void) || fusion.isPair(Tone.Water,Tone.Void);
    }

    private WandVolume(ClientLevel level,Vec3 at,Tone[] tones,SpellMotion spell,ModifierMotion.Phase phase,ImpactFace facing,Vec3 delta) {
        super(level,at.x,at.y,at.z,Minecraft.getInstance().getAtlasManager()
            .getAtlasOrThrow(AtlasIds.PARTICLES).getSprite(WHITE));
        path=null;
        this.facing=facing;
        origin=at;
        // Choose a readable front once. The formation stays planted when the viewer moves.
        Vec3 view=Minecraft.getInstance().gameRenderer.mainCamera().position().subtract(at);
        var local=facing.rotation.transformInverse(new Vector3f((float)view.x,(float)view.y,(float)view.z));

        perimeter=spell.radius();
        int blend=tones[0].color;
        for(int i=1;i<tones.length;i++)blend=ElementFusion.mix(blend,tones[i].color,1./(i+1));
        rim=blend;
        tone=tones[0];
        darkOrVoid=java.util.Arrays.stream(tones).anyMatch(kind->kind==Tone.Dark || kind==Tone.Void);
        impact=phase==ModifierMotion.Phase.HIT||phase==ModifierMotion.Phase.BURST;
        ward=impact&&spell.has("Ward");
        surface=impact&&facing==ImpactFace.UP?new SpellSurface(level,at,perimeter,ward):null;
        modifiers=spell.runes().isEmpty()?null:new ModifierMotion(spell,phase);
        visualSeed=java.util.concurrent.ThreadLocalRandom.current().nextLong();
        fusion=tones.length>1 ? new ElementFusion(tones,spell,visualSeed) : null;
        // Project the incoming path onto the struck surface, shared by every viewer.
        viewYaw=eclipse()?LightPair.eclipseYaw(facing,delta):(float)Math.atan2(local.x,local.z);
        radius=impact?spell.size():.46f+.07f*spell.force();
        weight=(float)Math.sqrt(spell.force());
        int ticks=fusion==null ? spell.life(ElementMotion.ticks(tone)) : fusion.ticks();
        if(ward)ticks=Math.max(ticks,spell.life(42));
        elementTicks=impact ? ticks : Math.clamp(Math.round((fusion==null?9:12)/spell.speed()),4,12);
        lifetime=SpellMotion.visualTicks(impact && modifiers!=null?Math.max(elementTicks,modifiers.ticks):elementTicks);
        hasPhysics=false;
        setSize(radius*2.8f,radius*2.8f);
    }
    @Override protected Layer getLayer(){return Layer.TRANSLUCENT;}
    private AbilitySound bed;
    private int pulseTicks;
    private boolean sustained(){
        return lingering() && (fusion==null || fusion.doubled()) && (tone==Tone.Ice || tone==Tone.Earth || tone==Tone.Nature || tone==Tone.Divine);
    }
    private void startField(){
        pulseTicks=!lingering() || sustained()?20:SpellMotion.visualTicks(elementTicks);
        updateField();
    }
    private void updateField(){
        var mc=Minecraft.getInstance();
        if(mc.gameRenderer.mainCamera().position().distanceToSqr(origin)>=48*48){
            stopField();
            return;
        }
        if(bed==null)bed=WandSound.fieldBed(origin);
        if(age%pulseTicks==0 && (lingering() || lifetime-age>2))WandSound.pulse(origin);
    }
    private void stopField(){
        if(bed!=null){
            Minecraft.getInstance().getSoundManager().stop(bed);
            bed=null;
        }
    }
    @Override public void remove(){
        stopField();
        super.remove();
    }
    @Override public void tick(){
        if(++age>=lifetime){
            if(bed!=null)WandSound.release(origin);
            remove();
            return;
        }
        if(pulseTicks>0)updateField();
        if(impact && fusion!=null && fusion.isPair(Tone.Water,Tone.Ice)){
            int duration=SpellMotion.visualTicks(elementTicks);
            int cycle=fieldId==0?age:age%duration;
            if(cycle==Math.round(duration*.29) || cycle==Math.round(duration*.57))
                AbilitySound.play(origin,2,net.minecraft.sounds.SoundEvents.GLASS_BREAK,
                        net.minecraft.sounds.SoundSource.PLAYERS,.67f,cycle<duration*.5?1.12f:.89f);
        }
    }

    @Override public void extract(QuadParticleRenderState state,Camera camera,float partial) {
        var eye=camera.position();
        // Keep the original motion speed even when Lasting extends the field.
        double frame=age+partial;
        double elapsed=(fieldId==0?frame:frame%SpellMotion.visualTicks(elementTicks))/SpellMotion.VISUAL_DURATION;
        double t=Math.clamp(elapsed/elementTicks,0,1);
        if(sustained()){
            t=sustainedTime(frame,lifetime);
            elapsed=frame/SpellMotion.VISUAL_DURATION;
        }
        float dx=(float)(x-eye.x),dy=(float)(y-eye.y),dz=(float)(z-eye.z);
        if(path instanceof GuardAura){
            path.draw(new Mesh(camera,state,dx,dy,dz,0),frame/elementTicks,partial);
            return;
        }
        if(path!=null){
            if(t<1)path.draw(new Mesh(camera,state,dx,dy,dz,t),path instanceof SolarMotion?partial:t,partial);
            return;
        }
        boolean grounded=impact && (facing!=ImpactFace.UP || surface.grounded(origin));
        boolean petals=fusion!=null && fusion.isPair(Tone.Air,Tone.Nature);
        if(fieldId!=0 || (grounded&&elapsed<14&&(!(rift() || petals) || ward))){
            var edge=conform(new Mesh(camera,state,dx,dy,dz,fieldId==0?elapsed/14:0),true);
            edge.beginStroke();
            int steps=Math.clamp((int)(perimeter*23),48,200);
            double size=fieldId==0?.034*Math.min(1,elapsed*.65):.022+.024*Math.pow(1-frame%10/10,3);
            for(int i=0;i<steps;i++){
                double a=Math.PI*2*i/steps;
                double r=perimeter/radius;
                if(ward)r*=Math.cos(Math.PI/6)/Math.cos((a+Math.PI/6)%(Math.PI/3)-Math.PI/6);
                double x=r*Math.cos(a),z=r*Math.sin(a);
                edge.block(x,.035,z,size,a,fieldId==0?rim:ElementFusion.mix(rim,0xffffff,.55*Math.pow(1-frame%10/10,3)));
            }
            edge.endStroke(true);
        }
        if(t<1){
            var mesh=new Mesh(camera,state,dx,dy,dz,t);
            if(eclipse() || rift() || (tone==Tone.Dark && fusion!=null && fusion.doubled()) || tone==Tone.Divine || fusion!=null && fusion.isPair(Tone.Light,Tone.Void)){
                mesh.basis.rotateY(viewYaw);
            }
            boolean base=fusion==null || fusion.doubled();
            boolean tree=tone==Tone.Nature && base;
            mesh.aligned=fusion!=null && fusion.dedicated();
            ElementMotion.Plot shaped=grounded && !tree && (fusion==null || !fusion.rigidFormation())?conform(mesh,ward):mesh;
            ElementMotion.Plot body=shaped;
            if(ward)body=new ElementMotion.Plot(){
                public void block(double x,double y,double z,double h,double a,int c){
                    double k=.73/Math.max(1,Math.hypot(x,z));
                    shaped.block(x*k,.22+.62*y,z*k,h*.78,a,c);
                }
                public void shape(Shape type,double x,double y,double z,double h,double a,double tilt,int c){
                    double k=.73/Math.max(1,Math.hypot(x,z));
                    shaped.shape(type,x*k,.22+.62*y,z*k,h*.73,a,tilt,c);
                }
            };
            if(!base)fusion.draw(body,t);
            else {
                double time=impact && !tree?ElementMotion.impactTime(t,elapsed):t;
                mesh.aligned=tone==Tone.Light || tree;
                new ElementMotion(tone==Tone.Light ? mesh : body,tone,time,visualSeed,fusion!=null).draw(tone);
            }
        }
        if(modifiers!=null){
            var marks=new Mesh(camera,state,dx,dy,dz,0);
            modifiers.draw(grounded?conform(marks,true):marks,impact?elapsed:t*modifiers.ticks);
        }
    }

    private ElementMotion.Plot conform(Mesh mesh,boolean anchored){
        if(surface==null)return mesh;
        return new SurfacePlot(mesh,(x,z)->surface.offset(origin.x+x*radius,origin.z+z*radius)/radius,
                radius,anchored);
    }

    private final class Mesh implements ElementMotion.Plot {
        final QuadParticleRenderState out;
        final float ox,oy,oz,u,v,fade;
        final Quaternionf rotation=new Quaternionf(),face=new Quaternionf();
        final Vector3f normal=new Vector3f();

        final Quaternionf basis=new Quaternionf(facing.rotation);
        boolean aligned;
        final Camera camera;
        final Vector3f point=new Vector3f(),cellOffset=new Vector3f();
        final float roll;
        final double progress;
        final boolean shaderPass=darkOrVoid && PortalSurface.shaders();
        Mesh(Camera camera,QuadParticleRenderState out,float ox,float oy,float oz,double t){
            progress=t;
            roll=facing.roll(camera.rotation());
            this.camera=camera; this.out=out;
            this.ox=ox; this.oy=oy; this.oz=oz;
            // A pure Void impact closes to a line before its rim becomes transparent.
            double fadeLength=impact && rift()?.14:.25;
            fade=(float)Math.min(1,(1-t)/fadeLength);
            u=(getU0()+getU1())*.5f;
            v=(getV0()+getV1())*.5f;
        }
        // Leave headroom for shader bloom on the bright rings and rift edges.
        private int particle(int rgb){
            if(!shaderPass)return rgb;
            return (((rgb&0xff00ff)*174>>8)&0xff00ff) | (((rgb&0xff00)*174>>8)&0xff00);
        }
        private void portal(com.mojang.blaze3d.vertex.PoseStack pose,PortalSurface.Mesh mesh){
            var mc=Minecraft.getInstance();
            float time=(level.getGameTime()%480+mc.getDeltaTracker().getGameTimeDeltaPartialTick(false))*(float)(Math.PI/240);
            PortalSurface.submit((RiftState)out,pose,mesh,time,shaderPass?new Quaternionf(camera.rotation()):null);
        }
        @Override public void cylinder(Vec3 start,Vec3 end,double radius,boolean portal){
            tube(start,end,radius,portal,null,0);
        }
        @Override public void conduit(Vec3 start,Vec3 end,double radius,RiftGeometry.Surface surface,double time){
            tube(start,end,radius,false,surface,time);
        }
        private void tube(Vec3 start,Vec3 end,double radius,boolean portal,RiftGeometry.Surface surface,double time){
            var span=end.subtract(start);
            double length=span.length();
            if(length<.001)return;
            var pose=new com.mojang.blaze3d.vertex.PoseStack();
            pose.translate(ox+start.x,oy+start.y,oz+start.z);
            pose.rotate(new Quaternionf().rotationTo(0,0,1,(float)(span.x/length),(float)(span.y/length),(float)(span.z/length)));
            pose.scale((float)radius,(float)radius,(float)length);
            if(surface!=null){
                var eye=new Vector3f((float)(-ox-start.x),(float)(-oy-start.y),(float)(-oz-start.z)).normalize();
                new Quaternionf().rotationTo(0,0,1,(float)(span.x/length),(float)(span.y/length),(float)(span.z/length)).transformInverse(eye);
                ((RiftState)out).addDarkCore(pose,(m,v)->RiftGeometry.conduit(m,v,surface,length,time,eye.x,eye.y));
            }else if(portal)portal(pose,RiftGeometry::portalTube);
            else ((RiftState)out).addDarkCore(pose,RiftGeometry::darkTube);
        }
        private void volume(Shape type,QuenchVolume model,float cx,float cy,float cz,float h,float yaw,float pitch){
            if(type.stratum() || type==Shape.VOID_PLANE){
                // Rock layers use local Y as their normal, portal strips use local Z.
                rotation.set(basis).rotateZ(yaw).rotateX(type==Shape.VOID_PLANE?pitch-(float)(Math.PI/2):pitch);
            }else rotation.set(basis).rotateY(yaw).rotateX(pitch);
            float size=h*model.half;
            boolean tree=type==Shape.OAK || type==Shape.WILLOW;
            boolean frostTree=tree && fusion!=null && fusion.isPair(Tone.Ice,Tone.Nature);

            boolean wither=tree && fusion!=null && fusion.isPair(Tone.Dark,Tone.Nature);
            boolean storm=tree && fusion!=null && fusion.isPair(Tone.Lightning,Tone.Nature);
            float split=storm?(float)FirePair.pop((progress-.57)*3):0;
            boolean burning=type.rift() && fusion!=null && fusion.isPair(Tone.Fire,Tone.Void);
            boolean radiant=type.rift() && fusion!=null && fusion.isPair(Tone.Light,Tone.Void);
            boolean toxic=type.rift() && fusion!=null && fusion.isPair(Tone.Venom,Tone.Void);
            boolean poisonedDrop=type==Shape.DROP && ((fusion!=null && fusion.isPair(Tone.Water,Tone.Venom)) || (path instanceof ChannelMotion beam && beam.pair(Tone.Water,Tone.Venom)));
            boolean green=type.floorFlame() && ((fusion!=null && fusion.isPair(Tone.Fire,Tone.Venom)) || (path instanceof ChannelMotion beam && beam.pair(Tone.Fire,Tone.Venom)));
            boolean frozen=type==Shape.ICEBERG && fusion!=null;
            boolean venom=frozen && fusion.isPair(Tone.Ice,Tone.Venom);
            boolean black=frozen && fusion.isPair(Tone.Ice,Tone.Dark);
            boolean custom=burning || radiant;
            if(custom)rotation.transformInverse(point.set(-cx,-cy,-cz)).normalize();
            if(model.portal.length!=0 && !custom){
                var pose=new com.mojang.blaze3d.vertex.PoseStack();
                pose.translate(cx,cy,cz);
                pose.rotate(rotation);
                pose.scale(h,h,h);
                portal(pose,model::drawPortal);
            }
            for(int side=0;side<FACES.length;side++){
                rotation.mul(FACES[side],face);
                face.transformPositiveZ(normal);
                float distance=normal.dot(cx,cy,cz);
                if(distance>=h)continue;
                float shade=Math.min(1,.85f+.15f*normal.y-.12f*normal.x);
                for(var cell:model.sides[side]){
                    if(cell.rgb()==QuenchVolume.PORTAL && !custom)continue;
                    float branch=split*Math.max(0,cell.y()+.93f)*.39f;
                    rotation.transform(cellOffset.set(cell.x()+Math.copySign(branch,cell.x()),
                            cell.y()-.24f*branch,cell.z()));
                    float x=cx+h*cellOffset.x,y=cy+h*cellOffset.y,z=cz+h*cellOffset.z;
                    if(normal.dot(x,y,z)>=-size)continue;
                    int tint=cell.rgb();
                    float alpha=fade;
                    if(tree){
                        boolean leaf=(tint>>8&255)>(tint>>16&255);
                        if(frostTree)tint=leaf?(cell.y()>.54?0xccffff:0x6addff):0x3398d6;

                        if(wither)tint=leaf?(cell.y()>.54?0x3f1c45:0x1a0c24):0x240c1c;
                        if(storm && branch>0 && Math.abs(cell.x())<.05)tint=split<.85?0xffac2b:0x381626;
                    }
                    if(type==Shape.PUFF && path instanceof ChannelMotion)tint=cell.y()<-.38?0xdee7ee:0xffffff;
                    if(type==Shape.ICE_DROP && path instanceof ChannelMotion)tint=cell.x()<-.2?0xffffff:cell.y()>.2?0xd5ffff:0x89dfff;
                    if(green)tint=FirePair.venomTint(tint);

                    if(poisonedDrop)tint=cell.y()>.38?0xd4ff73:cell.x()>.08?0x58cb05:0x25892d;
                    if(venom && FirePair.crack(cell,1)>0)tint=0x8dfe0d;
                    if(black)tint=cell.y()>.54?0x70bfff:cell.x()>.16?0x302353:0x11102a;
                    if(type==Shape.FROZEN_FIRE){
                        double crack=FirePair.crack(cell,progress);
                        if(crack>0)tint=crack>.5?0xffff97:0xff730e;
                        else alpha*=.48f;
                    }
                    if(tint==QuenchVolume.PORTAL)tint=RiftGeometry.sky(cell,point.x,point.y,progress,radiant);
                    else if(burning)tint=tint==0xffdeff?0xff8567:tint==0xb034fc?0xf32207:0xa10912;
                    else if(radiant)tint=tint==0xffdeff?0xffffff:0xffeb83;
                    else if(toxic)tint=tint==0xffdeff?0xcfff53:tint==0xb034fc?0x5de31d:0x186c26;
                    int rgb=(int)((tint>>16&255)*shade)<<16|(int)((tint>>8&255)*shade)<<8|(int)((tint&255)*shade);
                    out.add(Layer.TRANSLUCENT,x+size*normal.x,y+size*normal.y,z+size*normal.z,
                            face.x,face.y,face.z,face.w,size,u,u,v,v,((int)(alpha*255)<<24)|particle(rgb),LightCoordsUtil.FULL_BRIGHT);
                }
            }
        }
        @Override public void shape(Shape type,double x,double y,double z,double size,double angle,double tilt,int tint){
            float h=(float)size*radius;
            basis.transform(point.set((float)x,(float)y,(float)z));
            float cx=ox+point.x*radius,cy=oy+point.y*radius,cz=oz+point.z*radius;
            if(h<.002f || cx*cx+cy*cy+cz*cz<.36f+h*h*.36f)return;
            if(type==Shape.DISC && eclipse()){
                var pose=new com.mojang.blaze3d.vertex.PoseStack();
                pose.translate(cx,cy,cz);
                pose.scale(h,h,h);
                ((RiftState)out).addDarkCore(pose,(m,v)->RiftGeometry.solidSphere(m,v,tint));
                return;
            }
            if(type==Shape.VOID_WIND || type==Shape.VOID_CORE){
                var pose=new com.mojang.blaze3d.vertex.PoseStack();
                pose.translate(cx,cy,cz);
                pose.rotate(basis);
                pose.scale(h,h,h);
                if(type==Shape.VOID_CORE)portal(pose,RiftGeometry::sphere);
                else portal(pose,vertices->AirPair.ribbon(vertices,angle,tilt));
                return;
            }
            var model=QuenchVolume.get(type);
            if(model!=null){
                boolean aimedDrop=Double.isFinite(tilt) && (type==Shape.ICE_DROP || (type==Shape.DROP && path instanceof ChannelMotion));
                volume(type,model,cx,cy,cz,h,(float)angle,type.rift() || type.stratum() || type==Shape.VOID_PLANE || type==Shape.ICE_SPIRE || type==Shape.AMETHYST || aimedDrop || type==Shape.JAW_A || type==Shape.JAW_B?(float)tilt:0);
                return;
            }
            if(sprites==null)sprites=new TextureAtlasSprite[MASKS.length];
            int id=type.ordinal();
            if(sprites[id]==null)sprites[id]=Minecraft.getInstance().getAtlasManager()
                    .getAtlasOrThrow(AtlasIds.PARTICLES).getSprite(MASKS[id]);
            var sprite=sprites[id];
            if(type==Shape.BEAM){
                double planar=Math.sqrt(1-tilt*tilt);
                var axis=basis.transform(new Vector3f((float)(planar*Math.cos(angle)),(float)tilt,(float)(planar*Math.sin(angle))));
                var across=new Vector3f(-cx,-cy,-cz).cross(axis);
                if(across.lengthSquared()<1e-6f)return;
                across.normalize();
                var front=new Vector3f(axis).cross(across);
                rotation.setFromNormalized(new org.joml.Matrix3f(axis,across,front));
            }else if(Double.isNaN(tilt))rotation.set(camera.rotation()).rotateZ(roll+(float)angle);
            else {
                rotation.set(basis).rotateY((float)angle).rotateX((float)(tilt-Math.PI/2));
                rotation.transformPositiveZ(normal);
                if(normal.dot(cx,cy,cz)>0)rotation.rotateX((float)Math.PI);
            }
            // A depth-writing core hides the far half of the orbit under shader transparency sorting.
            if(shaderPass && type==Shape.DISC && (tint & 0xe0e0e0)==0){
                var pose=new com.mojang.blaze3d.vertex.PoseStack();
                pose.translate(cx,cy,cz);
                pose.rotate(rotation);
                pose.scale(h,h,h);
                ((RiftState)out).addDarkCore(pose,(m,v)->RiftGeometry.disc(m,v,tint));
                return;
            }
            out.add(Layer.TRANSLUCENT,cx,cy,cz,rotation.x,rotation.y,rotation.z,rotation.w,h,
                    sprite.getU0(),sprite.getU1(),sprite.getV0(),sprite.getV1(),
                    ((int)(fade*245)<<24)|particle(tint),LightCoordsUtil.FULL_BRIGHT);
        }
        @Override public void block(double x,double y,double z,double half,double spin,int tint){
            float h=(float)half*radius*weight;
            if(h<.002f)return;
            basis.transform(point.set((float)x,(float)y,(float)z));
            float cx=ox+point.x*radius,cy=oy+point.y*radius,cz=oz+point.z*radius;
            if(cx*cx+cy*cy+cz*cz<(path==null?1.1f:.16f)+4*h*h)return;
            rotation.set(basis);
            if (!aligned) rotation.rotateYXZ((float)spin,(float)spin*.38f,.24f);
            for(Quaternionf side:FACES){
                rotation.mul(side,face);
                face.transformPositiveZ(normal);
                if(normal.dot(cx,cy,cz)>=-h)continue;
                float shade=Math.min(1,.86f+.17f*normal.y-.08f*normal.x);
                int rgb=(int)((tint>>16&255)*shade)<<16|(int)((tint>>8&255)*shade)<<8|(int)((tint&255)*shade);
                out.add(Layer.TRANSLUCENT,cx+h*normal.x,cy+h*normal.y,cz+h*normal.z,
                    face.x,face.y,face.z,face.w,h,u,u,v,v,((int)(fade*245)<<24)|particle(rgb),LightCoordsUtil.FULL_BRIGHT);
            }
        }
    }
}
