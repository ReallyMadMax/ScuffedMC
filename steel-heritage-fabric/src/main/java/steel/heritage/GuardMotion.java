package steel.heritage;

import java.util.LinkedHashMap;
import java.lang.ref.WeakReference;
import net.minecraft.world.entity.LivingEntity;
import net.minecraft.client.Minecraft;
import net.minecraft.resources.Identifier;
import net.minecraft.sounds.SoundEvent;
import net.minecraft.sounds.SoundSource;
import net.minecraft.world.phys.Vec3;
import steel.heritage.ElementMotion.Plot;
import steel.heritage.WandEffects.Tone;
import static java.lang.Math.*;

/** A short summoning bloom on the wearer and directional flashes on mitigated hits. */
final class GuardMotion implements WandVolume.Motion {
    private static final double TURN=2*PI;
    private static final SoundEvent ABSORB=sound("absorb"), CRACK=sound("fracture"),
            BREAK=sound("shatter"), LOCK=sound("ironclad");
    private static SoundEvent sound(String name){
        return SoundEvent.createVariableRangeEvent(Identifier.parse("steel_heritage:cast.guard_"+name));
    }
    private static final LinkedHashMap<Integer,GuardMotion> recent=new LinkedHashMap<>();
    static void clear(){recent.clear();}

    private final boolean raising,panel;
    private final Vec3 origin;
    private final WeakReference<LivingEntity> wearer;
    private final int hex,iron;
    private final float pool,reduction,absorbed;
    // Keep the flat-top lattice in sync with weave/guard.rs.
    private final double panelRadius;
    private static final double CELL=.38, ROW=sqrt(3)*CELL;
    private final java.util.Map<Integer,Integer> charge=new java.util.HashMap<>();

    static double readRadius(String[] fields){
        double radius=Double.parseDouble(fields[9]);
        if(!(radius>0 && radius<=8))throw new IllegalArgumentException("Invalid shield radius");
        return radius;
    }
    private final int[] colors;
    private final SpellSurface floor;
    private final long tick;
    private Vec3 normal;
    private Tone[] attack;

    static void open(Vec3 at){
        AbilitySound.play(at,1,ABSORB,SoundSource.PLAYERS,.42f,1.42f);
    }
    GuardMotion(String[] fields,Tone[] tones,Vec3 at,Vec3 axis){
        origin=at;normal=axis;raising=false;panel=false;wearer=new WeakReference<>(null);
        hex=clamp(Integer.parseInt(fields[13]),0,7);
        iron=clamp(Integer.parseInt(fields[14]),0,7);
        panelRadius=readRadius(fields);
        if(fields.length==18)for(String entry:fields[17].split(";")){
            String[] cell=entry.split(",");
            if(cell.length!=3)throw new IllegalArgumentException("Invalid shield cell");
            int q=Integer.parseInt(cell[0]),r=Integer.parseInt(cell[1]);
            charge.put(q*128+r,clamp(Integer.parseInt(cell[2]),0,255));
        }
        pool=Float.parseFloat(fields[16]);reduction=absorbed=0;
        if(!(pool>=0 && pool<=1))throw new IllegalArgumentException("Invalid shield capacity");
        floor=null;tick=Minecraft.getInstance().level.getGameTime();
        colors=new int[tones.length];
        for(int i=0;i<colors.length;i++)colors[i]=tones[i].color;
    }
    static void receive(String[] fields,Tone[] tones,Vec3 at,Vec3 delta){
        var mc=Minecraft.getInstance();
        if(mc.gameRenderer.mainCamera().position().distanceToSqr(at)>96*96)return;
        int id=Integer.parseInt(fields[10]);
        var motion=new GuardMotion(id,fields,tones,at,delta);
        if(motion.panel){
            WandVolume.path(at,motion);
            motion.play(at);
            return;
        }
        if(motion.raising){
            WandVolume.path(at,motion);
            AbilitySound.play(at.add(0,1,0),1,ABSORB,SoundSource.PLAYERS,.42f,1.42f);
            return;
        }
        recent.values().removeIf(old->motion.tick-old.tick>2);
        if(recent.size()>=32)recent.pollFirstEntry();
        recent.put(id,motion);
        WandVolume.path(at,motion);
        motion.play(at.add(0,1,0));
    }
    // The server sends the guard before the associated bolt burst. Use the
    // final sweep direction here, including the last turn of a ricochet.
    static boolean contact(int id,Tone[] tones,Vec3 at,Vec3 delta){
        var hit=recent.remove(id);
        if(hit==null || Minecraft.getInstance().level.getGameTime()-hit.tick>2
                || hit.origin.distanceToSqr(at)>6)return false;
        if(delta.lengthSqr()>.01)hit.normal=delta.normalize().scale(-1);
        hit.attack=tones;
        AbilitySound.play(at,1,tones[0].accent,SoundSource.PLAYERS,.19f,1.28f);
        return true;
    }
    private GuardMotion(int id,String[] fields,Tone[] tones,Vec3 at,Vec3 delta){
        raising=fields[1].equals("raise");
        panel=fields[1].equals("panel");
        panelRadius=panel?readRadius(fields):1;
        origin=at;
        normal=delta.lengthSqr()>.01?delta.normalize():new Vec3(0,0,1);
        hex=clamp(Integer.parseInt(fields[11]),0,7);
        iron=clamp(Integer.parseInt(fields[12]),0,7);
        pool=Float.parseFloat(fields[13]);
        reduction=Float.parseFloat(fields[14]);
        absorbed=Float.parseFloat(fields[15]);
        if(!(pool>=-1&&pool<=1&&reduction>=0&&reduction<=1&&absorbed>=0&&absorbed<=1))
            throw new IllegalArgumentException("Invalid guard cue");
        var level=Minecraft.getInstance().level;
        wearer=new WeakReference<>(level.getEntity(id) instanceof LivingEntity body?body:null);
        tick=level.getGameTime();
        colors=new int[tones.length];
        for(int i=0;i<colors.length;i++)colors[i]=tones[i].color;
        floor=reduction>0?new SpellSurface(level,at,2,true):null;
    }
    private void play(Vec3 at){
        if(pool>=0){
            var cue=pool==0?BREAK:pool<.4?CRACK:ABSORB;
            AbilitySound.play(at,1,cue,SoundSource.PLAYERS,.57f+.22f*absorbed,1.08f-.031f*hex);
        }
        if(reduction>0)AbilitySound.play(at,1,LOCK,SoundSource.PLAYERS,
                (pool>=0?.48f:.68f)+reduction*.16f,1.04f-.027f*iron);
    }
    @Override public int ticks(){return raising?28:14+max(hex,iron)+(pool==0?3:0);}

    @Override public void draw(Plot plot,double t,float partial){
        if(raising){
            var body=wearer.get();
            if(body==null || body.isRemoved())return;
            Vec3 offset=body.getPosition(partial).subtract(origin);
            Vec3 facing=body.getViewVector(partial);
            Vec3 right=facing.cross(abs(facing.y)>.96?new Vec3(0,0,1):new Vec3(0,1,0)).normalize();
            Vec3 vertical=right.cross(facing);
            Vec3 center=offset.add(0,body.getEyeHeight(),0).add(facing.scale(.58)).subtract(vertical.scale(.18));
            double fade=min(1,(1-t)*4);
            bloom((x,y,z,h,a,c)->plot.block(center.x+right.x*x+vertical.x*y+facing.x*z,
                    center.y+right.y*x+vertical.y*y+facing.y*z,
                    center.z+right.z*x+vertical.z*y+facing.z*z,h*fade,a,c),t);
            return;
        }
        Vec3 side=normal.cross(abs(normal.y)>.96?new Vec3(0,0,1):new Vec3(0,1,0)).normalize();
        Vec3 up=side.cross(normal);
        // Local depth points back toward the incoming shot.
        Plot plane=(x,y,z,h,a,c)->plot.block(side.x*x+up.x*y+normal.x*z,
            1.08+side.y*x+up.y*y+normal.y*z,side.z*x+up.z*y+normal.z*z,h,a,c);
        if(panel){
            // The impact cue is centered on just the struck cell.
            double fade=pow(1-t,3);
            cell((x,y,z,h,a,c)->plot.block(side.x*x+up.x*y,side.y*x+up.y*y,
                    side.z*x+up.z*y,h,a,c),0,0,pool+(1-pool)*fade,1.4*sqrt(fade),true);
            return;
        }
        if(pool>=0)bloom(plane,t);
        if(reduction>0){
            var body=wearer.get();
            if(body!=null&&!body.isRemoved()){
                var shift=body.getPosition(partial).subtract(origin);
                if(shift.lengthSqr()<25){
                    double yaw=toRadians(body.yBodyRotO+(body.yBodyRot-body.yBodyRotO)*partial);
                    double height=body.getBbHeight()/1.8;
                    Plot attached=(x,y,z,h,a,c)->plot.block(x+shift.x,y*height+shift.y,z+shift.z,h,a,c);
                    armor(attached,t,-sin(yaw),cos(yaw));
                }
            }
            ground(plot,t);
        }
        if(attack!=null && t<.62){
            double u=t/.62;
            for(int i=0;i<24;i++){
                double a=i*2.39996,r=(.28+.12*(i%6))*sqrt(u);
                double z=(pool>=0?.92:.38)+u*(.12+i%5*.13);
                plane.block(r*cos(a),r*sin(a)-.55*u*u,z,.062*(1-u),a+u*4,
                        i%5==0?0xfff9df:attack[i%attack.length].color);
            }
        }
    }

    void shield(Plot plane,double time){
        int limit=(int)ceil((panelRadius+CELL)/(1.5*CELL));
        double pulse=1+.04*sin(time*.16);
        for(int q=-limit;q<=limit;q++)for(int r=-limit;r<=limit;r++){
            double x=1.5*CELL*q,y=ROW*(r+q*.5);
            if(x*x+y*y>pow(panelRadius+CELL,2))continue;
            double strength=charge.getOrDefault(q*128+r,255)/255.;
            if(strength>0)cell(plane,x,y,strength,pulse,false);
        }
        // Close the clipped cells along the actual collision circle. Each
        // arc fades and disappears with the cell directly beneath it.
        int count=(int)ceil(TURN*panelRadius/.035);
        for(int i=0;i<count;i++){
            double a=TURN*i/count,x=panelRadius*cos(a),y=panelRadius*sin(a);
            double q=x/(1.5*CELL),r=y/ROW-q*.5,s=-q-r;
            int u=(int)round(q),v=(int)round(r),w=(int)round(s);
            if(abs(u-q)>abs(v-r) && abs(u-q)>abs(w-s))u=-v-w;
            else if(abs(v-r)>abs(w-s))v=-u-w;
            double strength=charge.getOrDefault(u*128+v,255)/255.;
            if(strength>0)plane.block(x,y,0,.024*strength*pulse,a,
                    ElementFusion.mix(0x101421,colors[(i/9)%colors.length],strength));
        }
    }

    private void cell(Plot plane,double x,double y,double strength,double pulse,boolean flash){
        // Inset each outline so an intact neighbor cannot light up a broken cell.
        double width=(.011+.018*strength)*pulse;
        double radius=CELL-.036;
        int steps=panelRadius>3?4:7;
        for(int edge=0;edge<6;edge++){
            double a=edge*PI/3,b=a+PI/3;
            int tint=ElementFusion.mix(0x101421,colors[edge%colors.length],strength);
            for(int n=0;n<steps;n++){
                double k=(double)n/steps;
                double px=x+radius*(cos(a)*(1-k)+cos(b)*k);
                double py=y+radius*(sin(a)*(1-k)+sin(b)*k);
                if(!flash && px*px+py*py>panelRadius*panelRadius)continue;
                plane.block(px,py,0,width,a,tint);
            }
        }
        // A small bright core distinguishes damaged cells from open holes.
        if(flash || x*x+y*y<panelRadius*panelRadius)
            plane.block(x,y,0,.049*strength*pulse,PI/4,ElementFusion.mix(0x101421,colors[0],strength));
    }

    private void bloom(Plot p,double t){
        double size=.31+.014*hex;
        int rings=hex>=6?2:1;
        for(int q=-rings;q<=rings;q++)for(int r=-rings;r<=rings;r++){
            int ring=max(abs(q+r),max(abs(q),abs(r)));
            if(ring>rings)continue;
            double u=t-ring*.073;
            if(u<0)continue;
            double x=1.5*size*q,y=sqrt(3)*size*(r+q*.5);
            double scale=1-pow(max(0,1-u*8),3);
            double z=.96-.21*(x*x+y*y)-.14*sin(min(1,u*3)*PI);
            int color=colors[(q+2*r+12)%colors.length];
            double drop=pool==0?max(0,(t-.18)*1.25):0;
            for(int edge=0;edge<6;edge++){
                double a=edge*PI/3,b=a+PI/3;
                for(int n=0;n<7;n++){
                    double k=n/7.,dx=x+size*scale*(cos(a)*(1-k)+cos(b)*k);
                    double dy=y+size*scale*(sin(a)*(1-k)+sin(b)*k);
                    int seed=edge*7+n+ring;
                    if(pool<.4 && u>.25 && seed%9==0)continue;
                    double drift=drop*(seed%7)*.105;
                    double h=(ring==0?.037:.027)*scale*(1-.86*drop);
                    int tint=u<.115||n==0?0xf5ffff:color;
                    p.block(dx*(1+drop)+drift*cos(seed),dy*(1+drop)-1.65*drop*drop,
                            z+drift,h,drop*seed,tint);
                    if(hex==7 && ring<2 && n%2==0)
                        p.block(dx*.86,dy*.86,z-.19,h*.64,a,0xffeb9a);
                }
            }
            if(ring==0){
                for(int i=0;i<28;i++){
                    double a=i*2.4,d=size*sqrt(i/28.);
                    if(t<.23)p.block(d*cos(a),d*sin(a),z,.067*(1-t/.23),a,0xdbffff);
                    if(pool<.65&&t>=.1&&i<20){
                        double v=(i%10)*.032,angle=i<10?.65:3.94;
                        p.block(v*cos(angle)+.024*sin(i*4),v*sin(angle)-drop*drop,z+.025,
                                .019*(1-drop),angle,0xffffff);
                    }
                }
            }
        }
        if(hex>=3){
            double radius=(.63+.09*hex)*(1+.46*t);
            for(int i=0;i<84;i++){
                double a=i*TURN/84;
                if(i%7==6)continue;
                p.block(cos(a)*radius,sin(a)*radius,.56,.016+.009*(i%7==0?1:0),
                        a,hex>=5&&i%3==0?0xffffff:colors[i%colors.length]);
            }
        }
    }

    void armor(Plot p,double t,double fx,double fz){
        double snap=pow(max(0,1-t*8),3),fade=min(1,(1-t)*2.3);
        int gold=0xffbd45;
        for(int side:new int[]{-1,1}){
            double x=side*(.39+.24*snap);
            for(int row=0;row<3;row++){
                for(int col=-1;col<=1;col++){
                    double z=.13*col;
                    p.block(x*fz+z*fx,1.43-row*.11,z*fz-x*fx,.087*fade,0,
                            row==2?gold:row==0?0x8794a9:0x394357);
                }
            }
            for(int i=0;i<6;i++){
                double y=1.36-.09*i;
                double lateral=side*(.054+.095*(i%3)+snap*.17);
                double depth=.31+snap*.2;
                p.block(lateral*fz+depth*fx,y,depth*fz-lateral*fx,.079*fade,0,
                        i%3==2?gold:0x58627c);
                if(iron>=3)p.block(x*fz+.18*fx,y-.33,.18*fz-x*fx,.059*fade,0,
                        i%3==0?gold:0x445068);
                if(iron==7)p.block(.22*side*fz+.23*fx,y-.56,.23*fz-.22*side*fx,
                        .073*fade,0,i%3==0?gold:0x566076);
            }
            for(int i=0;i<28;i++){
                double v=i/28.;
                if(v>t*5.8)break;
                double lateral=side*(.21+.063*sin(floor(i/3.)*5));
                double depth=.385-.11*v;
                p.block(lateral*fz+depth*fx,1.37*(1-v),depth*fz-lateral*fx,
                        .034*fade,0,i%5==0?colors[i%colors.length]:gold);
            }
        }
    }

    private void ground(Plot p,double t){
        if(t<.13||!floor.grounded(origin))return;
        double fade=min(1,(1-t)*2.3);
        int gold=0xffbd45;
        var ground=new SurfacePlot(p,(x,z)->floor.offset(origin.x+x,origin.z+z),1,true);
        double reach=(1.18+.127*iron)*(1-pow(max(0,1-(t-.13)*3.4),3));
        int branches=5+iron;
        for(int i=0;i<branches;i++){
            ground.beginStroke();
            double a=TURN*i/branches+.54;
            for(int j=0;j<34;j++){
                double d=.064*j;
                if(d>reach*(1-.08*(i%4)))break;
                double wobble=.084*sin(floor(j/4.)*4+i)*min(1,d*3);
                double x=d*cos(a)-wobble*sin(a),z=d*sin(a)+wobble*cos(a);
                int color=j%6==0?colors[i%colors.length]:j%5==0?0xfffada:gold;
                ground.block(x,.035,z,.034*fade,a,color);
                if(iron>=5&&j%7==4)ground.block(x,.05+.26*sin(PI*t),z,.025*fade,a+t*3,color);
            }
            ground.endStroke(false);
        }
        if(iron>=6){
            for(int i=0;i<96;i++){
                double a=i*TURN/96;
                ground.block(reach*cos(a),.036,reach*sin(a),.021*fade,a,0xffec99);
            }
        }
    }
}
