package steel.heritage;

import java.util.LinkedHashMap;
import net.minecraft.client.Minecraft;
import net.minecraft.resources.Identifier;
import net.minecraft.sounds.SoundEvent;
import net.minecraft.sounds.SoundSource;
import net.minecraft.world.phys.Vec3;
import steel.heritage.ElementMotion.Plot;
import steel.heritage.WandEffects.Tone;
import static java.lang.Math.*;

/** A momentary mirror, a directional return and a flash on the original caster. */
final class ReflectionMotion implements WandVolume.Motion {
    private static final SoundEvent RETURN=SoundEvent.createVariableRangeEvent(
            Identifier.parse("steel_heritage:cast.guard_reflect"));
    private static final LinkedHashMap<Integer,ReflectionMotion> recent=new LinkedHashMap<>();
    private static final int SILVER=0xf6ffff;
    private final Vec3 at,axis,right,up;
    private final double distance,face;
    private final int tier;
    private final Tone[] guard;
    private Tone[] incoming;
    private final long tick;

    static void clear(){recent.clear();}

    static void receive(int id,int tier,Tone[] tones,Vec3 at,Vec3 delta,boolean fromMirror){
        var motion=new ReflectionMotion(tier,tones,at,delta,fromMirror);
        recent.values().removeIf(old->motion.tick-old.tick>2);
        if(recent.size()>=32)recent.pollFirstEntry();
        // A redirected spell emits its own flight and impact on the server.
        // Keep the chime without drawing a second, fixed-speed return.
        if(!fromMirror){
            recent.put(id,motion);
            WandVolume.path(at,motion);
        }
        AbilitySound.play(at,1,RETURN,SoundSource.PLAYERS,.76f,1.06f-motion.tier*.016f);
    }

    static boolean contact(int id,Tone[] tones,Vec3 at){
        var motion=recent.remove(id);
        if(motion==null||motion.at.distanceToSqr(at)>4
                ||Minecraft.getInstance().level.getGameTime()-motion.tick>2)return false;
        motion.incoming=tones;
        return true;
    }

    private ReflectionMotion(int rank,Tone[] tones,Vec3 start,Vec3 delta,boolean fromMirror){
        at=start;
        tier=clamp(rank,0,7);
        guard=incoming=tones;
        tick=Minecraft.getInstance().level.getGameTime();
        distance=delta.length();
        face=fromMirror?0:min(.92,distance*.3);
        axis=distance<.001?new Vec3(0,0,1):delta.normalize();
        right=axis.cross(abs(axis.y)>.95?new Vec3(0,0,1):new Vec3(0,1,0)).normalize();
        up=right.cross(axis);
    }

    @Override public int ticks(){return 13+tier;}

    @Override public void draw(Plot mesh,double t,float partial){
        Plot p=(x,y,z,h,a,c)->mesh.block(
                right.x*x+up.x*y+axis.x*z,
                right.y*x+up.y*y+axis.y*z,
                right.z*x+up.z*y+axis.z*z,h,a,c);
        double age=t*ticks(),arrival=5+.08*tier;
        if(face>0)mirror(p,age,t);
        if(distance>.1 && age<arrival+4)rebound(p,age,arrival);
        if(age>=arrival)impact(p,(age-arrival)/(ticks()-arrival));
    }

    private void mirror(Plot p,double age,double t){
        double open=1-pow(max(0,1-age/1.8),3);
        double release=pow(max(0,(t-.28)/.72),2);
        double size=(.9+.067*tier)*open;
        // Fold four bevelled facets outward, then peel them apart along their seams.
        for(int side=0;side<4;side++){
            double a=side*PI/2,b=a+PI/2;
            int tint=guard[side%guard.length].color;
            for(int n=0;n<16;n++){
                double k=n/16.;
                double x=(cos(a)*(1-k)+cos(b)*k)*size*.83;
                double y=(sin(a)*(1-k)+sin(b)*k)*size*1.2;
                double z=face-.32*(1-open)+.32*release;
                double h=.043*(1-release);
                p.block(x*(1+release),y*(1+release),z,h,a,n%4==0?SILVER:tint);
                p.block(x*.77,y*.77,z+.16,h*.68,b,SILVER);
                if(tier>=3){
                    double drift=release*(.5+n%4*.26);
                    p.block(x*1.22,y*1.22,z-.25+drift,h*.7,a+drift,tier>=6?0xffdf85:tint);
                }
                if(n%4==0 && age<5){
                    double d=k*size;
                    p.block(cos(a)*d*.65,sin(a)*d,.24+face-.28*k,
                            .055*(1-age/5),a,SILVER);
                }
            }
        }
        for(int i=0;i<18+tier*3;i++){
            double angle=i*2.4,fly=min(1,age/7),r=(.58+i%6*.14)*fly;
            p.block(cos(angle)*r,sin(angle)*r,face+(i%4-.7)*fly*.22,
                    .067*(1-t),angle+fly*3,i%3==0?SILVER:incoming[i%incoming.length].color);
        }
    }

    private void rebound(Plot p,double age,double arrival){
        double front=(age-.7)/(arrival-.7);
        int samples=clamp((int)ceil(distance*9),12,130);
        int strands=tier>=6?4:2;
        for(int i=0;i<=samples;i++){
            double k=(double)i/samples,lag=front-k;
            if(lag<0||lag>.87)continue;
            double strength=1-lag/.87,z=face+(distance-face)*k;
            double width=sin(PI*k)*(.23+.027*tier);
            p.block(0,0,z,.065*strength,0,SILVER);
            for(int j=0;j<strands;j++){
                double a=j*2*PI/strands;
                double spread=width*(1+.23*sin(4*PI*k));
                int tint=j%2==0?guard[i%guard.length].color:incoming[i%incoming.length].color;
                p.block(cos(a+.85)*spread,sin(a+.85)*spread,z,.052*strength,a,tint);
            }
        }
        // Leading chevrons point toward the original attacker even from a side view.
        for(int i=0;i<(tier>=5?4:2);i++){
            double z=face+front*(distance-face)-i*.54;
            if(z<face||z>distance+.2)continue;
            for(int arm=0;arm<4;arm++)for(int n=0;n<7;n++){
                double a=arm*PI/2,r=n*(.06+.004*tier);
                if(z-r<face)continue;
                p.block(r*cos(a),r*sin(a),z-r,.046,a,i==0?SILVER:guard[i%guard.length].color);
            }
        }
    }

    private void impact(Plot p,double u){
        double radius=(1-(1-u)*(1-u))*(.82+.052*tier);
        for(int i=0;i<12+tier;i++){
            double a=2*PI*i/(12+tier);
            for(int j=0;j<5;j++){
                double r=radius*(.52+.12*j)*(i%2==0?1:.62);
                p.block(cos(a)*r,sin(a)*r,distance+(i%3-1)*r*.42,.061*(1-u),a,
                        j<2?SILVER:incoming[i%incoming.length].color);
            }
        }
    }
}
