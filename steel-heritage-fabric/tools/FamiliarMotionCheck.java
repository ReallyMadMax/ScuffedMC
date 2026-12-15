import org.joml.Matrix4f;
import steel.heritage.FamiliarMotion;
import static steel.heritage.FamiliarMotion.*;

class FamiliarMotionCheck {
    static Matrix4f relative(FamiliarMotion k,int part,long ms,float distance,float speed){
        return k.summonedPose(0,ms,distance,speed).invert().mul(k.summonedPose(part,ms,distance,speed));
    }
    public static void main(String[] args){
        int joints=0;
        for(var k:values()){
            boolean travel=false;
            for(int p=0;p<k.parts();p++){
                var start=k.pose(p,0);
                if(!start.equals(k.pose(p,PERIOD)))throw new AssertionError(k+" period");
                var ref=k.iconPose(p,0);
                boolean animated=false;
                for(int i=0;i<156;i++){
                    int t=i*PERIOD/156;
                    var idle=relative(k,p,t,0,0);
                    var moving=relative(k,p,t,i*.2f,.85f);
                    for(var m:new Matrix4f[]{k.pose(p,t),k.iconPose(p,t),idle,moving})
                        if(!(m.determinant()>0 && m.isFinite()))throw new AssertionError(k+" invalid matrix");
                    if(!k.iconPose(p,t).equals(ref,.001f))animated=true;
                    if(!idle.equals(moving,.01f))travel=true;
                    if(k==Earth && (k.jointName(p).startsWith("Thigh")||k.jointName(p).startsWith("Shin"))){
                        if(!idle.equals(new Matrix4f(),.0001f))throw new AssertionError("Idle feet moved");
                        if(!relative(k,p,t,22,0).equals(idle,.0001f))throw new AssertionError("Feet did not settle");
                    }
                }
                if(p!=0 && !animated)throw new AssertionError(k+" stationary "+k.jointName(p));
                joints++;
            }
            if(!travel)throw new AssertionError(k+" no locomotion");
        }
        if(joints!=156)throw new AssertionError(joints);
        System.out.println("Verified "+joints+" joint transforms over 156 frames");
    }
}
