package steel.heritage;

import net.minecraft.world.phys.Vec3;
import static steel.heritage.ElementMotion.Shape.SUN;

/** One server tick of a real solar projectile. */
record SolarMotion(Vec3 delta,double width,long tick) implements WandVolume.Motion {
    @Override public int ticks(){return 1;}
    @Override public void draw(ElementMotion.Plot out,double t,float partial){
        drawSun(out,delta.scale(t),width,tick+t);
    }
    static void drawSun(ElementMotion.Plot out,Vec3 p,double width,double time){
        out.sprite(SUN,p.x,p.y,p.z,.44*width,time*.14,0xffffff);
    }
}
