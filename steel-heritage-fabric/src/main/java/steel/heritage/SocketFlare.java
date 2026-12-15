package steel.heritage;

import static java.lang.Math.*;

/** A small copy of the spell glyph, in the moving socket's local coordinates.
 * The model and the bench sample the same atlas on the same clock. */
public final class SocketFlare {
    public static final int FRAMES=16, TILE=64, WIDTH=2*FRAMES*TILE, HEIGHT=64*TILE;
    public static int u(int tile,int frame){return (tile%2*FRAMES+frame)*TILE;}
    public static int v(int tile){return tile/2*TILE;}
    private SocketFlare(){}

    @FunctionalInterface public interface Pixel {
        void draw(int x,int y,int size,int rgb);
    }

    public static void bake(WandSocket socket,int frame,Pixel out){
        var rune=ModifierMotion.Rune.valueOf(socket.name());
        double t=(frame+.5)/FRAMES;
        new ModifierMotion.Glyph((x,y,z,size,roll,rgb)->{
            int u=(int)round(32+21*x),v=(int)round(32+20*z-14*y);
            if(size<.014 || max(abs(u-32),abs(v-32))<9)return;
            out.draw(u,v,clamp((int)round(size*38),1,4),rgb);
        },rune,0,1,t).draw();
    }

    public static int frame(WandSocket.Slot slot,long ms,long age){
        if(age>=0 && age<512)return (int)(age/32);
        var socket=slot.socket();
        if(socket.physical() || socket.particles())return -1;
        // Time the ripple to contact with the bottom of the bouncing arc.
        if(socket==WandSocket.Bounce){
            long elapsed=floorMod(ms,900);
            return elapsed<544?(int)(elapsed/34):-1;
        }
        int duration=ModifierMotion.Rune.valueOf(socket.name()).ticks*28;
        long elapsed=floorMod(ms+slot.index()*619L+socket.ordinal()*337L,duration+1140);
        return elapsed<duration?(int)(elapsed*FRAMES/duration):-1;
    }
}
