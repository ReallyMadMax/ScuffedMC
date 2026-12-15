package steel.heritage;

import com.mojang.blaze3d.vertex.PoseStack;
import net.minecraft.client.renderer.SubmitNodeCollector.CustomGeometryRenderer;

public interface RiftState {
    void addRift(PoseStack pose, CustomGeometryRenderer geometry);
}
