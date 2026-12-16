package steel.heritage.mixin;

import com.mojang.blaze3d.vertex.PoseStack;
import java.util.ArrayList;
import net.minecraft.client.renderer.SubmitNodeCollector;
import net.minecraft.client.renderer.SubmitNodeCollector.CustomGeometryRenderer;
import net.minecraft.client.renderer.rendertype.RenderTypes;
import net.minecraft.client.renderer.state.level.CameraRenderState;
import net.minecraft.client.renderer.state.level.QuadParticleRenderState;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.Unique;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;
import net.minecraft.resources.Identifier;
import steel.heritage.RiftState;

// Keep the portal pass on the exact same frame and transform as its particle rim.
@Mixin(QuadParticleRenderState.class)
abstract class RiftStateMixin implements RiftState {
    @Unique private final ArrayList<PoseStack> ancestryPoses=new ArrayList<>();
    @Unique private final ArrayList<CustomGeometryRenderer> ancestryPortals=new ArrayList<>();

    // Opaque geometry writes depth before the translucent helix particles.
    @Unique private static final Identifier DARK_CORE_TEXTURE=Identifier.fromNamespaceAndPath("steel_heritage","textures/particle/glint.png");
    @Unique private final java.util.BitSet ancestryDark=new java.util.BitSet();

    @Unique private static final Identifier SKY_TEXTURE=Identifier.fromNamespaceAndPath("steel_heritage","textures/particle/rift_sky.png");
    @Unique private final java.util.BitSet ancestrySky=new java.util.BitSet();

    public void addSky(PoseStack pose,CustomGeometryRenderer geometry){
        ancestrySky.set(ancestryPortals.size());
        addRift(pose,geometry);
    }

    public void addDarkCore(PoseStack pose,CustomGeometryRenderer geometry){
        ancestryDark.set(ancestryPortals.size());
        addRift(pose,geometry);
    }

    public void addRift(PoseStack pose,CustomGeometryRenderer geometry){
        ancestryPoses.add(pose);
        ancestryPortals.add(geometry);
    }

    @Inject(method="clear",at=@At("HEAD"))
    private void ancestryReset(CallbackInfo ci){
        ancestrySky.clear();
        ancestryDark.clear();
        ancestryPoses.clear();
        ancestryPortals.clear();
    }

    @Inject(method="submit",at=@At("HEAD"))
    private void ancestrySubmit(SubmitNodeCollector collector,CameraRenderState camera,CallbackInfo ci){
        for(int i=0;i<ancestryPortals.size();i++)
            collector.submitCustomGeometry(ancestryPoses.get(i),ancestrySky.get(i)?RenderTypes.entitySolid(SKY_TEXTURE):
                    ancestryDark.get(i)?RenderTypes.entitySolid(DARK_CORE_TEXTURE):RenderTypes.endPortal(),ancestryPortals.get(i));
    }
}
