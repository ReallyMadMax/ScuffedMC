package steel.heritage;

import com.mojang.blaze3d.platform.InputConstants;
import java.util.LinkedHashMap;
import java.util.Map;
import net.fabricmc.fabric.api.client.event.lifecycle.v1.ClientTickEvents;
import net.fabricmc.fabric.api.client.keymapping.v1.KeyMappingHelper;
import net.fabricmc.fabric.api.client.networking.v1.ClientPlayNetworking;
import net.fabricmc.fabric.api.client.rendering.v1.hud.HudElementRegistry;
import net.minecraft.client.KeyMapping;
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.GuiGraphicsExtractor;
import net.minecraft.client.renderer.RenderPipelines;
import net.minecraft.resources.Identifier;

final class Powers {
    private static final Map<Integer, Timer> timers = new LinkedHashMap<>();
    private static Catalog.Entry job;
    static boolean hasCharacter() { return job != null; }
    static boolean glossaryEquipped() { return selected != null && selectedTree == 3 && selected.id() == 2; }
    static boolean footworkArmed() { return job != null && job.name().equals("Fighter") && timers.containsKey(3); }
    private static ClassTree.Talent selected;
    private static KeyMapping tree, cast, wand;
    private static long tick, frozenUntil;
    private static long previewUntil, surgeUntil;
    private static int multiplier, script, runeSlot;
    private static String runes="";
    static boolean flooding() { return multiplier==3 && previewUntil>tick && surgeUntil>tick; }
    private static final int[] enabled = new int[4];
    private static int selectedTree;
    static String treeName(int page) {
        return switch(page) {
            case 1 -> "Mining";
            case 2 -> "Survival";
            case 3 -> "Enchanting";
            default -> job.name();
        };
    }
    static int currentPage() {return selectedTree;}
    private static int slot() {return selectedTree*32+selected.id();}
    private record Timer(long end, int duration) {}

    static void init() {
        tree = KeyMappingHelper.registerKeyMapping(new KeyMapping("key.ancestry.tree", InputConstants.KEY_J, KeyMapping.Category.GAMEPLAY));
        cast = KeyMappingHelper.registerKeyMapping(new KeyMapping("key.ancestry.cast", InputConstants.KEY_Y, KeyMapping.Category.GAMEPLAY));
        wand = KeyMappingHelper.registerKeyMapping(new KeyMapping("key.ancestry.wand", InputConstants.KEY_V, KeyMapping.Category.GAMEPLAY));
        ClientTickEvents.END_CLIENT_TICK.register(Powers::update);
        HudElementRegistry.addLast(Identifier.parse("steel_heritage:skills"), (g, delta) -> render(g));
    }

    static boolean available(int page, ClassTree.Talent n) { return (enabled[page] & (1 << n.id())) != 0; }
    static void equip(int page, ClassTree.Talent n) { selectedTree=page; selected = n; }

    private static int eye;
    private static float eyeYaw, eyePitch;

    private static boolean holdingWandUse;
    private static long nextPulse;
    private static void startWand(){
        ClientPlayNetworking.send(new HeritageClient.Message("wand"));
        nextPulse=tick+4;
    }
    static void useWand() {
        if (!holdingWandUse) {
            startWand();
            // Right-click arrives before END_CLIENT_TICK increments our clock.
            nextPulse++;
        }
        holdingWandUse=true;
    }

    static void clear() {
        holdingWandUse=false;
        nextPulse=0;
        ManaHud.clear();
        eye = 0;
        selectedTree = 0;
        java.util.Arrays.fill(enabled,0);
        job = null;
        selected = null;
        timers.clear();
        frozenUntil=0;
        previewUntil=surgeUntil=0;
        multiplier=script=0;
        runes="";
        PowerEffects.clear();
        WandVolume.clear();
        OreSight.clear();
        TitanPassage.clear();
    }

    static boolean receive(String[] parts) {
        if (parts[0].equals("wand")) { WandEffects.receive(parts); return true; }
        if (parts.length == 6 && parts[0].equals("powers")) {
            int index = Catalog.index(Catalog.CLASSES, parts[1]);
            if (index >= 0) {
                clear();
                try { for (int i=0;i<4;i++) enabled[i]=Integer.parseUnsignedInt(parts[2+i]); }
                catch (NumberFormatException malformed) { return true; }
                job = Catalog.CLASSES[index];
                selected = ClassTree.forJob(job.name()).node(23);
            }
            return true;
        }
        try {
            if (parts.length==6 && parts[0].equals("mana")) {
                ManaHud.sync(parts);
                return true;
            }
            if (parts.length==6 && parts[0].equals("firefly")) {
                Fireflies.receive(parts, tick);
                return true;
            }
            if (parts.length==3 && parts[0].equals("phase")) {
                TitanPassage.receive(parts,tick);
                return true;
            }
            if(parts.length>=3 && parts[0].equals("band")){
                PowerEffects.band(parts);
                return true;
            }
            if (parts.length == 2 && parts[0].equals("eye")) {
                eye = Integer.parseInt(parts[1]);
                Minecraft.getInstance().getSoundManager().play(
                    net.minecraft.client.resources.sounds.SimpleSoundInstance.forUI(
                        net.minecraft.sounds.SoundEvents.AMETHYST_BLOCK_CHIME, eye == 0 ? .85f : 1.5f, .6f));
                eyeYaw = Float.NaN;
                return true;
            }
            if (parts.length==3 && parts[0].equals("guard")) {
                PowerEffects.guard(parts);
                return true;
            }
            if(parts.length==8 && parts[0].equals("camp")){PowerEffects.camp(parts);return true;}
            if(parts.length==8 && parts[0].equals("work")){PowerEffects.work(parts);return true;}
            if(parts.length==5 && parts[0].equals("light")){
                PowerEffects.radiance(parts);
                return true;
            }
            if (parts.length==4 && parts[0].equals("silence")) {
                PowerEffects.silence(parts);
                return true;
            }
            if (parts.length==2 && parts[0].equals("danger")) {
                PowerEffects.danger(parts[1]);
                return true;
            }
            if (parts.length==5 && parts[0].equals("shape")) {
                PowerEffects.shape(parts);
                return true;
            }
            if (parts.length==2 && parts[0].equals("sleeping")) {
                PowerEffects.lullaby(parts);
                return true;
            }
            if (parts.length==4 && parts[0].equals("bass")) {
                PowerEffects.bass(parts);
                return true;
            }
            if (parts.length==7 && parts[0].equals("refrain")) {
                PowerEffects.refrain(parts);
                return true;
            }
            if (parts.length==5 && parts[0].equals("tune")) {
                PowerEffects.tune(parts);
                return true;
            }
            if (parts.length==4 && parts[0].equals("smoke")) {
                PowerEffects.smoke(parts);
                return true;
            }
            if (parts.length==8 && parts[0].equals("venom")) {
                PowerEffects.venom(parts);
                return true;
            }
            if (parts.length==5 && parts[0].equals("hail")) {
                PowerEffects.hail(parts);
                return true;
            }
            if (parts.length==9 && parts[0].equals("frost")) {
                PowerEffects.frost(parts);
                return true;
            }
            if ((parts.length == 9 && parts[0].equals("ember"))
                    || (parts.length == 3 && parts[0].equals("wick"))
                    || (parts.length >= 3 && parts.length <= 9 && parts[0].equals("firelinks"))) {
                PowerEffects.ember(parts);
                return true;
            }
            if (parts.length == 7 && parts[0].equals("horizon")) {
                PowerEffects.horizon(parts);
                return true;
            }
            if (parts.length == 9 && parts[0].equals("ricochet")) {
                PowerEffects.ricochet(parts);
                return true;
            }
            if (parts.length == 4 && (parts[0].equals("tether") || parts[0].equals("hearts"))) {
                PowerEffects.tether(parts);
                return true;
            }
            if (parts.length >= 6 && parts[0].equals("recall")) {
                PowerEffects.recall(parts);
                return true;
            }
            if(parts.length==7 && parts[0].equals("engine")){
                PowerEffects.engine(parts);
                return true;
            }
            if(parts.length==4 && (parts[0].equals("gate") || parts[0].equals("arrival"))){
                PowerEffects.gate(parts);
                return true;
            }
            if(parts.length>=2 && (parts[0].equals("fuses") || parts[0].equals("nova"))){
                PowerEffects.solar(parts);
                return true;
            }
            if((parts.length>=5 && parts[0].equals("clouds")) || (parts.length>=2 && parts[0].equals("garden")) || (parts.length==3 && parts[0].equals("extend"))){
                PowerEffects.shadows(parts);
                return true;
            }
            if(parts.length>=4 && (parts[0].equals("chain") || parts[0].equals("rays") || parts[0].equals("shadows"))){
                PowerEffects.targets(parts);
                return true;
            }
            if(parts.length>=12 && parts[0].equals("volley")){
                PowerEffects.volley(parts);
                return true;
            }
            if(parts.length>1 && parts[0].equals("starfall")){
                PowerEffects.starfall(parts);
                return true;
            }
            if(parts.length==8 && parts[0].equals("impact")){
                PowerEffects.impact(parts);
                return true;
            }
            if(parts.length==2 && parts[0].equals("stomp")){
                int duration=Math.clamp(Integer.parseInt(parts[1]),1,40);
                timers.put(-1,new Timer(tick+duration,duration));
                return true;
            }
            if (parts.length==2 && parts[0].equals("hold")) {
                frozenUntil=tick+Math.clamp(Integer.parseInt(parts[1]),0,20);
                return true;
            }
            if (parts[0].equals("journal") && parts.length>1) {
                var player=Minecraft.getInstance().player;
                if (player!=null) player.sendSystemMessage(net.minecraft.network.chat.Component.literal(String.join(" ",parts).substring(8)));
                return true;
            }
            if (parts[0].equals("info") && parts.length>1) {
                Minecraft.getInstance().gui.hud.setOverlayMessage(net.minecraft.network.chat.Component.literal(String.join(" ",parts).substring(5)), false);
                return true;
            }
            if (parts[0].equals("sonar") && parts.length>=5) {
                CaveEcho.receive(parts);
                return true;
            }
            if(switch(parts[0]){case "song","lens","ore","pins","pin" -> true; default -> false;}){
                OreSight.receive(parts,tick);
                return true;
            }
            if (parts[0].equals("mark") && parts.length==4) {
                var level=Minecraft.getInstance().level;
                if (level!=null) for(int i=0;i<18;i++) level.addParticle(net.minecraft.core.particles.ParticleTypes.END_ROD,
                    Integer.parseInt(parts[1])+.5,Integer.parseInt(parts[2])+.5+i*.18,Integer.parseInt(parts[3])+.5,0,.01,0);
                return true;
            }
            if (parts.length>=5 && parts[0].equals("surge")) {
                multiplier=Integer.parseInt(parts[1]);
                surgeUntil=tick+Math.clamp(Integer.parseInt(parts[2]),0,1800);
                script=Integer.parseInt(parts[3]);
                runeSlot=Integer.parseInt(parts[4]);
                runes=String.join(" ",java.util.Arrays.copyOfRange(parts,5,parts.length));
                previewUntil=tick+30;
                return true;
            }
            if (parts.length == 3 && parts[0].equals("cool") && job != null) {
                int id = Integer.parseInt(parts[1]), duration = Integer.parseInt(parts[2]);
                if (duration == 0) timers.remove(id);
                if (duration > 0 && id>=0 && id<128 && ClassTree.forJob(treeName(id/32)).nodes().stream().anyMatch(n -> n.id() == id%32))
                    timers.put(id, new Timer(tick+duration, duration));
                return true;
            }
            if (parts.length==10 && parts[0].equals("sustain")) {
                SustainedCast.refresh(parts);
                return true;
            }
            if (parts.length == 4 && parts[0].equals("endfx")) {
                SustainedCast.end(parts[1],Integer.parseInt(parts[2]),Integer.parseInt(parts[3]));
                PowerEffects.end(parts);
                return true;
            }
            if (parts.length == 8 && parts[0].equals("fx")) {
                PowerEffects.add(parts);
                return true;
            }
        } catch (NumberFormatException malformed) {
            return true;
        }
        return false;
    }

    private static void update(Minecraft client) {
        if(client.player!=null)Staff.normalize(client.player.getInventory());
        tick++;
        if (tick<=frozenUntil) timers.replaceAll((slot,t) -> slot==26 ? t : new Timer(t.end+1,t.duration));
        timers.values().removeIf(t -> t.end <= tick);
        // Vanilla suppresses rotation updates while looking through another entity.
        var camera = client.getCameraEntity();
        var player = client.player;
        if (eye != 0 && player != null && camera != null && camera.getId() == eye) {
            if (eyeYaw != player.getYRot() || eyePitch != player.getXRot()) {
                eyeYaw = player.getYRot();
                eyePitch = player.getXRot();
                player.connection.send(new net.minecraft.network.protocol.game.ServerboundMovePlayerPacket.Rot(
                    eyeYaw, eyePitch, player.onGround(), player.horizontalCollision));
            }
            camera.setYRot(eyeYaw + 180);
            camera.setXRot(eyePitch);
        }
        if (!client.options.keyUse.isDown()) holdingWandUse=false;
        ManaHud.tick();
        Fireflies.tick(client.level, tick);
        DarkFields.tick(client.level, tick);
        PowerEffects.tick(client);
        OreSight.tick(client,tick);
        while (tree.consumeClick()) {
            if (job != null && client.player != null && client.gui.screen() == null)
                client.gui.setScreen(new SelectionScreen(job, selected));
        }
        while (wand.consumeClick()) {
            if (job != null && player != null && client.gui.screen() == null)
                startWand();
        }
        // Steel rechecks the selected binding and charges each held pulse.
        if(player!=null && client.gui.screen()==null && !player.isShiftKeyDown()
                && (wand.isDown() || holdingWandUse) && tick>=nextPulse){
            var held=WandAppearance.read(player.getMainHandItem());
            if(held!=null && held.slots().stream().anyMatch(slot->slot.socket()==WandSocket.Channel)){
                ClientPlayNetworking.send(new HeritageClient.Message("channel"));
                nextPulse=tick+4;
            }
        }
        while (cast.consumeClick()) {
            if (selected != null && client.player != null && client.gui.screen() == null && !timers.containsKey(slot()))
                ClientPlayNetworking.send(new HeritageClient.Message("cast " + slot()));
        }
    }

    private static void render(GuiGraphicsExtractor g) {
        Minecraft client = Minecraft.getInstance();
        if (selected == null || client.gui.screen() != null || client.gui.hud.isHidden()) return;
        TitanPassage.draw(g,tick);
        OreSight.draw(g,tick);
        var font = client.font;
        int x = g.guiWidth()-34, y = g.guiHeight()-38;
        String name = cast.getTranslatedKeyMessage().getString()+"  "+selected.title();
        String hint = tree.getTranslatedKeyMessage().getString()+"  Skills";
        int left = x-10-Math.max(font.width(name),font.width(hint));
        g.fill(left-2,y,x,y+28,0xc00c1124);
        g.text(font,name,left+3,y+4,selected.tint());
        g.text(font,hint,left+3,y+16,0xffd5dfef);
        drawIcon(g,selected,slot(),x,y);
        int count=0;
        for (int id : timers.keySet()) {
            if (id == slot()) continue;
            count++;
            int sx=x-31*((count-1)%5), sy=y-31*(1+(count-1)/5);
            var node=id==-1 ? ClassTree.forJob("Fighter").node(26) : ClassTree.forJob(treeName(id/32)).node(id%32);
            drawIcon(g,node,id,sx,sy);
            if(id==-1) {
                g.fill(sx+1,sy+16,sx+27,sy+27,0xec110e18);
                g.centeredText(font,"Stomp",sx+14,sy+17,0xffffce76);
            }
        }
        if (tick<previewUntil && (tick<surgeUntil || script!=0)) {
            String title = script==1 ? "Sharpness + Smite" : script==2 ? "Protection + Fire Protection" : "";
            if (tick<surgeUntil) {
                String boost=(multiplier==3?"Arcane Flood":"Overchannel")+" ×"+multiplier+"  "+((surgeUntil-tick+19)/20)+"s";
                title=title.isEmpty()?boost:boost+" · "+title;
            } else title="Worldscript · "+title;
            int width=Math.min(215,g.guiWidth()-16);
            title=font.plainSubstrByWidth(title,width);
            String detail=client.player!=null && client.player.getInventory().getSelectedSlot()==runeSlot ? font.plainSubstrByWidth(runes,width) : "";
            int tint=multiplier==3 ? 0xff6ffaff : 0xffe2acff;
            int right=x+28, top=y-31*((count+4)/5)-(detail.isEmpty()?18:30);
            int start=right-Math.max(font.width(title),font.width(detail))-12;
            g.fill(start,top,right,top+(detail.isEmpty()?15:27),0xdb0c1124);
            g.fill(start,top,start+2,top+(detail.isEmpty()?15:27),tint);
            g.text(font,title,start+7,top+4,tint);
            if(!detail.isEmpty())g.text(font,detail,start+7,top+16,0xfff9f4df);
        }
    }

    private static void drawIcon(GuiGraphicsExtractor g, ClassTree.Talent n, int slot, int x, int y) {
        g.fill(x,y,x+28,y+28,n.tint());
        g.fill(x+1,y+1,x+27,y+27,0xff101428);
        var icon = Identifier.parse("steel_heritage:textures/gui/"+n.icon()+".png");
        g.blit(RenderPipelines.GUI_TEXTURED,icon,x+2,y+2,0,0,24,24,24,24);
        var timer = timers.get(slot);
        if (timer == null) return;
        long left = timer.end-tick;
        g.fill(x+1,y+27-(int)(26*left/timer.duration),x+27,y+27,0xb2070719);
        long seconds = (left+19)/20;
        String time = seconds>=60 ? seconds/60+":"+(seconds%60<10?"0":"")+(seconds%60) : seconds+"s";
        g.centeredText(Minecraft.getInstance().font,time,x+14,y+(slot==-1?5:10),tick<=frozenUntil && slot!=26 ? 0xff79f7ff : 0xffffffff);
    }
}
