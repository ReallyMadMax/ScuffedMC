package steel.heritage;

import net.minecraft.client.Minecraft;
import net.minecraft.world.phys.Vec3;
import net.minecraft.world.entity.LivingEntity;
import steel.heritage.ElementMotion.Plot;
import steel.heritage.WandEffects.Tone;
import static java.lang.Math.*;

/** Server-refreshed effects. A renewal replaces the previous mesh without replaying a sound. */
final class GuardAura implements WandVolume.Motion {
    private static final int BARRIER=1, ARMOR=2, MIRROR=4, THORNS=8, INTERCEPT=16, WIND=32;
    private static final double TURN=2*PI;
    private final int flags,lease,color;
    private final Vec3 origin,normal;
    private final LivingEntity wearer;
    private final GuardMotion guard;
    private final double radius;
    private final boolean healing;
    private final long start;
    private final double mirrorRadius;

    static void receive(String[] fields,Tone[] tones,Vec3 at,Vec3 axis){
        var level=Minecraft.getInstance().level;
        if(level==null)return;
        if(fields[1].equals("circle")){
            boolean heal=Boolean.parseBoolean(fields[10]);
            double radius=Double.parseDouble(fields[12]);
            if(!(radius>0 && radius<=256))return;
            var circle=new GuardAura(at,heal,radius,Integer.parseInt(fields[11]));
            WandVolume.renew("circle/"+heal+"/"+at,at,circle);
            return;
        }
        int id=Integer.parseInt(fields[10]),mask=Integer.parseInt(fields[11]);
        int lease=clamp(Integer.parseInt(fields[12]),1,7);
        if(axis.lengthSqr()<.5)return;
        LivingEntity body=level.getEntity(id) instanceof LivingEntity e?e:null;
        String panel="panel/"+id,armor="armor/"+id;
        if((mask&BARRIER)!=0){
            if(!WandVolume.active(panel))GuardMotion.open(at);
            WandVolume.renew(panel,at,new GuardAura(fields,tones,at,axis.normalize(),null,BARRIER,lease));
        }else WandVolume.cancel(panel);
        if((mask&~BARRIER)!=0 && body!=null){
            var feet=body.position();
            WandVolume.renew(armor,feet,new GuardAura(fields,tones,feet,axis,body,mask&~BARRIER,lease));
        }else WandVolume.cancel(armor);
    }

    private GuardAura(String[] fields,Tone[] tones,Vec3 at,Vec3 axis,LivingEntity body,int mask,int ticks){
        origin=at;normal=axis;wearer=body;flags=mask;lease=ticks;color=tones[0].color;
        mirrorRadius=GuardMotion.readRadius(fields);
        guard=new GuardMotion(fields,tones,at,axis);
        radius=0;healing=false;
        start=Minecraft.getInstance().level.getGameTime();
    }
    private GuardAura(Vec3 at,boolean heal,double range,int ticks){
        origin=at;normal=Vec3.ZERO;wearer=null;flags=0;
        // A full lease renews every five ticks. Allow one late refresh without
        // restarting the field sound. Short final leases expire exactly as sent.
        lease=ticks==7?11:clamp(ticks,1,7);
        color=heal?0xffcc51:0x54ffdf;
        guard=null;radius=range;healing=heal;mirrorRadius=0;
        start=Minecraft.getInstance().level.getGameTime();
    }
    boolean circle(){return radius>0;}
    @Override public int ticks(){return lease;}
    @Override public void draw(Plot plot,double t,float partial){
        double time=start+t*lease;
        if(radius>0){
            for(int i=0;i<120;i++){
                double a=TURN*i/120+time*.009;
                double x=radius*cos(a),z=radius*sin(a);
                plot.block(x,.04+.055*sin(time*.15+6*a),z,.044,a,i%6==0?0xffffff:color);
                if(i%15==0){
                    double y=.32+.08*sin(a*3+time*.2);
                    for(int n=-2;n<=2;n++){
                        plot.block(x,y+n*.06,z,.034,a,color);
                        if(n!=0)plot.block(x-n*.06*sin(a),y+(healing?0:.055*abs(n)),z+n*.06*cos(a),.034,a,0xffffff);
                    }
                }
            }
            return;
        }
        if(flags==BARRIER){
            Vec3 side=normal.cross(abs(normal.y)>.96?new Vec3(0,0,1):new Vec3(0,1,0)).normalize();
            Vec3 up=side.cross(normal);
            guard.shield((x,y,z,h,a,c)->plot.block(side.x*x+up.x*y+normal.x*z,
                    side.y*x+up.y*y+normal.y*z,side.z*x+up.z*y+normal.z*z,
                    h,a,c),time);
            return;
        }
        if(wearer==null || wearer.isRemoved() || !wearer.isAlive())return;
        var shift=wearer.getPosition(partial).subtract(origin);
        double height=wearer.getBbHeight()/1.8;
        Plot body=(x,y,z,h,a,c)->plot.block(x+shift.x,y*height+shift.y,z+shift.z,h,a,c);
        double yaw=toRadians(wearer.yBodyRotO+(wearer.yBodyRot-wearer.yBodyRotO)*partial);
        double fx=-sin(yaw),fz=cos(yaw);
        if((flags&ARMOR)!=0)guard.armor(body,.32,fx,fz);
        if((flags&MIRROR)!=0){
            double size=mirrorRadius;
            double facing=toRadians(wearer.getYRot(partial));
            double mx=-sin(facing),mz=cos(facing);
            int steps=(int)ceil(20*size);
            for(int i=0;i<4*steps;i++){
                double a=(i/steps)*PI/2,k=(double)(i%steps)/steps;
                double x=size*(cos(a)*(1-k)-sin(a)*k);
                double y=size*(sin(a)*(1-k)+cos(a)*k);
                for(int edge=0;edge<2;edge++){
                    double r=1-edge*.18,z=.81+edge*.12;
                    body.block(x*r*mz+z*mx,1+y*r,z*mz-x*r*mx,.032+.009*cos(i*.31-time*.2),a,
                        edge==1 || i%5==0?0xeaffff:color);
                }
            }
        }
        if((flags&THORNS)!=0)for(int i=0;i<48;i++){
            double a=i*TURN/48+time*.025,y=.86+.22*sin(a*3+time*.06);
            for(int j=0;j<=(i%4==0?4:0);j++){
                double r=.59+j*.067;
                body.block(r*cos(a),y+j*.052,r*sin(a),.059-j*.007,a,j==4?0xff6961:j==0?0x258352:0xacf555);
            }
        }
        if((flags&INTERCEPT)!=0)for(int i=0;i<3;i++){
            double a=time*.075+i*TURN/3;
            for(int j=0;j<16;j++){
                double b=TURN*j/16,r=1.12+.16*cos(b);
                body.block(r*cos(a),1+.33*sin(a)+.21*sin(b),r*sin(a),.036,b,j%4==0?color:0x50e5ff);
            }
        }
        if((flags&WIND)!=0)for(int i=0;i<32;i++){
            double a=i*TURN/32,x=.25*pow(sin(a),3),y=.016*(13*cos(a)-5*cos(2*a)-2*cos(3*a)-cos(4*a));
            body.block(x*fz,2.22+y+.045*sin(time*.3),-x*fx,.034,a,i%7==0?0xffefcf:0xff416c);
        }
    }
}
