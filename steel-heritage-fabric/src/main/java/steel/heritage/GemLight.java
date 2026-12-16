package steel.heritage;

import java.util.Map;
import java.util.WeakHashMap;
import net.minecraft.client.renderer.item.ItemStackRenderState.LayerRenderState;
import net.minecraft.client.renderer.rendertype.RenderTypes;
import net.minecraft.client.resources.model.geometry.BakedQuad;
import net.minecraft.client.resources.model.geometry.ItemQuads;
import steel.heritage.mixin.GemLayer;

/** Keep the gem's solid facets depth-tested and lit normally. Only the
 * engraved lines and corona use the unlit, translucent eyes render pass. */
public final class GemLight {
    private GemLight(){}
    private static final Map<ItemQuads,ItemQuads> LIT=new WeakHashMap<>();

    // Tiny voxel faces turn into alternating black and white stripes under
    // cardinal item lighting. Retain the baked facets and light each joint uniformly.
    private static final Map<ItemQuads,ItemQuads> COMPANIONS=new WeakHashMap<>();
    public static void familiar(LayerRenderState layer){
        var source=((GemLayer)(Object)layer).ancestryGemQuads();
        layer.setQuads(COMPANIONS.computeIfAbsent(source,mesh->ItemQuads.split(
            mesh.all().stream().map(q->new BakedQuad(q.position0(),q.position1(),q.position2(),q.position3(),
                q.packedUV0(),q.packedUV1(),q.packedUV2(),q.packedUV3(),
                net.minecraft.core.Direction.UP,q.materialInfo())).toList())));
    }

    private static final net.minecraft.resources.Identifier HALO=net.minecraft.resources.Identifier.parse("steel_heritage:gem_cut/halo");
    private static final net.minecraft.resources.Identifier STAR=net.minecraft.resources.Identifier.parse("steel_heritage:gem_cut/star");

    public static void accents(net.minecraft.client.renderer.item.ItemStackRenderState state,
            net.minecraft.world.item.ItemStack stack,net.minecraft.world.item.ItemDisplayContext context,
            FamiliarMotion form,int part,long ms,org.joml.Matrix4f pose){
        for(var a:form.accents()){
            if(a.part()!=part)continue;
            var mc=net.minecraft.client.Minecraft.getInstance();
            var layers=(steel.heritage.mixin.WandLayers)state;
            for(int pass=0;pass<2;pass++){
                int first=layers.ancestryLayerCount();
                mc.getModelManager().getItemModel(pass==0?HALO:STAR)
                    .update(state,stack,mc.getItemModelResolver(),context,mc.level,null,0);
                float size=16*(pass==0?a.halo(ms):a.star(ms));
                int tint=pass==0?(a.alpha(ms)<<24)|a.rgb():0xff000000|ElementFusion.mix(a.rgb(),0xffffff,.62);
                // Convert the shared 64-voxel joint transform back to voxel units.
                var light=new org.joml.Matrix4f(pose).translate(.5f,.5f,.5f).scale(1/64f)
                    .translate(a.x(),a.y(),a.z()+.63f+pass*.04f).scale(size,size,1).translate(-.5f,-.5f,-.5f);
                for(int i=first;i<layers.ancestryLayerCount();i++){
                    var layer=layers.ancestryLayers()[i];
                    layer.setLocalTransform(light);
                    illuminate(layer,tint);
                }
            }
        }
    }

    private static final Map<ItemQuads,ItemQuads> TIPS=new WeakHashMap<>();
    public static void replaceBody(LayerRenderState layer,boolean keepTip){
        var source=((GemLayer)(Object)layer).ancestryGemQuads();
        layer.setQuads(keepTip?TIPS.computeIfAbsent(source,mesh->ItemQuads.split(
            mesh.all().stream().filter(q->q.materialInfo().tintIndex()<0).toList())):
            ItemQuads.split(java.util.List.of()));
    }

    public static void illuminate(LayerRenderState layer,int tint){
        var source=((GemLayer)(Object)layer).ancestryGemQuads();
        layer.setQuads(LIT.computeIfAbsent(source,q->ItemQuads.split(
            q.all().stream().map(GemLight::emissive).toList())));
        var colors=layer.tintLayers();
        while(colors.size()<2)colors.add(-1);
        colors.set(1,tint);
    }

    private static BakedQuad emissive(BakedQuad q){
        var m=q.materialInfo();
        if(m.tintIndex()!=1)return q;
        var light=RenderTypes.eyes(m.sprite().atlasLocation());
        var lit=new BakedQuad.MaterialInfo(m.sprite(),m.layer(),light,light,light,1,null,15);
        return new BakedQuad(q.position0(),q.position1(),q.position2(),q.position3(),
            q.packedUV0(),q.packedUV1(),q.packedUV2(),q.packedUV3(),q.direction(),lit);
    }
}
