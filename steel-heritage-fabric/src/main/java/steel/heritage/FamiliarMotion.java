package steel.heritage;

import org.joml.Matrix4f;
import java.io.DataInputStream;
import java.io.IOException;
import java.util.Locale;
import java.util.Objects;
import java.util.zip.GZIPInputStream;
import static java.lang.Math.*;

/** Pivots are absolute rest coordinates, Y up. Each part inherits only its ancestors. */
public enum FamiliarMotion {
    Fire, Water, Earth, Air, Ice, Lightning, Void, Light, Dark, Nature, Venom, Cosmic;

    public static final int PERIOD=5184, FRAMES=72;
    public static final float SPAN=5.05f, CENTER=17.45f;
    public final String id;
    public final float scale;
    private final int samples;
    private final Joint[] joints;
    private record Joint(String name,int parent,float x,float y,float z,float[] keys){}

    FamiliarMotion(){
        id=name().toLowerCase(Locale.ROOT);
        String file="/assets/steel_heritage/rigs/"+id+".gz";
        try(var in=new DataInputStream(new GZIPInputStream(Objects.requireNonNull(
                FamiliarMotion.class.getResourceAsStream(file),file)))){
            if(in.readInt()!=0x52494732)throw new IOException("Bad rig header "+file);
            scale=in.readFloat();
            joints=new Joint[in.readUnsignedShort()];
            samples=in.readUnsignedShort();
            for(int i=0;i<joints.length;i++){
                var joint=new Joint(in.readUTF(),in.readShort(),in.readFloat(),in.readFloat(),in.readFloat(),
                    new float[4*(samples+1)]);
                if(joint.parent>=i || joint.parent<(i==0?-1:0))throw new IOException("Invalid parent "+file);
                for(int j=0;j<joint.keys.length;j++)joint.keys[j]=in.readFloat();
                joints[i]=joint;
            }
            if(in.read()!=-1)throw new IOException("Unexpected rig data "+file);
        }catch(IOException ex){throw new ExceptionInInitializerError(ex);}
    }

    public int parts(){return joints.length;}
    public String jointName(int part){return joints[part].name;}

    public Matrix4f pose(int part,long ms){
        double t=TAU*floorMod(ms,PERIOD)/PERIOD;
        var m=new Matrix4f().translation((float)(.8*sin(t)),(float)(1.4*sin(2*t)),0)
            .rotateY((float)(.48*sin(t))).rotateX((float)(.045*cos(2*t))).scale(scale);
        return apply(m,part,sample(ms,0),0,0,false);
    }

    public Matrix4f iconPose(int part,long ms){
        return apply(new Matrix4f().scale(scale),part,sample(ms,0),0,0,false);
    }

    // Extra phase comes from accumulated travel, so slowing down never resets a wingbeat.
    private float sample(long ms,float travel){
        double cycle=(double)floorMod(ms,PERIOD)/PERIOD+travel;
        return min(Math.nextDown((float)samples),(float)((cycle-floor(cycle))*samples));
    }

    public Matrix4f summonedPose(int part,long ms,float distance,float speed){
        float weight=clamp(speed*1.4f,0f,1f);
        boolean walking=this==Earth;
        float stride=distance*.55f;
        float frame=sample(ms,walking?0:distance*(this==Water?.022f:.014f));
        double t=TAU*frame/samples;
        var m=new Matrix4f().scale(scale);
        if(walking){
            // Lower the hips by the stance leg's loss of vertical reach. Soles stay level.
            m.translate(0,(float)(12*(cos(.56*weight*sin(stride))-1)),0);
        }else{
            m.translate(0,(float)((1.15-.45*weight)*sin(2*t)),0);
            m.rotateX(.16f*weight);
        }
        return apply(m,part,frame,stride,weight,walking);
    }

    private static float lerp(float[] keys,int i,float u){
        return keys[i]+u*(keys[i+4]-keys[i]);
    }

    private Matrix4f apply(Matrix4f m,int part,float frame,float stride,float weight,boolean walking){
        if(part==0)return m;
        Joint j=joints[part];
        if(j.parent>0)apply(m,j.parent,frame,stride,weight,walking);
        int i=(int)frame*4;
        float u=frame-(int)frame;
        float x=lerp(j.keys,i,u),y=lerp(j.keys,i+1,u),z=lerp(j.keys,i+2,u);
        float lift=lerp(j.keys,i+3,u);
        if(walking){
            float side=j.name.endsWith(".L")?-1:1;
            float swing=side*weight*(float)sin(stride);
            float raise=weight*max(0,side*(float)cos(stride));
            float hip=-.56f*swing-.32f*raise;
            if(j.name.startsWith("Thigh")){x=hip;z=0;}
            else if(j.name.startsWith("Shin")){x=-hip+.24f*raise;z=0;}
            else if(j.name.startsWith("UpperArm"))x=x*.17f*(1-weight)+.46f*swing;
            else if(j.name.startsWith("Forearm"))x=-.18f-.18f*raise;
        }else if(weight>0){
            // Tilt the body into flight while keeping the gaze level and paws tucked.
            if(j.name.startsWith("Head"))x-=.16f*weight;
            if(j.name.startsWith("Foreleg") || j.name.startsWith("Hindleg"))x+=.46f*weight;
            if(j.name.startsWith("Thigh"))x+=.24f*weight;
            if(j.name.contains("Wing"))y*=1+.15f*weight;
        }
        return m.translate(j.x,j.y+lift,j.z).rotateZYX(z,y,x).translate(-j.x,-j.y,-j.z);
    }
}
