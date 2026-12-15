package steel.heritage;

import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.GuiGraphicsExtractor;
import net.minecraft.client.resources.sounds.SimpleSoundInstance;
import net.minecraft.sounds.SoundEvents;

/** A spectral tunnel drawn only while Steel is stepping the Titan through rock. */
final class TitanPassage {
    private static final double TAU = Math.PI * 2;
    private static double distance, length;
    private static long last;
    private static final int[] SHADES = {0xff113339,0xff144847,0xff1b6961,0xff2a9384,0xff4bd4ad,0xffb8ffd3};
    static void clear() { distance = length = 0; }

    static void receive(String[] parts, long tick) {
        double next = Double.parseDouble(parts[1]), total = Double.parseDouble(parts[2]);
        if (!(next >= 0 && next <= total && total <= 192)) return;
        if ((length == 0) != (total == 0)) {
            Minecraft.getInstance().getSoundManager().play(SimpleSoundInstance.forUI(
                total > 0 ? SoundEvents.WARDEN_SONIC_BOOM : SoundEvents.AMETHYST_BLOCK_RESONATE,
                total > 0 ? .68f : 1.1f, .68f));
        }
        last = tick;
        length = total;
        distance = next;
    }

    static void draw(GuiGraphicsExtractor g, long tick) {
        if (length == 0 || tick - last > 12) return;
        int width = g.guiWidth(), height = g.guiHeight(), x = width/2, y = height/2;
        g.fill(0,0,width,height,0xf5091220);
        // Eight broken rings expand from the vanishing point. Draw on a
        // two-pixel grid so the edges stay crisp even at low GUI scales.
        for (int ring=0; ring<8; ring++) {
            double layer = (ring + distance*.22) % 8 / 8.;
            double r = 10 + height * .72 * layer * layer;
            int size = 1 + (int)(layer * 4);
            for (int i=0; i<64; i++) {
                if ((i + ring*3) % 8 == 0) continue;
                double a = i*TAU/64 + distance*.015 + ring*.07;
                int dx = 2*(int)Math.round(Math.cos(a)*r*.68);
                int dy = 2*(int)Math.round(Math.sin(a)*r*.5);
                int shade = (i%8 == 1) ? 5 : Math.min(4, (int)((1-layer)*5));
                g.fill(x+dx-size,y+dy-size,x+dx+size,y+dy+size,SHADES[shade]);
            }
        }
        for (int i=0;i<36;i++) {
            double a = i * 2.39996;
            double t = (i*.618 + distance*.027) % 1;
            double radius = 7 + t*t*width*.65;
            int px=x+(int)(Math.cos(a)*radius), py=y+(int)(Math.sin(a)*radius);
            g.fill(px,py,px+2,py+2,0xfff6d179);
        }
        int bar = y+height/4;
        g.fill(x-63,bar-16,x+63,bar+9,0xe70a1824);
        g.centeredText(Minecraft.getInstance().font,"Titanfall  ·  "+(int)Math.ceil(length-distance)+" m",x,bar-12,0xffe3ffed);
        g.fill(x-55,bar,x+55,bar+3,0xff254354);
        g.fill(x-55,bar,x-55+(int)(110*distance/length),bar+3,0xff6cf3bf);
    }
}
