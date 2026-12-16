package steelheadless;
import net.minecraft.client.Minecraft;
import com.mojang.blaze3d.platform.InputConstants;
import net.minecraft.client.Screenshot;
import net.minecraft.client.input.*;
import java.nio.file.*;
import net.minecraft.world.item.*;
import net.minecraft.world.item.component.CustomData;
import net.minecraft.core.component.DataComponents;
import net.minecraft.nbt.CompoundTag;
public class HeadlessDriver {
    static long next, start, end, capture;
    static int index;
    static String clip;
    static boolean sized;
    static java.util.Map<Integer,Float> health=new java.util.HashMap<>();
    public static void tick(Minecraft mc) {
        long ms=System.currentTimeMillis();
        if(mc.level!=null && clip!=null && ms<end) {
            for(var e:mc.level.entitiesForRendering()) {
                if(e instanceof net.minecraft.world.entity.LivingEntity mob) {
                    if(mob instanceof net.minecraft.world.entity.animal.bee.Bee)System.out.println("STRIDE "+clip+" "+(ms-start)+" "+mob.position()+" "+mob.walkAnimation.position()+" "+mob.walkAnimation.speed());
                    Float prior=health.put(mob.getId(),mob.getHealth());
                    if(prior==null || prior!=mob.getHealth())System.out.println("VITAL "+clip+" "+(ms-start)+" "+mob.getId()+" "+mob.getName().getString()+" "+mob.getHealth());
                }
            }
        }
        if (clip!=null && ms<end && ms>=capture){
            capture=ms+24;
            Screenshot.grab(mc.gameDirectory,clip+"-"+String.format("%05d",index++)+"-"+(ms-start)+".png",mc.gameRenderer.mainRenderTarget(),1,msg->{});
        }
        if (!mc.isGameLoadFinished() || mc.gui.overlay()!=null || System.currentTimeMillis()<next) return;
        next=System.currentTimeMillis()+25;
        if(!sized){mc.getWindow().setWindowed(1280,800); sized=true;return;}
        try{
            var screen=mc.gui.screen();
            if(screen instanceof net.minecraft.client.gui.screens.DeathScreen && mc.player!=null)mc.player.respawn();
            String state=screen==null?"world":screen.getClass().getSimpleName();
            if(mc.player!=null) state+=" "+mc.player.position()+" ride="+mc.player.isPassenger()+" "+mc.player.getYRot()+" "+mc.player.getXRot()+" "+mc.level.players().stream().map(p->p.getName().getString()+" "+p.position()).toList();
            Files.writeString(Path.of("state"),state);
            Path command=Path.of("action");
            if(!Files.exists(command))return;
            String line=Files.readString(command).trim();
            Files.delete(command);
            String[] a=line.split(" ");
            switch(a[0]){
                case "merchant" -> {
                    var inventory=mc.player.getInventory();
                    var menu=new net.minecraft.world.inventory.MerchantMenu(0,inventory);
                    var offers=new net.minecraft.world.item.trading.MerchantOffers();
                    for(int i=0;i<3;i++) offers.add(new net.minecraft.world.item.trading.MerchantOffer(
                        new net.minecraft.world.item.trading.ItemCost(net.minecraft.world.item.Items.EMERALD,i+2),
                        inventory.getItem(i).copy(),5,1,0.05f));
                    menu.setOffers(offers);
                    mc.gui.setScreen(new net.minecraft.client.gui.screens.inventory.MerchantScreen(menu,inventory,net.minecraft.network.chat.Component.literal("Test Librarian")));
                }
                case "clip" -> {
                    start=ms;end=start+Integer.parseInt(a[2]);index=0;clip=a[1];
                    try { Files.writeString(Path.of(clip+".offset"),Long.toString(Files.size(Path.of("mix.wav")))); }catch(java.io.IOException noAudio) {System.out.println("No audio yet");}
                }
                case "shot" -> Screenshot.grab(mc.gameDirectory,a[1]+".png",mc.gameRenderer.mainRenderTarget(),1,msg->System.out.println(msg.getString()));
                case "hover" -> {
                    var window=mc.getWindow();
                    double x=(screen.width/2.0+Double.parseDouble(a[1]))*window.getScreenWidth()/window.getGuiScaledWidth();
                    double y=(screen.height/2.0+Double.parseDouble(a[2]))*window.getScreenHeight()/window.getGuiScaledHeight();
                    mc.mouseHandler.onMove(window.handle(),x,y,0,0);
                }
                case "shiftclick","tap","down","up" -> {
                    var window=mc.getWindow();
                    double x=(screen.width/2.0+Double.parseDouble(a[1]))*window.getScreenWidth()/window.getGuiScaledWidth();
                    double y=(screen.height/2.0+Double.parseDouble(a[2]))*window.getScreenHeight()/window.getGuiScaledHeight();
                    var button=new MouseButtonInfo(InputConstants.MOUSE_BUTTON_LEFT,a[0].equals("shiftclick")?1:0);
                    mc.mouseHandler.onMove(window.handle(),x,y,0,0);
                    if(!a[0].equals("up"))mc.mouseHandler.onButton(window.handle(),button,InputConstants.PRESS);
                    if(!a[0].equals("down"))mc.mouseHandler.onButton(window.handle(),button,InputConstants.RELEASE);
                }
                case "click" -> {
                    double scale=Math.min(screen.width/578.0,screen.height/366.0);
                    var window=mc.getWindow();
                    double x=((screen.width-578*scale)/2+Double.parseDouble(a[1])*scale)*window.getScreenWidth()/window.getGuiScaledWidth();
                    double y=((screen.height-366*scale)/2+Double.parseDouble(a[2])*scale)*window.getScreenHeight()/window.getGuiScaledHeight();
                    var button=new MouseButtonInfo(InputConstants.MOUSE_BUTTON_LEFT,0);
                    mc.mouseHandler.onMove(window.handle(),x,y,0,0);
                    mc.mouseHandler.onButton(window.handle(),button,InputConstants.PRESS);
                    mc.mouseHandler.onButton(window.handle(),button,InputConstants.RELEASE);
                }
                case "number" -> screen.keyPressed(new KeyEvent(29+Integer.parseInt(a[1]),0,0));
                case "select" -> mc.player.getInventory().setSelectedSlot(Integer.parseInt(a[1]));
                case "one" -> {if(screen!=null)mc.gameMode.handleContainerInput(mc.player.containerMenu.containerId,Integer.parseInt(a[1]),1,net.minecraft.world.inventory.ContainerInput.PICKUP,mc.player);}
                case "slot" -> {if(screen!=null)mc.gameMode.handleContainerInput(mc.player.containerMenu.containerId,Integer.parseInt(a[1]),0,net.minecraft.world.inventory.ContainerInput.PICKUP,mc.player);}
                case "quick" -> {if(screen!=null)mc.gameMode.handleContainerInput(mc.player.containerMenu.containerId,Integer.parseInt(a[1]),0,net.minecraft.world.inventory.ContainerInput.QUICK_MOVE,mc.player);}
                case "button" -> {if(screen!=null)mc.gameMode.handleInventoryButtonClick(mc.player.containerMenu.containerId,Integer.parseInt(a[1]));}
                case "deposit" -> {if(screen instanceof net.minecraft.client.gui.screens.inventory.ContainerScreen)mc.gameMode.handleContainerInput(mc.player.containerMenu.containerId,54,0,net.minecraft.world.inventory.ContainerInput.QUICK_MOVE,mc.player);}
                case "miss" -> net.minecraft.client.KeyMapping.click(mc.options.keyAttack.getDefaultKey());
                case "drop" -> net.minecraft.client.KeyMapping.click(mc.options.keyDrop.getDefaultKey());
                case "strike" -> { if(mc.crosshairPickEntity!=null){mc.gameMode.attack(mc.player,mc.crosshairPickEntity);mc.player.swing(net.minecraft.world.InteractionHand.MAIN_HAND,mc.player.getMainHandItem().getAttackAnimation(),false);} }
                case "mine" -> mc.options.keyAttack.setDown(Boolean.parseBoolean(a[1]));
                case "close" -> { if(screen!=null)screen.onClose(); }
                case "beamkey" -> {var key=InputConstants.Type.KEYBOARD.getOrCreate(InputConstants.KEY_V);boolean down=Boolean.parseBoolean(a[1]);net.minecraft.client.KeyMapping.set(key,down);if(down)net.minecraft.client.KeyMapping.click(key);}
                case "use" -> mc.options.keyUse.setDown(Boolean.parseBoolean(a[1]));
                case "leapshot" -> {mc.options.keyJump.setDown(true);mc.options.keyUse.setDown(false);}
                case "jump" -> mc.options.keyJump.setDown(Boolean.parseBoolean(a[1]));
                case "sprint" -> mc.options.keySprint.setDown(Boolean.parseBoolean(a[1]));
                case "forward" -> mc.options.keyUp.setDown(Boolean.parseBoolean(a[1]));
                case "strafe" -> mc.options.keyRight.setDown(Boolean.parseBoolean(a[1]));
                case "shift" -> mc.options.keyShift.setDown(Boolean.parseBoolean(a[1]));
                case "key" -> net.minecraft.client.KeyMapping.click(com.mojang.blaze3d.platform.InputConstants.Type.KEYBOARD.getOrCreate(a[1].equals("v")?InputConstants.KEY_V:a[1].equals("f1")?58:a[1].equals("j")?13:a[1].equals("y")?28:a[1].equals("k")?14:a[1].equals("e")?8:a[1].equals("f")?9:21));
                case "report" -> {var m=mc.player.containerMenu; var log=new StringBuilder("cursor="+m.getCarried()+"\n"); for(var s:m.slots)if(s.hasItem())log.append(s.index+" "+s.getItem()+" "+s.getItem().get(net.minecraft.core.component.DataComponents.CUSTOM_DATA)+" "+s.getItem().has(net.minecraft.core.component.DataComponents.CONTAINER)+"\n"); Files.writeString(Path.of("report"),log.toString());}
                case "wand" -> {if(screen instanceof net.minecraft.client.gui.screens.inventory.CraftingScreen ui)mc.gui.setScreen(new steel.heritage.WandScreen(ui.getMenu(),mc.player.getInventory()));}
                case "look" -> mc.player.absSnapRotationTo(Float.parseFloat(a[1]),Float.parseFloat(a[2]));
                case "loadout" -> {
                    int slot=0;
                    for(String raw:line.substring(8).split(";")){
                        var item=new ItemStack(Items.STICK);
                        var tag=new CompoundTag();
                        tag.putString("ancestry_wand_v1",raw);
                        var payload=com.google.gson.JsonParser.parseString(raw).getAsJsonObject();
                        var paper=new ItemStack(Items.PAPER);
                        var rune=new CompoundTag();
                        rune.putString("ancestry_element_v1",payload.getAsJsonArray("elements").get(0).getAsString());
                        rune.putString("ancestry_element_rank_v1","Unique");
                        paper.set(DataComponents.MAX_STACK_SIZE,1);
                        paper.set(DataComponents.CUSTOM_DATA,CustomData.of(rune));
                        item.set(DataComponents.CONTAINER,net.minecraft.world.item.component.ItemContainerContents.fromItems(java.util.List.of(paper)));
                        item.set(DataComponents.CUSTOM_DATA,CustomData.of(tag));
                        item.set(DataComponents.MAX_STACK_SIZE,1);
                        mc.player.getInventory().setItem(slot,item);
                        mc.gameMode.handleCreativeModeItemAdd(item,36+slot++);
                    }
                }
                case "stock" -> {
                    int[] positions={27,28,9,12,15,29,30,31,32};
                    for(int i:new int[]{0,1,9,12,15,27,28,29,30,31,32}){
                        mc.player.getInventory().setItem(i,ItemStack.EMPTY);
                        mc.gameMode.handleCreativeModeItemAdd(ItemStack.EMPTY,i<9?36+i:i);
                    }
                    int j=0;
                    for(String raw:line.substring(6).split(";")){
                        int pos=positions[j++];
                        var item=new ItemStack(raw.equals("stick")?Items.STICK:raw.equals("gold_ingot")?Items.GOLD_INGOT:Items.PAPER);
                        if(item.is(Items.PAPER)){
                            var tag=new CompoundTag();
                            if(raw.contains("ancestry_sigil_v1"))tag.putString("ancestry_sigil_v1",raw.split("'")[1]);
                            else {
                                tag.putString("ancestry_element_v1",raw.split("\"")[1]);
                                tag.putString("ancestry_element_rank_v1",raw.split("\"")[3]);
                                item.set(DataComponents.MAX_STACK_SIZE,1);
                            }
                            item.set(DataComponents.CUSTOM_DATA,CustomData.of(tag));
                        }
                        mc.player.getInventory().setItem(pos,item);
                        mc.gameMode.handleCreativeModeItemAdd(item,pos);
                    }
                }
                case "giveall" -> {
                    mc.getConnection().sendCommand("clear Headless");
                    for(String item:line.substring(8).split(";"))mc.getConnection().sendCommand("give Headless "+item);
                }
                case "batch" -> {
                    for(String slot:line.substring(6).split(" "))mc.gameMode.handleContainerInput(mc.player.containerMenu.containerId,Integer.parseInt(slot),0,net.minecraft.world.inventory.ContainerInput.PICKUP,mc.player);
                }
                case "vitals" -> {
                    StringBuilder log=new StringBuilder();
                    for(var e:mc.level.entitiesForRendering())if(e instanceof net.minecraft.world.entity.LivingEntity mob)
                        log.append(mob.getName().getString()+" "+mob.getHealth()+" "+mob.position()+" "+mob.getActiveEffects()+"\n");
                    for(var e:mc.level.entitiesForRendering())if(e instanceof net.minecraft.world.entity.item.ItemEntity item)log.append("DROP "+item.getItem()+" "+item.position()+"\n");
                    Files.writeString(Path.of("vitals"),log);
                }
                case "cmd" -> mc.getConnection().sendCommand(line.substring(4));
                case "quit" -> mc.stop();
            }
        } catch(Exception ex){ex.printStackTrace();}
    }
}
