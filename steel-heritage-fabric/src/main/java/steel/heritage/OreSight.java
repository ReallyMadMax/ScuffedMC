package steel.heritage;

import java.util.ArrayList;
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.GuiGraphicsExtractor;
import net.minecraft.client.multiplayer.ClientLevel;
import net.minecraft.core.BlockPos;
import net.minecraft.sounds.SoundEvents;
import net.minecraft.sounds.SoundSource;
import net.minecraft.world.item.Items;
import net.minecraft.world.phys.Vec3;

/** Only draws coordinates supplied by the current server survey. */
final class OreSight {
    private record Sample(BlockPos pos, int kind) {}
    private static final int[] COLORS={0xb2b7cf,0xffcfaf,0xff9565,0xffdf46,0x4bfff5,
            0x49fc89,0x658aff,0xff485a,0xfff1df,0xd5958a,0xd898ff};
    private static final String[] NAMES={"Coal","Iron","Copper","Gold","Diamond","Emerald","Lapis","Redstone","Quartz","Debris","Ore"};
    private static final ArrayList<Sample> ores=new ArrayList<>(), pins=new ArrayList<>();
    private static ClientLevel world;
    private static long until;

    static void clear(){
        world=null;
        ores.clear();
        pins.clear();
        until=0;
    }
    static void receive(String[] parts,long tick){
        var mc=Minecraft.getInstance();
        if(world!=mc.level){clear();world=mc.level;}
        if(world==null)return;
        switch(parts[0]){
            case "song" -> {
                if(parts.length!=5)return;
                float pitch=Float.parseFloat(parts[4]);
                if(!Float.isFinite(pitch))return;
                var v=Vec3.atCenterOf(readPos(parts,1));
                AbilitySound.play(v,0,SoundEvents.AMETHYST_BLOCK_CHIME,SoundSource.BLOCKS,1f,Math.clamp(pitch,.5f,2f));
                AbilitySound.play(v,0,SoundEvents.NOTE_BLOCK_BELL.value(),SoundSource.BLOCKS,.8f,Math.clamp(pitch,.5f,2f));
            }
            case "lens" -> {ores.clear();until=tick+200;}
            case "pins" -> pins.clear();
            case "pin","ore" -> {
                boolean pin=parts[0].equals("pin");
                var list=pin?pins:ores;
                for(int i=1;i+3<parts.length && list.size()<(pin?3:7153);i+=4){
                    int kind=Integer.parseInt(parts[i+3]);
                    if(kind>=0 && kind<COLORS.length)list.add(new Sample(readPos(parts,i),kind));
                }
            }
        }
    }
    private static BlockPos readPos(String[] p,int i){
        return new BlockPos(Integer.parseInt(p[i]),Integer.parseInt(p[i+1]),Integer.parseInt(p[i+2]));
    }
    static void tick(Minecraft mc,long tick){
        if(mc.level!=world){clear();return;}
        if(world==null)return;
        if(tick>=until)ores.clear();
        if(tick%5==0){
            ores.removeIf(s->world.getBlockState(s.pos).isAir());
            pins.removeIf(s->world.getChunkSource().hasChunk(s.pos.getX() >> 4,s.pos.getZ() >> 4) && world.getBlockState(s.pos).isAir());
        }
    }
    static void draw(GuiGraphicsExtractor g,long tick){
        Minecraft mc=Minecraft.getInstance();
        if(world==null || world!=mc.level || mc.player==null)return;
        int mid=g.guiWidth()/2;
        if(!ores.isEmpty() && tick<until){
            int count=0;
            for(var ore:ores)if(silhouette(g,mc,ore) && ++count>=192)break;
            g.fill(mid-50,6,mid+50,22,0xe00f0b24);
            g.fill(mid-50,21,mid-50+(int)((until-tick)/2),22,0xffba87ff);
            g.centeredText(mc.font,"Crystal Lens  "+((until-tick+19)/20)+"s",mid,10,0xffead6ff);
        }
        if(!pins.isEmpty() && (mc.player.getMainHandItem().getItem()==Items.COMPASS ||
                mc.player.getOffhandItem().getItem()==Items.COMPASS)){
            int y=ores.isEmpty()?7:27;
            var cam=mc.gameRenderer.mainCamera();
            for(int i=0;i<pins.size();i++){
                var pin=pins.get(i);
                int x=mid+98*(i-1),color=0xff000000|COLORS[pin.kind];
                Vec3 v=Vec3.atCenterOf(pin.pos).subtract(cam.position());
                double a=Math.atan2(-v.x,v.z)-Math.toRadians(cam.yRot());
                g.fill(x-48,y,x+48,y+25,0xe0101022);
                g.fill(x-48,y,x-46,y+25,color);
                int cx=x-34,cy=y+12;
                for(int j=0;j<8;j++){
                    double r=a+j*Math.PI/4;
                    int dx=(int)Math.round(8*Math.sin(r)),dy=(int)Math.round(-8*Math.cos(r));
                    g.fill(cx+dx,cy+dy,cx+dx+1,cy+dy+1,0xffaaa1bb);
                }
                for(int d=0;d<=8;d++){
                    int px=cx+(int)Math.round(d*Math.sin(a)),py=cy-(int)Math.round(d*Math.cos(a));
                    int w=d>=6?2:1;
                    g.fill(px-w,py-w,px+w,py+w,color);
                }
                g.text(mc.font,(i+1)+" "+NAMES[pin.kind],x-20,y+3,color);
                g.text(mc.font,Math.round(v.length())+"m  Y "+pin.pos.getY(),x-20,y+14,0xffeeeaf8);
            }
        }
    }

    // Project all eight corners, then rasterize the silhouette between the
    // leftmost and rightmost intersections of the twelve edges on each row.
    private static boolean silhouette(GuiGraphicsExtractor g,Minecraft mc,Sample s){
        var renderer=mc.gameRenderer;
        var cam=renderer.mainCamera();
        var center=Vec3.atCenterOf(s.pos);
        if(center.subtract(cam.position()).toVector3f().dot(cam.forwardVector())<.97)return false;
        int w=g.guiWidth(),h=g.guiHeight();
        var projected=renderer.projectPointToScreen(center);
        if(Math.abs(projected.x)>1.4 || Math.abs(projected.y)>1.5)return false;
        double[] xs=new double[8],ys=new double[8];
        double top=h,bottom=0;
        for(int i=0;i<8;i++){
            Vec3 v=renderer.projectPointToScreen(center.add((i&1)==0?-.47:.47,(i&2)==0?-.47:.47,(i&4)==0?-.47:.47));
            xs[i]=(1+v.x)*w/2;
            ys[i]=(1-v.y)*h/2;
            top=Math.min(top,ys[i]);bottom=Math.max(bottom,ys[i]);
        }
        int color=COLORS[s.kind],first=Math.max(0,(int)Math.floor(top)),last=Math.min(h-1,(int)Math.ceil(bottom));
        for(int y=first;y<=last;y++){
            double left=w,right=0;
            for(int a=0;a<8;a++)for(int bit=1;bit<=4;bit*=2){
                if((a&bit)!=0)continue;
                int b=a|bit;
                if(ys[a]==ys[b])continue;
                double t=(y+.5-ys[a])/(ys[b]-ys[a]);
                if(t<0 || t>1)continue;
                double x=xs[a]+(xs[b]-xs[a])*t;
                left=Math.min(left,x);right=Math.max(right,x);
            }
            int l=Math.max(0,(int)left),r=Math.min(w,(int)Math.ceil(right));
            if(l>=r)continue;
            g.fill(l,y,r,y+1,(y==first || y>=last-1?0xdd000000:0x43000000)|color);
            g.fill(l,y,l+1,y+1,0xec000000|color);
            g.fill(r-1,y,r,y+1,0xec000000|color);
        }
        return true;
    }
}
