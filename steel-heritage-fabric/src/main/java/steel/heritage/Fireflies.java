package steel.heritage;

import java.util.HashMap;
import java.util.Map;
import java.util.IdentityHashMap;
import net.minecraft.client.Minecraft;
import net.minecraft.client.multiplayer.ClientLevel;
import net.minecraft.core.BlockPos;
import net.minecraft.world.level.LightLayer;
import net.minecraft.world.level.lighting.LayerLightEventListener;

/** Client-only block light. Each impact expires independently, including overlapping casts. */
public final class Fireflies {
    private record Lamp(BlockPos pos, long until) {}
    private static final Map<Integer, Lamp> lamps = new HashMap<>();
    private record Impact(BlockPos pos,long start,int duration,int brightness) {}
    private static final Map<WandVolume, Impact> impacts = new IdentityHashMap<>();
    private static long now;
    private static volatile LayerLightEventListener engine;

    public static int emission(Object source, long pos) {
        if (source != engine) return 0;
        for (Lamp lamp : lamps.values()) if (lamp.pos.asLong() == pos) return 15;
        int brightest = 0;
        for (Impact impact : impacts.values()) {
            if (impact.pos.asLong() == pos) brightest = Math.max(brightest, impact.brightness);
        }
        return brightest;
    }

    // Vanilla block light loses one level per step. Ramping the source moves
    // its boundary through open space and preserves shadows behind walls.
    static int brightness(long age, int duration) {
        return (int)Math.round(15 * DarkFields.extent(age, duration));
    }

    static void illuminate(ClientLevel level, WandVolume volume, BlockPos pos, int duration) {
        if (!level.hasChunkAt(pos)) return;
        tick(level, now);
        impacts.put(volume, new Impact(pos, now, duration, brightness(0, duration)));
        level.getChunkSource().getLightEngine().checkBlock(pos);
    }

    static void receive(String[] parts, long tick) {
        ClientLevel level = Minecraft.getInstance().level;
        if (level == null) return;
        tick(level, tick);
        int owner = Integer.parseInt(parts[1]);
        var pos = new BlockPos(Integer.parseInt(parts[2]), Integer.parseInt(parts[3]), Integer.parseInt(parts[4]));
        int ttl = Integer.parseInt(parts[5]);
        Lamp old = lamps.remove(owner);
        var lighting = level.getChunkSource().getLightEngine();
        if (old != null && (ttl <= 0 || !old.pos.equals(pos))) lighting.checkBlock(old.pos);
        if (ttl > 0) {
            lamps.put(owner, new Lamp(pos, tick + ttl));
            lighting.checkBlock(pos);
        }
    }

    static void tick(ClientLevel level, long tick) {
        now = tick;
        var current = level == null ? null : level.getChunkSource().getLightEngine().getLayerListener(LightLayer.BLOCK);
        if (current != engine) {
            lamps.clear();
            impacts.clear();
            engine = current;
        }
        if (level == null) return;
        var iterator = impacts.entrySet().iterator();
        while (iterator.hasNext()) {
            var entry = iterator.next();
            Impact impact = entry.getValue();
            var owner=entry.getKey();
            long age=tick-impact.start;
            int light = !owner.isAlive()?0:owner.lingering()?(int)Math.round(15*owner.fieldLight(age)):brightness(age,impact.duration);
            if (light == impact.brightness) continue;
            if (light == 0) iterator.remove();
            else entry.setValue(new Impact(impact.pos, impact.start, impact.duration, light));
            level.getChunkSource().getLightEngine().checkBlock(impact.pos);
        }
        if (lamps.isEmpty()) return;
        lamps.values().removeIf(lamp -> {
            if (lamp.until > tick) return false;
            level.getChunkSource().getLightEngine().checkBlock(lamp.pos);
            return true;
        });
    }
}
