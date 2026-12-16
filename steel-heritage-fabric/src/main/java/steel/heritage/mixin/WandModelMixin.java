package steel.heritage.mixin;

import net.minecraft.client.renderer.item.ItemModelResolver;
import net.minecraft.client.Minecraft;
import net.minecraft.client.multiplayer.ClientLevel;
import net.minecraft.resources.Identifier;
import net.minecraft.client.renderer.item.ItemStackRenderState;
import net.minecraft.core.component.DataComponents;
import net.minecraft.util.Util;
import net.minecraft.world.entity.ItemOwner;
import net.minecraft.world.item.ItemDisplayContext;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.level.Level;
import org.joml.Matrix4f;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;
import steel.heritage.WandMotion;
import steel.heritage.GemLight;
import steel.heritage.FamiliarMotion;
import steel.heritage.GemFinish;
import steel.heritage.WandSocket;
import steel.heritage.SocketFlare;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.ModifyVariable;
import steel.heritage.WandAppearance;

@Mixin(ItemModelResolver.class)
abstract class WandModelMixin {
    @ModifyVariable(method="appendItemLayers",at=@At("HEAD"),argsOnly=true,ordinal=0)
    private ItemStack ancestryWandModel(ItemStack stack){
        return WandAppearance.forRendering(steel.heritage.RarityFx.model(stack));
    }

    @Inject(method="appendItemLayers",at=@At("RETURN"))
    private void ancestryWandMotion(ItemStackRenderState state, ItemStack stack, ItemDisplayContext context,
                                    Level level, ItemOwner owner, int seed, CallbackInfo ci){
        var model=stack.get(DataComponents.ITEM_MODEL);
        if(model==null || !model.getNamespace().equals("steel_heritage") || !model.getPath().startsWith("wand/"))return;
        boolean held=context.firstPerson() || context==ItemDisplayContext.THIRD_PERSON_LEFT_HAND
                || context==ItemDisplayContext.THIRD_PERSON_RIGHT_HAND;
        if(!held && !model.getPath().endsWith("_unique"))return;
        var layers=(WandLayers)state;
        long ms=Util.getMillis();
        var look=WandAppearance.read(stack);
        if(look==null)return;
        var models=Minecraft.getInstance().getModelManager();
        var kind=GemFinish.familiar(look.finishes());
        if(layers.ancestryLayerCount()!=(kind==null?2:1))return;
        if(kind!=null){
            boolean pair=GemFinish.paired(look.finishes());
            for(int n=0;n<(pair?2:1);n++){
              var mount=FamiliarMotion.mount(n,pair,ms);
              if(pair)kind=look.finishes().get(n).rig();
              for(int part=0;part<kind.parts();part++){
                int start=layers.ancestryLayerCount();
                models.getItemModel(Identifier.parse("steel_heritage:familiar/"+kind.id+"_"+part))
                    .update(state,stack,(ItemModelResolver)(Object)this,context,
                        level instanceof ClientLevel client?client:null,owner,seed);
                // Each model spans 64 voxels per block. Pose about the crystal, independently of its spin.
                var pose=new Matrix4f().translation(.5f+mount.x()/16,mount.y()/16,.5f+mount.z()/16)
                    .scale(mount.span()/(48*16)).mul(kind.pose(part,ms))
                    .scale(64).translate(-.5f,-.5f,-.5f);
                for(int i=start;i<layers.ancestryLayerCount();i++){
                    var joint=layers.ancestryLayers()[i];
                    joint.setLocalTransform(pose);
                    GemLight.familiar(joint);
                }
                GemLight.accents(state,stack,context,kind,part,ms,pose);
              }
            }
        }else{
            var gem=layers.ancestryLayers()[1];
            var turn=new Matrix4f().translation(.5f,0,.5f).rotateY(WandMotion.angle(ms)).translate(-.5f,0,-.5f);
            gem.setLocalTransform(turn);
            var star=GemFinish.divine(look.finishes());
            if(star!=null)GemLight.illuminate(gem,star.fire(ms));
            else if(look.finishes().stream().anyMatch(GemFinish::replacesBody))
                GemLight.replaceBody(gem,!look.finishes().getFirst().splitStar());
            int stars=GemFinish.starCount(look.finishes());
            for(var cut:look.finishes()){
                int start=layers.ancestryLayerCount();
                if(star==null)models.getItemModel(cut.model(stars)).update(state,stack,(ItemModelResolver)(Object)this,context,
                    level instanceof ClientLevel client?client:null,owner,seed);
                for(int i=start;i<layers.ancestryLayerCount();i++){
                    var layer=layers.ancestryLayers()[i];
                    // Seat the smaller cut under the complete Divine rays.
                    layer.setLocalTransform(stars==1 && !cut.splitStar()
                        ?new Matrix4f(turn).scaleAround(1.055f/1.312f,1-.58f/(cut.index()==0?2.58f:2.4f),1.055f/1.312f,.5f,(cut.index()==0?18.38f:13.4f)/16,.5f)
                        :turn);
                    if(cut.luminous())GemLight.illuminate(layer,cut.fire(ms));
                }
                cut.lights(ms,light->{
                    int first=layers.ancestryLayerCount();
                    models.getItemModel(Identifier.parse("steel_heritage:gem_cut/"+light.sprite())).update(state,stack,
                        (ItemModelResolver)(Object)this,context,level instanceof ClientLevel client?client:null,owner,seed);
                    var pose=new Matrix4f().translation(.5f+light.x()/16,light.y()/16,.5f+light.z()/16)
                        .rotateZ(light.rotation()).scale(light.width(),light.height(),1).translate(-.5f,-.5f,-.5f);
                    for(int i=first;i<layers.ancestryLayerCount();i++){
                        var layer=layers.ancestryLayers()[i];
                        layer.setLocalTransform(pose);
                        GemLight.illuminate(layer,light.argb());
                    }
                });
            }
        }
        if(!held)return;
        for(var slot:look.slots()){
            var p=slot.pose(ms);
            if(slot.pinned()){
                int first=layers.ancestryLayerCount();
                models.getItemModel(Identifier.parse("steel_heritage:wand_socket/rail")).update(
                    state,stack,(ItemModelResolver)(Object)this,context,
                    level instanceof ClientLevel client?client:null,owner,seed);
                var rail=new Matrix4f().translation(.5f,(float)p.y()/16,.5f)
                    .rotateY((float)p.yaw()).translate(0,0,.85f/16)
                    .scale(.34f,1,.32f).translate(-.5f,-.5f,-.5f);
                for(int i=first;i<layers.ancestryLayerCount();i++)layers.ancestryLayers()[i].setLocalTransform(rail);
            }
            int start=layers.ancestryLayerCount();
            var id=Identifier.parse("steel_heritage:wand_socket/"+slot.socket().id()+(slot.vanilla()?"_item":""));
            models.getItemModel(id).update(state,stack,(ItemModelResolver)(Object)this,context,
                level instanceof ClientLevel client?client:null,owner,seed);
            int frame=SocketFlare.frame(slot,ms,-1);
            if(frame>=0){
                var flare=Identifier.parse("steel_heritage:wand_flare/"+slot.socket().id()+"_"+frame);
                models.getItemModel(flare).update(state,stack,(ItemModelResolver)(Object)this,context,
                    level instanceof ClientLevel client?client:null,owner,seed);
            }
            var pose=new Matrix4f().translation(.5f+(float)p.x()/16,(float)p.y()/16,.5f+(float)p.z()/16)
                .rotateY((float)p.yaw()).scale((float)p.size()).translate(-.5f,-.5f,-.5f);
            // Keep cast effects upright. The block and projectile use a 16-pixel model.
            for(int i=start;i<layers.ancestryLayerCount();i++){
                var transform=pose;
                if(i==start && (slot.vanilla() || slot.socket().physical() || slot.socket().charmTexture()!=null)){
                    transform=new Matrix4f(pose).translate(.5f,.5f,.5f).scale(1f/16);
                    if(slot.socket()==WandSocket.Echo)transform.rotateX((float)(Math.PI/2)).translate(0,.5f,0);
                    if(slot.socket()==WandSocket.Reach)transform.rotateZ((float)-WandSocket.ARROW_TILT);
                    transform.translate(-.5f,-.5f,-.5f);
                }else if(i>start && slot.onShaft()){
                    // Emit beyond the silhouette in two upright planes. A hidden
                    // charm still casts a visible halo without showing its icon.
                    float span=(float)(p.size()*slot.flareScale());
                    transform=new Matrix4f().translation(.5f+(float)p.x()/16,(float)p.y()/16,.5f+(float)p.z()/16)
                        .scale(span).translate(-.5f,-.5f,-.5f);
                }else if(i>start && slot.flareScale()!=1){
                    transform=new Matrix4f(pose).scaleAround((float)slot.flareScale(),.5f,.5f,.5f);
                }
                layers.ancestryLayers()[i].setLocalTransform(transform);
            }
        }
    }
}
