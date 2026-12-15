package steel.heritage;

import com.mojang.blaze3d.vertex.PoseStack;
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.Font;
import net.minecraft.client.renderer.SubmitNodeCollector;
import net.minecraft.client.renderer.entity.state.LivingEntityRenderState;
import net.minecraft.client.renderer.state.level.CameraRenderState;
import net.minecraft.network.chat.Component;
import net.minecraft.resources.Identifier;
import net.minecraft.util.LightCoordsUtil;
import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.entity.Mob;
import net.minecraft.world.entity.ai.attributes.Attributes;

/** Snapshot shared by ordinary mob models and the custom Unique rigs. */
public record FamiliarBar(float fraction, Component label, boolean hurt) {
    public interface Carrier {
        void ancestrySetBar(FamiliarBar bar);
        FamiliarBar ancestryBar();
    }

    private static final Identifier MARK=Identifier.parse("steel:ancestry_familiar_health");
    private static final float RANGE=32;
    private static final int LIGHT=LightCoordsUtil.FULL_BRIGHT;

    public static FamiliarBar read(LivingEntity entity,LivingEntityRenderState state){
        if(!(entity instanceof Mob mob) || !mob.isNoAi() || !entity.isAlive()
                || state.isInvisible || state.distanceToCameraSq>RANGE*RANGE
                || Minecraft.getInstance().gameRenderer.gameRenderState().guiRenderState.isHudHidden)return null;
        var attribute=mob.getAttribute(Attributes.MAX_HEALTH);
        if(attribute==null || attribute.getModifier(MARK)==null)return null;
        float max=mob.getMaxHealth();
        float hp=Math.clamp(mob.getHealth(),0f,max);
        if(hp<=0)return null;
        String text=(int)Math.ceil(hp)+" / "+Math.round(max)+" HP";
        return new FamiliarBar(hp/max,Component.literal(text),mob.hurtTime>6);
    }

    public void submit(LivingEntityRenderState state,PoseStack pose,SubmitNodeCollector collector,CameraRenderState camera){
        float scale=Math.clamp((float)Math.sqrt(state.distanceToCameraSq)*.0026f,.019f,.038f);
        pose.pushPose();
        pose.translate(0,state.boundingBoxHeight+.23f,0);
        pose.rotate(camera.orientation);
        pose.scale(scale,-scale,scale);
        int tint=hurt?0xffffede0:fraction>.5f?0xff4fe4b0:fraction>.25f?0xffffbd56:0xffff625e;
        // Draw depth-tested layers so a hidden companion never reveals its position.
        rect(collector,pose,-31,-17,31,1,0xe30b101c);
        pose.translate(0,0,.04f);
        float edge=-29+58*fraction;
        rect(collector,pose,-29,-5,edge,-1,tint);
        if(edge<29)rect(collector,pose,edge,-5,29,-1,0xff3c414e);
        float left=-Minecraft.getInstance().font.width(label)*.5f;
        collector.submitText(pose,left,-15,label.getVisualOrderText(),false,Font.DisplayMode.NORMAL,
            LIGHT,0xffffffff,0,0);
        pose.popPose();
    }

    private static void rect(SubmitNodeCollector collector,PoseStack pose,float x0,float y0,float x1,float y1,int color){
        collector.submitTextBackground(pose,x0,y0,x1,y1,color,Font.DisplayMode.NORMAL,LIGHT);
    }
}
