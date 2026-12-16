package steel.heritage;

import com.mojang.blaze3d.vertex.PoseStack;
import net.minecraft.client.renderer.SubmitNodeCollector.CustomGeometryRenderer;

public interface RiftState {
    void addDarkCore(PoseStack pose, CustomGeometryRenderer geometry);
    void addSky(PoseStack pose, CustomGeometryRenderer geometry);
    void addRift(PoseStack pose, CustomGeometryRenderer geometry);
}
