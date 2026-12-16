package steel.heritage;

import net.minecraft.client.gui.GuiGraphicsExtractor;
import net.minecraft.client.gui.screens.inventory.AbstractContainerScreen;
import net.minecraft.client.input.MouseButtonEvent;
import net.minecraft.client.renderer.RenderPipelines;
import net.minecraft.core.component.DataComponents;
import net.minecraft.network.chat.Component;
import net.minecraft.resources.Identifier;
import net.minecraft.util.Util;
import net.minecraft.world.entity.player.Inventory;
import net.minecraft.world.inventory.ContainerInput;
import net.minecraft.world.inventory.CraftingMenu;
import net.minecraft.world.inventory.Slot;
import net.minecraft.world.item.ItemStack;
import net.minecraft.core.registries.BuiltInRegistries;
import steel.heritage.mixin.SlotPosition;

/** A different projection of the open 3x3 table. All inputs and the output
 * retain their real menu indices, prediction and server-side crafting rules. */
public final class WandScreen extends AbstractContainerScreen<CraftingMenu> {
    private static final Identifier SKIN=Identifier.parse("steel_heritage:textures/gui/bench.png");
    static final int CENTER=156, WAND_Y=51, HUB_Y=74;
    private static final int MAX_ELEMENTS=2;
    private static final int CAPACITY=SocketLayout.CAPACITY;
    private AffinityChart chart;
    private boolean chartPress;
    private final SocketLayout sockets=new SocketLayout();
    private final WandLinks links=new WandLinks();
    private final int[] costs=new int[10];
    private int pressed=-1;
    private boolean dragging,carryingFromBag,placedOnPress;
    private double pressX,pressY,offsetX,offsetY;

    private static boolean side(int id){return id>0 && id<10 && id!=5;}
    private boolean wideResult(){
        if(Staff.is(menu.getSlot(0).getItem()) || Staff.is(menu.getSlot(5).getItem()) || Staff.is(menu.getCarried()))return true;
        var wood=WandAppearance.ingredient(menu.getSlot(5).getItem());
        if(wood==null)wood=WandAppearance.ingredient(menu.getSlot(4).getItem());
        return wood!=null && wood.staffIndex()>=0;
    }

    // Both halves are the same server slot. Return a bound staff through either
    // half of the empty tray or the center socket to reopen its ingredients.
    public Slot staffAt(double x,double y){
        if(Math.abs(x-leftPos-CENTER)>19 || !wideResult())return null;
        boolean tray=Math.abs(y-topPos-103)<=10;
        if(Staff.is(menu.getCarried()) && (tray || Math.abs(y-topPos-WAND_Y)<=12)){
            for(int i=1;i<=9;i++)if(menu.getSlot(i).hasItem())return null;
            return menu.getSlot(5);
        }
        return tray?menu.getSlot(0):null;
    }

    public Slot socketAt(double x,double y){
        var node=sockets.hit(x-leftPos,y-topPos);
        return node==null?null:menu.getSlot(node.id());
    }
    private void positionSockets(){
        for(int id=1;id<=9;id++)if(side(id)){
            var node=sockets.node(id);
            if(node==null)move(menu.getSlot(id),-1000,-1000);
            else move(menu.getSlot(id),node.x()-8,node.y()-8);
        }
    }
    private void fitRunes(){fitRunes(false);}
    private void fitRunes(boolean placement){
        for(int id=1;id<=9;id++)if(side(id))costs[id]=cost(id,menu.getSlot(id).getItem());
        if(menu.getSlot(4).hasItem())costs[4]=SocketLayout.LEGACY_WOOD;
        if(sockets.animate(costs,Util.getMillis())){
            // Changes from the ordinary grid must use the server's order.
            if(!placement && !dragging)sockets.commit(null,costs);
            positionSockets();
        }
    }

    private int ingredientSlot(ItemStack stack){
        if(BindingGate.handle(stack))return 5;
        String name=BuiltInRegistries.ITEM.getKey(stack.getItem()).getPath();
        if(BindingGate.element(stack,name)!=null)return 1;
        return ModifierHelp.read(stack)==null?0:6;
    }

    // Keep all three backing slots available for arbitrary placement and legacy edits.
    private int elementCount(){
        int count=0;
        for(int id=1;id<=3;id++)if(menu.getSlot(id).hasItem())count++;
        return count;
    }

    private boolean divine(ItemStack stack){
        return stack.is(net.minecraft.world.item.Items.GOLD_INGOT)
                || stack.is(net.minecraft.world.item.Items.PAPER) && ElementRune.tone(stack)==WandEffects.Tone.Divine;
    }
    private boolean divineConflict(ItemStack incoming,int replacing){
        boolean solo=divine(incoming);
        for(int i=1;i<=3;i++){
            var slot=menu.getSlot(i);
            if(i!=replacing && slot.hasItem() && (solo || divine(slot.getItem())))return true;
        }
        return false;
    }
    private boolean mixedDivine(){
        return elementCount()>1 && divineConflict(ItemStack.EMPTY,0);
    }
    private boolean validElements(){
        return elementCount()<=MAX_ELEMENTS && !mixedDivine();
    }

    private Slot destination(Slot target,ItemStack stack){
        if(target==null || stack.isEmpty())return target;
        int first=ingredientSlot(stack);
        if(first==0)return null;
        if(first==5)return target.index==5 || !menu.getSlot(5).hasItem()?menu.getSlot(5):null;
        if(target.index==5)return null;
        if(first==1 && divineConflict(stack,target.index))return null;
        if(first==1 && elementCount()>=MAX_ELEMENTS &&
                !(target.index>=1 && target.index<=3 && target.hasItem()))return null;
        int last=first==1?3:first==6?9:first;
        if(target.index>=first && target.index<=last)return target;
        if(target.hasItem())return null;
        for(int id=first;id<=last;id++)if(!menu.getSlot(id).hasItem())return menu.getSlot(id);
        return null;
    }

    private Slot dropTarget(double x,double y){
        if(Math.abs(x-leftPos-CENTER)<=11 && Math.abs(y-topPos-WAND_Y)<=11)return menu.getSlot(5);
        return socketAt(x,y);
    }

    private static final String[] HELP={"Take the result","Element","Element","Element",
        "Element or modifier","Stick, planks or wood sigil · Place a wand or staff here to edit it",
        "Modifier or sigil","Modifier or sigil","Modifier or sigil","Modifier or sigil"};
    private final int[] originalX,originalY;
    private final BindingGate gate=new BindingGate();

    public WandScreen(CraftingMenu menu,Inventory inventory) {
        super(menu,inventory,Component.literal("Wand Modification & Combining"),312,238);
        originalX=new int[menu.slots.size()];
        originalY=new int[menu.slots.size()];
        for (Slot slot:menu.slots) {
            originalX[slot.index]=slot.x;
            originalY[slot.index]=slot.y;
        }
    }

    private static void move(Slot slot,int x,int y) {
        SlotPosition visual=(SlotPosition)slot;
        visual.ancestryX(x);
        visual.ancestryY(y);
    }

    @Override protected void init() {
        super.init();
        for (Slot slot:menu.slots) {
            int i=slot.index;
            if(side(i))continue;
            if(i==0||i==5)move(slot,CENTER-8,(i==0?103:WAND_Y)-8);
            else move(slot,originalX[i]+CENTER-88,originalY[i]+imageHeight-168);
        }
        pressed=-1;
        dragging=carryingFromBag=placedOnPress=false;
        fitRunes();
        positionSockets();
    }

    @Override public void removed() {
        for (Slot slot:menu.slots) move(slot,originalX[slot.index],originalY[slot.index]);
        super.removed();
    }

    // Texture coordinates refer to the supplied 1344 x 756 empty skin.
    static void piece(GuiGraphicsExtractor g,int x,int y,int w,int h,int u,int v,int sw,int sh) {
        g.blit(RenderPipelines.GUI_TEXTURED,SKIN,x,y,u,v,w,h,sw,sh,1344,756);
    }
    private void centered(GuiGraphicsExtractor g,String text,int x,int y,int color) {
        g.text(font,text,x-font.width(text)/2,y,color);
    }
    private void button(GuiGraphicsExtractor g,int x,int y,int w,String label,boolean enabled,int mx,int my) {
        boolean hot=mx>=x && mx<x+w && my>=y && my<y+14;
        g.fill(x,y,x+w,y+14,0xff1c1029);
        g.outline(x,y,w,14,enabled ? (hot?0xffffecc2:0xffc28a5a) : 0xff644568);
        g.fill(x+2,y+2,x+w-2,y+12,hot&&enabled?0xff84498b:0xff452353);
        centered(g,label,x+w/2,y+3,enabled?0xffffdeab:0xffaf91b8);
    }

    @Override public void extractBackground(GuiGraphicsExtractor g,int mx,int my,float partial) {
        super.extractBackground(g,mx,my,partial);
        g.pose().pushMatrix();
        g.pose().translate(leftPos,topPos);
        mx-=leftPos;
        my-=topPos;
        long ms=Util.getMillis();
        if(!gate.active(ms))gate.update(menu);
        BindingPlatform.draw(g,ms,gate.progress(ms));
        piece(g,CENTER-88,138,176,100,423,409,498,280);
        if(!gate.active(ms))fitRunes();
        int used=sockets.used();
        Slot target=dropTarget(mx+leftPos,my+topPos);
        ItemStack carried=menu.getCarried();
        Slot input=destination(target,carried);
        int projected=used;
        if(input!=null && !carried.isEmpty())
            projected+=cost(input.index,carried)-cost(input.index,input.getItem());
        capacityMeter(g,used,projected);
        for(int id=1;id<=9;id++){
            var n=sockets.node(id);
            if(n!=null)gate.current(g,id,n.x(),n.y(),ms);
        }
        for(int id=1;id<=9;id++){
            var old=sockets.departing(id);
            if(old!=null && old.width()>=4){
                ElementStream.retract(g,old);
                BindingPlatform.sideSocket(g,old,false);
            }
        }
        if(wideResult()){
            BindingPlatform.socket(g,0,CENTER-10,103);
            BindingPlatform.socket(g,0,CENTER+10,103);
            if(Staff.is(carried) && !gate.showWand())g.outline(CENTER-20,93,40,20,0xffffda93);
        }else BindingPlatform.socket(g,0,CENTER,103);
        if(!gate.showWand() && !gate.active(ms))BindingPlatform.socket(g,5,CENTER,WAND_Y);
        for(int id=1;id<=9;id++){
            var n=sockets.node(id);
            if(n==null)continue;
            BindingPlatform.sideSocket(g,n,dragging && pressed==id);
            if(dragging && sockets.node(pressed)!=null)
                g.outline(n.left(),n.top(),n.width(),n.height(),pressed==id?0xffffe898:0xff96e9ec);
            if(target!=null && target.index==id && !carried.isEmpty()){
                boolean fits=input!=null && projected<=CAPACITY;
                g.outline(n.left(),n.top(),n.width(),n.height(),fits?0xff98ffde:0xffff5058);
            }
        }
        if(!dragging && !gate.active(ms))links.draw(g,menu,sockets,mx,my);
        if(!gate.showWand()){
            piece(g,CENTER-6,69,12,15,656,261,32,39);
        }
        String hint=missingPart();
        if(!carried.isEmpty() && ingredientSlot(carried)==1 && elementCount()>=MAX_ELEMENTS
                && target!=null && input==null)hint="Two elements maximum";
        if(target!=null && !carried.isEmpty() && ingredientSlot(carried)==1 &&
                divineConflict(carried,target.index))hint="Divine must stand alone";
        if(hint!=null && !gate.active(ms)){
            int half=font.width(hint)/2+5;
            g.fill(CENTER-half,96,CENTER+half,110,0xee21132e);
            centered(g,hint,CENTER,99,0xffffdf9d);
        }
        button(g,94,120,53,used>CAPACITY?"Over "+(used-CAPACITY):"Combine",canTake(),mx,my);
        button(g,149,120,14,"?",true,mx,my);
        button(g,165,120,53,"Preview",gate.showWand() && validElements(),mx,my);
        g.pose().popMatrix();
    }

    @Override protected void extractLabels(GuiGraphicsExtractor g,int mx,int my) {}

    private static int cost(int id,ItemStack item){
        if(id==4 || id==5 || item.isEmpty())return 0;
        var rune=id<=3?ElementRune.read(item):null;
        return rune==null?1:rune.columns()*rune.rows();
    }

    private int usedSlots(){
        int used=0;
        for(int id=1;id<=9;id++)if(side(id))used+=cost(id,menu.getSlot(id).getItem());
        return used;
    }

    private void capacityMeter(GuiGraphicsExtractor g,int used,int projected){
        boolean over=projected>CAPACITY;
        int color=over?0xffff8888:projected==CAPACITY?0xffffd788:0xffe9ccff;
        for(int n=0;n<CAPACITY;n++){
            int x=143+n*8;
            g.fill(x,142,x+7,150,0xff21132e);
            if(n<projected){
                int fill=over?0xffe25068:n>=used?0xff7decd8:0xffbe82fa;
                g.fill(x+1,143,x+6,149,fill);
                g.fill(x+1,143,x+6,144,color);
            }
        }
        centered(g,projected+"/"+CAPACITY,224,142,color);
    }

    private String missingPart() {
        if(mixedDivine())return "Divine must stand alone";
        if(elementCount()>MAX_ELEMENTS)return "Remove one element";
        if (menu.getSlot(0).hasItem())return null;
        if (!BindingGate.handle(menu.getSlot(5).getItem()))return "Add a stick or wood";
        if (menu.getSlot(4).hasItem() && WandAppearance.ingredient(menu.getSlot(5).getItem())!=null)return "Remove extra wood";
        if (!menu.getSlot(1).hasItem() && !menu.getSlot(2).hasItem() && !menu.getSlot(3).hasItem())return "Add an element";
        if (usedSlots()>CAPACITY)return "Over capacity";
        return "Check ingredients";
    }

    private boolean canTake() {
        return validElements() && menu.getSlot(0).hasItem() && menu.getCarried().isEmpty() && usedSlots()<=CAPACITY;
    }
    private void animate(boolean preview) {
        gate.start(menu,Util.getMillis(),preview);
        minecraft.getSoundManager().play(net.minecraft.client.resources.sounds.SimpleSoundInstance.forUI(
            net.minecraft.sounds.SoundEvents.AMETHYST_BLOCK_CHIME,1.12f,.7f));
    }
    @Override protected void slotClicked(Slot slot,int id,int button,ContainerInput input) {
        if(id>=1 && id<=3 && slot!=null && input==ContainerInput.SWAP && button>=0 && button<9){
            ItemStack incoming=minecraft.player.getInventory().getItem(button);
            if(!incoming.isEmpty() && (divineConflict(incoming,id) ||
                    !slot.hasItem() && elementCount()>=MAX_ELEMENTS))return;
        }
        if(slot!=null && id>=10 && input==ContainerInput.QUICK_MOVE && menu.getCarried().isEmpty()){
            var data=slot.getItem().get(DataComponents.CUSTOM_DATA);
            if(data!=null && data.copyTag().contains("ancestry_wand_v1")){
                // A vanilla quick move would put the wand in the first element slot.
                for(int i=1;i<=9;i++)if(menu.getSlot(i).hasItem())return;
                super.slotClicked(slot,id,0,ContainerInput.PICKUP);
                super.slotClicked(menu.getSlot(5),5,0,ContainerInput.PICKUP);
                return;
            }
        }
        if(slot!=null && id>=10 && input==ContainerInput.QUICK_MOVE && menu.getCarried().isEmpty()){
            var stack=slot.getItem();
            int first=ingredientSlot(stack);
            if(first==0 || first==1 && (elementCount()>=MAX_ELEMENTS || divineConflict(stack,0)))return;
            int last=first==1?3:first==6?9:first;
            for(int i=first;i<=last;i++){
                if(menu.getSlot(i).hasItem())continue;
                if(i!=5 && usedSlots()+cost(i,stack)>CAPACITY)return;
                int open=sockets.nextOpen();
                if(open!=0)sockets.place(i,open);
                super.slotClicked(slot,id,0,ContainerInput.PICKUP);
                super.slotClicked(menu.getSlot(i),i,1,ContainerInput.PICKUP);
                if(!menu.getCarried().isEmpty())super.slotClicked(slot,id,0,ContainerInput.PICKUP);
                fitRunes(true);
                commitOrder();
                return;
            }
            return;
        }
        if (slot==menu.getSlot(0) && canTake() && (input==ContainerInput.PICKUP || input==ContainerInput.QUICK_MOVE)) {
            var data=slot.getItem().get(DataComponents.CUSTOM_DATA);
            if (data!=null && data.copyTag().contains("ancestry_wand_v1")) animate(false);
        }
        if(slot!=null && (side(id)||id==5) && input==ContainerInput.PICKUP && !menu.getCarried().isEmpty()){
            Slot dest=destination(slot,menu.getCarried());
            if(dest==null || usedSlots()-cost(dest.index,dest.getItem())+cost(dest.index,menu.getCarried())>CAPACITY)return;
            sockets.place(dest.index,id);
            slot=dest;
            id=dest.index;
        }
        super.slotClicked(slot,id,button,input);
        if(!gate.active(Util.getMillis())){
            boolean placement=side(id) && input==ContainerInput.PICKUP && menu.getCarried().isEmpty();
            fitRunes(placement);
            if(placement)commitOrder();
        }
    }

    @Override public void extractRenderState(GuiGraphicsExtractor g,int mx,int my,float partial){
        if(chart==null){
            super.extractRenderState(g,mx,my,partial);
            return;
        }
        hoveredSlot=null;
        g.fill(0,0,width,height,0x940a0611);
        g.pose().pushMatrix();
        g.pose().translate(leftPos,topPos);
        chart.draw(g,font,mx-leftPos,my-topPos);
        g.pose().popMatrix();
    }

    @Override public boolean keyPressed(net.minecraft.client.input.KeyEvent event){
        if(chart==null)return super.keyPressed(event);
        if(event.isEscape() || minecraft.options.keyInventory.matches(event))chart=null;
        return true;
    }

    @Override public boolean mouseScrolled(double x,double y,double dx,double dy){
        return chart!=null || super.mouseScrolled(x,y,dx,dy);
    }

    @Override public boolean mouseClicked(MouseButtonEvent event,boolean twice) {
        double cx=event.x()-leftPos,cy=event.y()-topPos;
        if(chart!=null){
            chartPress=true;
            if(event.button()==1 && chart.click(cx,cy))chart=null;
            return true;
        }
        chartPress=false;
        if(event.button()==1 && cx>=149 && cx<163 && cy>=120 && cy<134){
            if(menu.getCarried().isEmpty() && !isQuickCrafting && pressed<0){
                chart=new AffinityChart(menu);
                hoveredSlot=null;
            }
            chartPress=true;
            return true;
        }
        if(gate.active(Util.getMillis())) {
            gate.stop();
            if(menu.getCarried().isEmpty())return true;
        }
        // Resolve the actual menu slot before vanilla starts a drag-split preview
        // on the visual proxy. A matching release must never place a second time.
        if(event.button()==1 && !menu.getCarried().isEmpty() && !event.hasShiftDown()){
            Slot drop=dropTarget(event.x(),event.y());
            if(drop!=null){
                placedOnPress=true;
                slotClicked(drop,drop.index,0,ContainerInput.PICKUP);
                return true;
            }
        }
        double x=event.x()-leftPos,y=event.y()-topPos;
        if(event.button()==1 && menu.getCarried().isEmpty()) {
            Slot hit=socketAt(event.x(),event.y());
            if(hit!=null && !event.hasShiftDown() && !twice){
                pressed=hit.index;
                pressX=event.x();pressY=event.y();
                offsetX=x-hit.x-8; offsetY=y-hit.y-8;
                dragging=false;
                return true;
            }
            if(x>=94 && x<147 && y>=120 && y<134 && canTake()) {
                slotClicked(menu.getSlot(0),0,0,ContainerInput.PICKUP);
                return true;
            }
            if(y>=120 && y<134) {
                if(x>=165 && x<218 && validElements() && BindingGate.handle(menu.getSlot(5).getItem())) {
                    animate(true);
                    return true;
                }
            }
        }
        boolean pickup=event.button()==1 && menu.getCarried().isEmpty() && !event.hasShiftDown();
        boolean handled=super.mouseClicked(event,twice);
        carryingFromBag=pickup && !menu.getCarried().isEmpty() && ingredientSlot(menu.getCarried())!=0;
        return handled;
    }

    @Override public boolean mouseDragged(MouseButtonEvent event,double dx,double dy){
        if(chart!=null || chartPress)return true;
        if((placedOnPress || carryingFromBag) && event.button()==1)return true;
        // A drag started outside the bench must never distribute into proxy slots.
        if(isQuickCrafting && dropTarget(event.x(),event.y())!=null)return true;
        if(pressed<0 || event.button()!=1)return super.mouseDragged(event,dx,dy);
        if(!dragging && Math.hypot(event.x()-pressX,event.y()-pressY)<4)return true;
        dragging=true;
        if(sockets.drag(pressed,event.x()-leftPos-offsetX,event.y()-topPos-offsetY))positionSockets();
        return true;
    }

    private void commitOrder(){
        if(!menu.getCarried().isEmpty())return;
        sockets.commit((a,b)->{
            Slot first=menu.getSlot(a),second=menu.getSlot(b);
            if(!first.hasItem() || !second.hasItem() || !menu.getCarried().isEmpty()
                    || ItemStack.isSameItemSameComponents(first.getItem(),second.getItem()))return;
            // Vanilla pickup swaps unlike stacks. Never merge identical ingredients.
            super.slotClicked(first,a,0,ContainerInput.PICKUP);
            super.slotClicked(second,b,0,ContainerInput.PICKUP);
            super.slotClicked(first,a,0,ContainerInput.PICKUP);
            costs[a]=cost(a,first.getItem());
            costs[b]=cost(b,second.getItem());
        },costs);
        positionSockets();
    }

    @Override public boolean mouseReleased(MouseButtonEvent event){
        if(chart!=null || chartPress){chartPress=false;return true;}
        if(placedOnPress && event.button()==1){
            placedOnPress=false;
            return true;
        }
        if(carryingFromBag && event.button()==1){
            carryingFromBag=false;
            // Vanilla picks the stack up on press and skips that button's release.
            // Finish its bookkeeping before routing an actual drag into a socket.
            boolean handled=super.mouseReleased(event);
            Slot target=dropTarget(event.x(),event.y());
            if(target!=null && !target.hasItem() && !menu.getCarried().isEmpty()){
                slotClicked(target,target.index,0,ContainerInput.PICKUP);
                return true;
            }
            return handled;
        }
        if(isQuickCrafting && !menu.getCarried().isEmpty() && (event.button()==1 || event.button()==3)){
            Slot target=dropTarget(event.x(),event.y());
            if(target!=null){
                isQuickCrafting=false;
                quickCraftSlots.clear();
                slotClicked(target,target.index,event.button()==1?0:1,ContainerInput.PICKUP);
                return true;
            }
        }
        if(pressed<0 || event.button()!=1)return super.mouseReleased(event);
        int id=pressed;
        pressed=-1;
        if(!dragging && menu.getCarried().isEmpty() && socketAt(event.x(),event.y())==menu.getSlot(id))
            slotClicked(menu.getSlot(id),id,0,ContainerInput.PICKUP);
        if(dragging)commitOrder();
        dragging=false;
        return true;
    }

    @Override protected void extractSlot(GuiGraphicsExtractor g,Slot slot,int mx,int my) {
        if(slot.index==0 && Staff.is(slot.getItem())){
            Staff.draw(g,slot.getItem(),CENTER-17,95,18,false);
            return;
        }
        if(side(slot.index) && sockets.node(slot.index)==null)return;
        if(slot.index>=1 && slot.index<=3){
            var rune=ElementRune.read(slot.getItem());
            if(rune!=null){
                var n=sockets.node(slot.index);
                float width=16+(rune.columns()-1)*SocketLayout.PITCH;
                float height=16+(rune.rows()-1)*SocketLayout.PITCH;
                float scale=Math.min((n.width()-6)/width,(n.height()-6)/height);
                if(scale<=0)return;
                g.pose().pushMatrix();
                g.pose().translate(n.x(),n.y()-1);
                g.pose().scale(scale,scale);
                rune.draw(g,-(int)width/2,-(int)height/2,SocketLayout.PITCH);
                g.pose().popMatrix();
                return;
            }
        }
        if(slot.index==5 && BindingGate.handle(slot.getItem())){
            g.itemDecorations(font,slot.getItem(),slot.x,slot.y);
        }else super.extractSlot(g,slot,mx,my);
    }

    @Override protected void extractSlots(GuiGraphicsExtractor g,int mx,int my) {
        super.extractSlots(g,mx,my);
        long now=Util.getMillis();
        if(gate.active(now) || BindingGate.handle(menu.getSlot(5).getItem())){
            g.nextStratum();
            gate.draw(g,now,topPos);
        }
    }

    @Override protected void extractTooltip(GuiGraphicsExtractor g,int mx,int my) {
        if(dragging || gate.active(Util.getMillis()))return;
        if(links.tooltip()!=null && menu.getCarried().isEmpty()){
            g.setTooltipForNextFrame(font,links.tooltip(),java.util.Optional.empty(),mx+(mx-leftPos<250?22:0),my);
            return;
        }
        if(hoveredSlot!=null && side(hoveredSlot.index) && sockets.moving(hoveredSlot.index))return;
        int dx=mx-leftPos,dy=my-topPos;
        if(dx>=149 && dx<163 && dy>=120 && dy<134){
            g.setTooltipForNextFrame(font,Component.literal(menu.getCarried().isEmpty()?
                "Element strengths and weaknesses":"Put the item down to view matchups"),mx,my);
            return;
        }
        String hint=missingPart();
        if(hint!=null && menu.getCarried().isEmpty() &&
                (hoveredSlot==menu.getSlot(0) || (dx>=94 && dx<147 && dy>=120 && dy<134))){
            g.setTooltipForNextFrame(font,java.util.List.of(Component.literal(hint).withColor(0xffffba),
                Component.literal("Add one or two elements. Divine goes alone."),
                Component.literal("The center handle uses no capacity.")),
                java.util.Optional.empty(),mx,my);
            return;
        }
        super.extractTooltip(g,mx,my);
        if(hoveredSlot!=null && !hoveredSlot.hasItem() && hoveredSlot.index<HELP.length && menu.getCarried().isEmpty())
            g.setTooltipForNextFrame(font,Component.literal(side(hoveredSlot.index)?"Element (max 2) or modifier · Drag to reorder":HELP[hoveredSlot.index]),mx,my);
        int x=mx-leftPos,y=my-topPos;
        if((x>=142 && x<242 && y>=139 && y<152) || (x>=94 && x<147 && y>=120 && y<134 && usedSlots()>CAPACITY))
            g.setTooltipForNextFrame(font,Component.literal("Wand slots · Handles are free. Modifiers use 1 each. Runes use 1, 2 or 4."),mx,my);
        if(x>=94 && x<147 && y>=120 && y<134 && canTake())
            g.setTooltipForNextFrame(font,Component.literal("Combine a new recipe. Valid wand and staff edits also save on close."),mx,my);
        if(mx-leftPos>=165 && mx-leftPos<218 && my-topPos>=120 && my-topPos<134)
            g.setTooltipForNextFrame(font,Component.literal(mixedDivine()?"Divine must stand alone":elementCount()>MAX_ELEMENTS?"Remove one element":"Preview the wand binding without using materials"),mx,my);
    }
}
