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
    public record Mount(float x,float y,float z,float span){}
    public static Mount mount(int index,boolean pair,long ms){
        if(!pair)return new Mount(0,CENTER,0,SPAN);
        double a=2*PI*floorMod(ms,4320)/4320.+index*PI;
        // Opposite ends of a tilted circle. Keep the low point clear of the collar at 13.4.
        return new Mount((float)(2.77*cos(a)),(float)(17.58-1.39*sin(a)),(float)(2.395*sin(a)),SPAN*.825f);
    }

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
            placeAccents();
            accents=java.util.List.copyOf(accents);
        }catch(IOException ex){throw new ExceptionInInitializerError(ex);}
    }

    // Coordinates are voxel centres in the rest pose. Each glint inherits its own joint.
    public record Accent(int part,int x,int y,int z,int rgb,float size,int phase){
        public float pulse(long ms){
            double a=TAU*floorMod(ms+phase,PERIOD/2)/(PERIOD/2);
            return (float)pow(.5+.5*cos(a),8);
        }
        public float star(long ms){return size*(.23f+.77f*pulse(ms));}
        public float halo(long ms){return size*(1.25f+.56f*pulse(ms));}
        public int alpha(long ms){return 106+round(133*pulse(ms));}
    }
    private java.util.List<Accent> accents=new java.util.ArrayList<>();
    public java.util.List<Accent> accents(){return accents;}
    private void mark(String bone,int x,int y,int z,int rgb,float size,int phase){
        for(int i=0;i<joints.length;i++)if(joints[i].name.equals(bone)){
            accents.add(new Accent(i,x,y,z,rgb,size,phase));
            return;
        }
        throw new IllegalArgumentException(id+" missing joint "+bone);
    }
    private void eyes(String bone,int x,int y,int z,int rgb,int phase){
        mark(bone,x-2,y,z,rgb,5,phase);
        mark(bone,x+2,y,z,rgb,5,phase);
    }
    private void tips(int x,int y,int z,int color){
        mark("Wing.L",-x,y,z,color,10,870);
        mark("Wing.R",x,y,z,color,10,1730);
    }
    private void placeAccents(){
        switch(id){
            case "fire" -> {mark("Torso",0,0,10,0xff7616,13,0);tips(18,19,-9,0xffbe32);}
            case "water" -> {
                mark("Head",-8,12,13,0xffb334,6,0);
                mark("Head",0,12,12,0xffb334,6,0);
                mark("Fluke",17,0,-5,0x28edff,12,1360);
            }
            case "earth" -> {
                mark("Head",-3,24,5,0xffbd26,6,0);
                mark("Head",3,24,5,0xffbd26,6,0);
                mark("Torso",0,13,7,0x32ffc8,14,1220);
            }
            case "air" -> {mark("Torso",0,0,11,0xffbe46,12,0);tips(19,18,-7,0x73edff);}
            case "ice" -> {
                mark("Sceptre",-14,15,10,0x4fffff,13,0);
                mark("Torso",0,1,6,0x72dcff,10,870);
                mark("Head",0,21,5,0xc3faff,9,1730);
            }
            case "lightning" -> {
                eyes("Head",0,11,12,0x6bdeff,0);
                mark("Thunderbolt",16,11,10,0xffd024,15,1300);
            }
            case "void" -> {mark("Eye",-1,3,17,0xfa5aff,12,0);tips(14,19,-6,0xc94aff);}
            case "light" -> {
                mark("Torso",0,1,6,0x48ebff,12,0);
                mark("Halo",0,22,9,0xffca43,13,1300);
            }
            case "dark" -> {
                eyes("Head",0,6,11,0xff3218,0);
                mark("Torso",0,1,6,0xff6d14,11,1300);
            }
            case "nature" -> {
                mark("Torso",0,2,8,0x9eff2d,11,0);
                mark("Head",-11,16,6,0xff529a,11,870);
                mark("Head",11,16,6,0xff529a,11,1730);
            }
            case "venom" -> {
                eyes("Head.L",-13,6,7,0xc8ff1c,0);
                eyes("Head.C",-3,15,12,0xc8ff1c,870);
                eyes("Head.R",15,2,17,0xc8ff1c,1730);
            }
            case "cosmic" -> {
                mark("Torso",0,1,8,0x60fbff,12,0);
                mark("Orbit.L",-21,-6,4,0xffbb3b,12,870);
                mark("Orbit.R",23,-6,4,0x50efff,12,1730);
            }
            default -> throw new IllegalArgumentException("Missing accents for "+id);
        }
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
