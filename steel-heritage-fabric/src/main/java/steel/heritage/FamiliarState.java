package steel.heritage;

import com.mojang.blaze3d.vertex.PoseStack;
import com.mojang.math.Axis;
import net.minecraft.client.Minecraft;
import net.minecraft.client.renderer.SubmitNodeCollector;
import net.minecraft.client.renderer.entity.state.BeeRenderState;
import net.minecraft.client.renderer.item.ItemStackRenderState;
import net.minecraft.client.renderer.texture.OverlayTexture;
import net.minecraft.resources.Identifier;
import net.minecraft.util.Util;
import net.minecraft.world.entity.ai.attributes.Attributes;
import net.minecraft.world.entity.animal.bee.Bee;
import net.minecraft.world.item.ItemDisplayContext;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.Items;
import steel.heritage.mixin.WandLayers;

/** Extract the worn crystal's joint models at the scale of the tracked living body. */
public final class FamiliarState extends BeeRenderState {
    private static final FamiliarMotion[] FORMS=FamiliarMotion.values();
    private static final Identifier[] MARKS=new Identifier[FORMS.length];
    private static final Identifier[][] JOINTS=new Identifier[FORMS.length][];
    static {
        for(var form:FORMS){
            int i=form.ordinal();
            MARKS[i]=Identifier.parse("steel:ancestry_familiar/"+form.id);
            JOINTS[i]=new Identifier[form.parts()];
            for(int part=0;part<form.parts();part++)
                JOINTS[i][part]=Identifier.parse("steel_heritage:familiar/"+form.id+"_"+part);
        }
    }

    private ItemStackRenderState rig;
    private float yaw;
    private boolean walking;

    public void extract(Bee bee,float partialTick){
        if(rig!=null)rig.clear();
        if(!bee.isNoAi() || !bee.isSilent())return;
        var scale=bee.getAttribute(Attributes.SCALE);
        if(scale==null)return;
        for(var form:FORMS){
            if(scale.getModifier(MARKS[form.ordinal()])==null)continue;
            if(rig==null)rig=new ItemStackRenderState();
            yaw=bee.getYRot(partialTick);
            walking=form==FamiliarMotion.Earth;
            var mc=Minecraft.getInstance();
            var layers=(WandLayers)rig;
            long ms=Util.getMillis();
            var stack=new ItemStack(Items.STICK);
            for(int part=0;part<form.parts();part++){
                int first=layers.ancestryLayerCount();
                mc.getModelManager().getItemModel(JOINTS[form.ordinal()][part])
                    .update(rig,stack,mc.getItemModelResolver(),ItemDisplayContext.NONE,mc.level,null,bee.getId());
                // Baked parts have 64 voxels per block, with a shared 48-voxel stage.
                var pose=form.summonedPose(part,ms,walkAnimationPos,walkAnimationSpeed).scale(64).translate(-.5f,-.5f,-.5f);
                for(int i=first;i<layers.ancestryLayerCount();i++){
                    var joint=layers.ancestryLayers()[i];
                    joint.setLocalTransform(pose);
                    GemLight.familiar(joint);
                }
                GemLight.accents(rig,stack,ItemDisplayContext.NONE,form,part,ms,pose);
            }
            return;
        }
    }

    public boolean submitFamiliar(PoseStack pose,SubmitNodeCollector collector){
        if(rig==null || rig.isEmpty())return false;
        pose.pushPose();
        // The golem has 63 voxel rows. Align the planted foot with the collision box.
        float unit=Math.min(boundingBoxWidth,boundingBoxHeight)/(walking?63f*FamiliarMotion.Earth.scale:48f);
        pose.translate(0,walking?31.5f*FamiliarMotion.Earth.scale*unit:boundingBoxHeight*.5f,0);
        pose.rotateDegrees(Axis.YP,-yaw);
        pose.scale(unit,unit,unit);
        rig.submit(pose,collector,lightCoords,OverlayTexture.NO_OVERLAY,outlineColor);
        pose.popPose();
        return true;
    }
}
