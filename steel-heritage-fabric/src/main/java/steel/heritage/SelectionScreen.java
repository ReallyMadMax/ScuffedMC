package steel.heritage;

import java.util.ArrayList;
import java.util.List;
import java.util.Locale;

import com.mojang.blaze3d.platform.InputConstants;
import net.fabricmc.fabric.api.networking.v1.PacketSender;
import net.minecraft.client.gui.GuiGraphicsExtractor;
import net.minecraft.client.gui.screens.ConnectScreen;
import net.minecraft.client.gui.screens.Screen;
import net.minecraft.client.input.MouseButtonEvent;
import net.minecraft.client.renderer.RenderPipelines;
import net.minecraft.network.chat.Component;
import net.minecraft.resources.Identifier;
import steel.heritage.Catalog.Entry;
import steel.heritage.HeritageClient.Message;

final class SelectionScreen extends Screen {
    private static final int WIDTH = 578, HEIGHT = 366;
    private static final int GOLD = 0xffefc47d, WHITE = 0xfff4efde, MUTED = 0xffbfc8bf;
    private static final int PANEL = 0xff1e2425, EDGE = 0xff475051;
    private final Screen parent;
    private final PacketSender sender;
    private Entry ancestry, job;
    private boolean reviewing, submitted;
    private ClassTree.Talent preview;
    private int page;
    private int ticks;
    private float scale, left, top;
    private int pointerX, pointerY;
    private final List<Target> targets = new ArrayList<>();

    private record Target(int x, int y, int width, int height, Runnable action) {
        boolean contains(int px, int py) {
            return px >= x && px < x + width && py >= y && py < y + height;
        }
    }

    SelectionScreen(Screen parent, PacketSender sender) {
        super(Component.literal("Choose Your Calling"));
        this.parent = parent;
        this.sender = sender;
    }

    SelectionScreen(Entry selectedClass, ClassTree.Talent equipped) {
        this((Screen)null, null);
        job = selectedClass;
        page = Powers.currentPage();
        preview = equipped;
    }

    private void leaveTree() {
        targets.clear();
        if (sender == null) minecraft.gui.setScreen(null);
        else preview = null;
    }

    @Override
    public void tick() {
        if (parent instanceof ConnectScreen) parent.tick();
        // Keep the connection active while the player compares options.
        if (sender != null && !submitted && ++ticks % 160 == 0) sender.sendPacket(new Message("wait"));
    }

    @Override
    public void onClose() {
        targets.clear();
        if (preview != null) leaveTree();
        else if (reviewing) reviewing = false;
        else cancel();
    }

    private void cancel() {
        minecraft.gui.setScreen(parent);
        sender.disconnect(Component.literal("Character selection cancelled."));
    }

    private void confirm() {
        if (submitted || ancestry == null || job == null) return;
        submitted = true;
        sender.sendPacket(new Message(ancestry.name() + " " + job.name()));
        minecraft.gui.setScreen(parent);
    }

    @Override
    public boolean mouseClicked(MouseButtonEvent event, boolean twice) {
        if (event.button() != InputConstants.MOUSE_BUTTON_LEFT || scale == 0) return false;
        int x = (int)((event.x() - left) / scale);
        int y = (int)((event.y() - top) / scale);
        for (Target target : targets) {
            if (target.contains(x, y)) {
                target.action.run();
                targets.clear();
                return true;
            }
        }
        return false;
    }

    @Override
    public void extractRenderState(GuiGraphicsExtractor g, int mx, int my, float partial) {
        g.fill(0, 0, width, height, 0xff101617);
        scale = Math.min((float)width / WIDTH, (float)height / HEIGHT);
        left = (width - WIDTH * scale) / 2;
        top = (height - HEIGHT * scale) / 2;
        pointerX = (int)((mx - left) / scale);
        pointerY = (int)((my - top) / scale);
        targets.clear();
        g.pose().pushMatrix();
        g.pose().translate(left, top).scale(scale);
        if (preview != null) {
            showTree(g);
            g.pose().popMatrix();
            return;
        }
        g.fill(0, 0, WIDTH, HEIGHT, PANEL);
        g.fill(0, 0, WIDTH, 31, 0xff151d1f);
        g.text(font, "ANCESTRY   /   Choose Your Calling", 10, 11, GOLD);
        button(g, "Disconnect", 494, 6, 75, this::cancel);
        g.text(font, "ANCESTRY", 10, 40, GOLD);
        g.text(font, "CLASS", 176, 40, GOLD);
        button(g, "View skill tree", 211, 33, 88,
            job == null ? null : () -> preview = ClassTree.forJob(job.name()).node(0));
        g.text(font, "SELECTION DETAILS", 310, 40, GOLD);
        for (int i = 0; i < Catalog.ANCESTRIES.length; i++) {
            Entry entry = Catalog.ANCESTRIES[i];
            int x = 10 + i % 2 * 81, y = 55 + i / 2 * 90;
            tile(g, x, y, 77, 86, entry == ancestry, () -> ancestry = entry);
            icon(g, entry.name(), x + 12, y + 4, 52);
            g.centeredText(font, entry.name(), x + 38, y + 59, WHITE);
            if (font.width(entry.role()) <= 74) g.centeredText(font, entry.role(), x + 38, y + 72, MUTED);
        }
        for (int i = 0; i < Catalog.CLASSES.length; i++) {
            Entry entry = Catalog.CLASSES[i];
            int y = 55 + i * 34;
            tile(g, 176, y, 123, 30, entry == job, () -> job = entry);
            icon(g, entry.name(), 180, y + 4, 22);
            g.text(font, entry.name(), 210, y + 5, WHITE);
            g.text(font, entry.role(), 210, y + 16, MUTED);
        }
        details(g, mx, my);
        g.text(font, "Choose carefully. Changing either choice later will be difficult.", 10, 340, GOLD);
        button(g, "Review choices", 455, 334, 113, ancestry != null && job != null ? () -> reviewing = true : null);
        if (reviewing) {
            targets.clear();
            g.fill(0, 0, WIDTH, HEIGHT, 0xc0101416);
            g.fill(118, 122, 460, 244, GOLD);
            g.fill(119, 123, 459, 243, PANEL);
            g.centeredText(font, "Confirm " + ancestry.name() + " · " + job.name() + "?", 289, 140, GOLD);
            g.centeredText(font, "Changing your choices later will require an admin.", 289, 163, WHITE);
            g.centeredText(font, "Bonuses and Heritage Items are previews only.", 289, 178, MUTED);
            button(g, "Back", 162, 202, 90, () -> reviewing = false);
            button(g, "Confirm and enter", 270, 202, 143, this::confirm);
        }
        g.pose().popMatrix();
    }

    private void showTree(GuiGraphicsExtractor g) {
        String title = sender == null ? Powers.treeName(page) : job.name();
        var tree = ClassTree.forJob(title);
        g.fill(0, 0, WIDTH, HEIGHT, 0xff0d1228);
        g.fill(0, 0, WIDTH, 31, 0xff1e2140);
        if (sender == null) {
            for(int i=0;i<4;i++) {
                int next=i, x=5+i*75;
                tile(g,x,5,72,21,page==i,() -> {
                    page=next;
                    preview=ClassTree.forJob(Powers.treeName(page)).node(23);
                });
                g.centeredText(font,Powers.treeName(i),x+36,11,i==page?GOLD:WHITE);
            }
        } else {
            icon(g, job.name(), 9, 4, 22);
            g.text(font, job.name()+" skill tree  ·  Preview only",38,11,GOLD);
        }
        button(g, sender == null ? "Back to game" : "Back to selection", 450, 6, 118, this::leaveTree);
        if (sender == null) {
            button(g, Powers.available(page, preview) ? "Equip talent" : "Preview only", 313, 6, 125,
                Powers.available(page, preview) ? () -> { Powers.equip(page, preview); leaveTree(); } : null);
        }
        for (int i = 1; i < 175; i++) {
            int x = i * 167 % 344, y = 32 + i * i * 13 % 332;
            g.fill(x, y, x + 1, y + 1, i % 4 == 0 ? 0xff959ddb : 0xff454472);
        }
        for (var node : tree.nodes()) {
            for (int id : node.parents()) {
                var parent = tree.node(id);
                int dx = parent.centerX() - node.centerX(), dy = parent.centerY() - node.centerY();
                int len = Math.max(Math.abs(dx), Math.abs(dy));
                for (int i = 0; i < len; i++) {
                    if (node.any() && i % 6 > 2) continue;
                    int x = node.centerX() + dx * i / len, y = node.centerY() + dy * i / len;
                    g.fill(x, y, x + 1, y + 1, node == preview ? GOLD : 0xff747cab);
                }
            }
        }
        for (var node : tree.nodes()) {
            int x = node.centerX(), y = node.centerY();
            int r = node.crown() ? 14 : node.major() ? 12 : 10;
            int color = node.fork() ? GOLD : node.tint();
            var hit = new Target(x-r, y-r, 2*r, 2*r, () -> preview = node);
            targets.add(hit);
            if (node.major()) {
                for (int i = 0; i < 8; i++) {
                    double angle = i * Math.PI / 4 + ticks * 0.04;
                    int a = x + (int)((r+6)*Math.cos(angle)), b = y + (int)((r+5)*Math.sin(angle));
                    g.fill(a-1, b-1, a+1, b+1, color);
                }
            }
            if (node == preview || hit.contains(pointerX, pointerY))
                g.fill(x-r-2, y-r-2, x+r+2, y+r+2, WHITE);
            g.fill(x-r, y-r, x+r, y+r, color);
            g.fill(x-r+1, y-r+1, x+r-1, y+r-1, 0xff222745);
            icon(g, node.icon(), x-r+1, y-r+1, 2*r-2);
            if (sender == null && !Powers.available(page, node)) g.fill(x-r,y-r,x+r,y+r,0xb00a1022);
            if (sender != null && !node.tasks().isEmpty() && !node.major()) g.text(font, "!", x+r-3, y-r-2, GOLD);
            if (node.major()) g.centeredText(font, node.title(), x, y+r+2, color);
        }
        g.fill(346, 31, WIDTH, HEIGHT, 0xff191d35);
        g.text(font, sender == null ? "Talent design" : "Select a talent to inspect it", 356, 44, MUTED);
        icon(g, preview.icon(), 356, 62, 28);
        g.text(font, preview.title(), 391, 72, preview.major() ? preview.tint() : GOLD);
        int y = paragraph(g, preview.detail(), 99, WHITE) + 7;
        if (sender == null) {
            if (Powers.available(page, preview)) {
                y = paragraph(g, "Playtest · How to use", y, GOLD);
                y = paragraph(g, castHint(page,preview.id()), y+5, WHITE);
                y = paragraph(g, "No unlock gates. Test timing and effects can differ from the design above.", y+6, MUTED);
            } else {
                y = paragraph(g, "Design preview · Not yet playable", y, GOLD);
            }
            paragraph(g, "Dim icons are previews. Equip a bright icon and use your cast key.", y+10, MUTED);
        } else if (preview.id() == 0) {
            y = paragraph(g, "Earn " + job.name() + " XP", y, GOLD);
            paragraph(g, tree.practice(), y+3, MUTED);
        } else {
            if (preview.xp() > 0) y = paragraph(g, preview.xp() + " " + job.name() + " XP", y, GOLD);
            String parents = String.join(preview.any() ? " or " : " + ",
                preview.parents().stream().map(id -> tree.node(id).title()).toList());
            y = paragraph(g, "Requires " + parents, y+2, MUTED) + 5;
            if (preview.fork()) paragraph(g, "Choosing this permanently closes the "
                + tree.node(preview.id() == 13 ? 14 : 13).title() + " branch.", y, GOLD);
            if (!preview.tasks().isEmpty()) {
                y = paragraph(g, preview.crown() ? "Secret rite" : "Challenges", y, GOLD);
                for (String task : preview.tasks()) y = paragraph(g, "· " + task, y+2, MUTED);
            }
            if (preview.crown()) paragraph(g, "One holder per server. Claim the vacant crown or beat its holder in a duel or Star Trial. Choose one power.", y+5, GOLD);
        }
    }

    private int paragraph(GuiGraphicsExtractor g, String text, int y, int color) {
        for (var line : font.split(Component.literal(text), 211)) {
            g.text(font, line, 356, y, color);
            y += 10;
        }
        return y;
    }

    private void details(GuiGraphicsExtractor g, int mx, int my) {
        g.fill(307, 55, 568, 323, 0xff171e1f);
        g.text(font, "Preview only · bonuses and items are inactive", 313, 62, GOLD);
        int y = bonus(g, 81, "Ancestry", ancestry);
        y = bonus(g, y, "Class", job);
        if (ancestry != null && job != null) {
            var pair = Catalog.PAIRINGS.get(ancestry.name() + "/" + job.name());
            if (pair == null) g.text(font, "No pairing bonus", 313, y, MUTED);
            else {
                g.text(font, "Pairing · " + pair.name(), 313, y, GOLD);
                wrap(g, pair.description(), y + 12);
            }
        }
        g.text(font, "Heritage Items", 313, 229, GOLD);
        wrap(g, "Kept after death. Level up through use.", 241);
        if (ancestry != null) item(g, ancestry, 261, "_item", mx, my);
        if (job != null) item(g, job, 291, "", mx, my);
    }

    private int bonus(GuiGraphicsExtractor g, int y, String group, Entry entry) {
        if (entry == null) {
            g.text(font, group + " · Choose one", 313, y, MUTED);
            return y + 24;
        }
        g.text(font, group + " · " + entry.perk(), 313, y, GOLD);
        return wrap(g, entry.description(), y + 12) + 7;
    }

    private int wrap(GuiGraphicsExtractor g, String text, int y) {
        for (var line : font.split(Component.literal(text), 248)) {
            g.text(font, line, 313, y, MUTED);
            y += 10;
        }
        return y;
    }

    private void item(GuiGraphicsExtractor g, Entry entry, int y, String suffix, int mx, int my) {
        boolean hover = !reviewing && pointerX >= 313 && pointerX < 562 && pointerY >= y && pointerY < y + 27;
        g.fill(313, y, 562, y + 27, hover ? 0xff464030 : 0xff292f30);
        icon(g, entry.name() + suffix, 316, y + 3, 21);
        g.text(font, entry.name(), 343, y + 3, MUTED);
        g.text(font, entry.item(), 343, y + 15, WHITE);
        g.text(font, "Lv. 1", 526, y + 9, 0xffb2e29d);
        if (hover) {
            var lines = font.split(Component.literal(entry.item() + " · Level 1\n" + entry.effect()
                + "\nItem XP · " + entry.training()), Math.min(width - 24, 210));
            g.setTooltipForNextFrame(lines, mx, my);
        }
    }

    private void icon(GuiGraphicsExtractor g, String name, int x, int y, int size) {
        Identifier texture = Identifier.fromNamespaceAndPath("steel_heritage",
            "textures/gui/" + name.toLowerCase(Locale.ROOT) + ".png");
        g.blit(RenderPipelines.GUI_TEXTURED, texture, x, y, 0, 0, size, size, size, size);
    }

    private void button(GuiGraphicsExtractor g, String text, int x, int y, int w, Runnable action) {
        tile(g, x, y, w, 20, action != null, action);
        g.centeredText(font, text, x + w / 2, y + 6, action == null ? MUTED : WHITE);
    }

    private void tile(GuiGraphicsExtractor g, int x, int y, int w, int h, boolean selected, Runnable action) {
        Target target = new Target(x, y, w, h, action);
        if (action != null) targets.add(target);
        boolean hover = action != null && target.contains(pointerX, pointerY);
        g.fill(x, y, x + w, y + h, selected || hover ? GOLD : EDGE);
        g.fill(x + 1, y + 1, x + w - 1, y + h - 1, selected ? 0xff464030 : 0xff292f30);
    }

    private static String castHint(int page, int id) {
        if (page == 1) return switch(id) {
            case 0 -> "Cast, then tap stone with a pickaxe. Follow the chime. It rises in pitch as you approach ore. Tap again to rescan.";
            case 15 -> "Aim at a stone wall with an amethyst shard in your inventory. See ore outlines within 12 blocks for 10 seconds.";
            case 16 -> "Hold a compass to pin the three nearest distinct veins within 12 blocks. Hold it again to see bearings.";
            case 3 -> "Cast on solid ground with torches in your hotbar.";
            case 4 -> "Aim at gravel to sift it into an iron nugget.";
            case 8 -> "Aim a pickaxe at a stone wall. Push against the carved grips or hold jump. Anyone can use them for 10 seconds.";
            case 5 -> "Link a furnace within reach. Newly mined coal goes to its fuel slot within 64 blocks. Cast on it again to disconnect.";
            case 10 -> "Crouch with a pickaxe and cast at stone or ore. Cast again with that pick to move the block to an empty offhand. Withdraw before the pick breaks.";
            case 11 -> "Cast before mining. For 60 seconds each exposed lava block costs one cobblestone to seal.";
            case 12,21,22 -> "Cast while riding an ordinary minecart.";
            case 17 -> "Link and load a chest cart with Ore Cart. Aim at the destination chest beside a connected rail and stay nearby.";
            case 18 -> "Crouch with a pickaxe to bore and lay rails. Bring torches and cobblestone to bridge gaps up to three blocks. Release crouch to stop.";
            case 20 -> "For 60 seconds, smelt newly mined iron, copper and gold. One coal heats eight drops.";
            case 27 -> "Hold a pickaxe within six blocks of a chest cart. Mine ore within 64 blocks to send drops to it. Cast again beside it to unlink.";
            case 29 -> "Cast at the top of a shaft. Nearby players gain Slow Falling under this point.";
            case 31 -> "Write matching names on line one of signs beside a rail fork and a station. Crouch with a pickaxe and cast at the fork sign. Keep the station loaded within 96 blocks.";
            case 23 -> "Aim your pickaxe at an underground bell and cast. Keep holding the pick to pull up to 128 exposed ore blocks within 32 blocks with Fortune III.";
            case 25 -> "Cast with a pickaxe. Tap stone or ore to harvest its chunk. Tap again after the sweep. Stand on a chest when casting to route drops there.";
            case 13,14,24 -> "Hold crouch with a pickaxe and cast. Release crouch to stop. " +
                switch(id) {
                    case 13 -> "Aim at an ore vein.";
                    case 14 -> "Face the tunnel direction. Stops at ore, liquids and tracked player builds.";
                    case 24 -> "Bore through plain stone. Stand on a chest to route drops. Carry hotbar cobblestone to bridge lava.";
                    default -> "";
                };
            case 26 -> "Cast on two rails to link them. Cast again on either rail to travel. Up to five saved links per player.";
            default -> "Cast with your tool equipped. Watch for markers and listen for nearby veins.";
        };
        if (page == 2) return switch(id) {
            case 1 -> "Aim at an unlit campfire.";
            case 3 -> "Aim at grass to harvest a carrot.";
            case 5 -> "Aim at a cauldron holding four raw portions of one campfire recipe.";
            case 9 -> "Cast at a chest within eight blocks of your Waymark. Cast away from the chest to retrieve one meal while it stays loaded.";
            case 10 -> "Combine the first three foods in inventory order. Eat the ration to gain all their effects.";
            case 11 -> "Aim at a hanging vine up to 14 blocks away. Jump or crouch to release the swing.";
            case 12 -> "Carry hay bales in your hotbar. Cast before a long fall. The first safe landing consumes one bale.";
            case 18 -> "Jump again in midair. Tap jump near a wall to kick off. Landing restores the jumps.";
            case 21 -> "Jump toward a wall and tap jump again near it. Chain two wall kicks before landing.";
            case 22 -> "Cast in flight to stop gliding and deploy a platform for eight seconds. Crouch to drop through.";
            case 13 -> "Aim at a lit campfire. Eat within eight blocks to share ten temporary hearts with nearby players until sunrise.";
            case 14 -> "Jump to lay a trail. Release crouch to use the leaves.";
            case 15 -> "Cast near Waymark to link a 7×7 camp. Walk with the llamas and crouch on clear ground to move it. Without cargo, crouch to pitch shelter.";
            case 19 -> "Mark a camp with Waymark. Return up to eight unmounted, unleashed pack animals near camp and your Caravan llama to safe ground.";
            case 0 -> "Hold a campfire and cast. Place the Bedroll. Crouch at its bed to rest or at the pot holding four raw portions. The tent lasts 60 seconds.";
            case 2 -> "Cast at camp. Hold a single compass in either hand to bind its needle here.";
            case 4 -> "Aim at a lit campfire. Send up a tall signal for 60 seconds, visible within 192 blocks.";
            case 16 -> "Cast inside your Bedroll tent. Guests can crouch inside to make it their temporary Homeward destination.";
            case 17 -> "Jump to make a leaf bridge. Followers stepping onto it gain Speed III.";
            case 20 -> "Aim at a lit campfire. For 60 seconds it sounds an alarm when hostiles enter its 24-block perimeter.";
            case 23 -> "Set Waymark. Cast on solid ground. For 60s, crouch on foot or press jump as driver at either ring.";
            case 25 -> "Crouch at centre to enter. Inside, crouch at bed, vault or camp doors. Silver returns outside. Dawn sends everyone back.";
            case 24 -> "Jump to start. Move normally in the air, hold jump to climb, or crouch to descend.";
            case 26 -> "Hold forward and look to steer. Release to hover. Jump to land, crouch to leave. Cast at Waymark to carry a build and nearby mounts.";
            default -> "Equip and cast in the world.";
        };
        if (page == 3) return switch(id) {
            case 0,3 -> "Aim at a table. Hotbar slots 1–3 select a row. Crouch to pin it with Read Runes. Catalyst rerolls that row for one offhand amethyst shard.";
            case 1 -> "Hold a book. This consumes the enchanted book for XP.";
            case 27 -> "Hold an enchanted book. Spend one lapis to read the first rune, or crouch for the last.";
            case 2 -> "Keep equipped to flag cursed trades in red. Cast to inspect a held item.";
            case 4 -> "Put a named item in your offhand to copy its name onto your held gear.";
            case 5 -> "Aim at a chiseled shelf. Hold enchanted gear to filter the library, or use an empty hand for all books.";
            case 10 -> "Hold one plain book to store up to nine enchanted books. Crouch with empty offhand to withdraw the last one.";
            case 20 -> "Hold a book to read your linked library, or a Folio to read its contents. Check chat.";
            case 6 -> "Aim at a lectern with identical enchanted books in both hands. The offhand copy is consumed.";
            case 7 -> "Aim at a lantern or redstone lamp. One level adds five shelves to tables within four blocks for one minute.";
            case 9 -> "Exchange a curse on your held item for a random compatible enchantment.";
            case 11 -> "Give one level to a nearby crouching player.";
            case 12 -> "Hold gear or an enchanted book. Protect the first non-curse rune at the next grindstone, or crouch for the last. Top input takes priority.";
            case 13 -> "Hold gear and one blank book in your offhand. Extracts the first enchantment, or the last if crouching.";
            case 14 -> "Hold a tool and an enchanted book in your offhand. The book becomes a spare loadout. Crouch and swap hands to switch.";
            case 17 -> "Arm a socketed tool and start mining within 30 seconds to switch loadouts.";
            case 28 -> "Aim at a lectern holding both unchanged results of your most recent binding. Use before mining, attacking or interacting.";
            case 15 -> "Hold unsocketed gear and an offhand enchanted book. First bind marks Heritage gear. Aim at a lectern to swap the rune and recover the old one for free.";
            case 16 -> "Aim at a chiseled shelf to return a loose enchanted book to a free slot.";
            case 19 -> "Aim at a lectern with an empty hand for Haste II or spend a beneficial potion. One loaded lectern grants its effect within 8 blocks.";
            case 18 -> "For 45s, enchantments shared by your main hand and armour gain one level. Try Unbreaking on a pick and helmet.";
            case 21 -> "Match enchantments across both hands and armour for 15s. Each shared rune gains one level.";
            case 29 -> "Put one amethyst shard in your offhand. Match a tool rune with armour, then switch hotbar slots to a tool with that rune to spend the shard for a 15s boost.";
            case 22 -> "Hold an enchanted tool. Break it in the next minute to recover XP.";
            case 23 -> "Bind an incompatible pair to held gear, marking it as Heritage. Cast again at an enchanting table with a Nether Star to cycle eligible pairs.";
            case 25 -> "Gather within 24 blocks. Stand for Sharpness + Smite or crouch for Protection + Fire Protection. Lasts until dawn.";
            case 24 -> "Spend 10 levels to double equipped enchantments for 45 seconds. Recharges in five minutes.";
            default -> "Gather within 24 blocks. Triple enchantments for 90 seconds, prevent wear and shoot a bow even with no arrows.";
        };
        String key = Powers.treeName(page) + id;
        return switch(key) {
            case "Archer0" -> "Shoot to paint a glowing trail for 30 seconds. Hits mark enemies for one minute.";
            case "Archer5" -> "Hit two enemies with arrows. Shoot through the gap between them to tether them for five seconds.";
            case "Archer9" -> "Hit a mob to mark it. Your next arrow curves toward that target. Existing marks work too.";
            case "Archer1" -> "Shoot a block within 1.6 blocks of an enemy to pin it for two seconds.";
            case "Archer2" -> "Double crouch within 0.7s. Your last six arrows return through walls and hit enemies on their way back.";
            case "Archer10" -> "Arm before using Brambles. Double crouch while a mob is pinned. Each arrow returning through it sprays three fragments.";
            case "Archer3" -> "Fully draw a bow. Jump as you release. Hold left to dash left, otherwise dash right.";
            case "Archer4" -> "Ring a bell by hand or with an arrow to reveal enemies within 24 blocks for ten seconds.";
            case "Archer6" -> "Shoot a surface. Light the impact for one minute. Crouch within three blocks to retrieve and recharge.";
            case "Archer7" -> "Fire at the ground underfoot to launch yourself and float down.";
            case "Archer8" -> "Hold a fully drawn bow as you fall to glide for three seconds.";
            case "Archer11" -> "Glide with an elytra or Slow Falling. Catch an incoming arrow, snowball, fireball, shulker bullet or wind charge and fire back.";
            case "Archer12" -> "Jump as you release a full draw. Allies crossing your takeoff spot in the next four seconds launch upward.";
            case "Archer13" -> "Shoot a wall. Hold crouch to see back from the eye and fire your next shot from it.";
            case "Archer16" -> "Shoot two walls. Hold crouch to aim through one eye. Release and crouch again to switch.";
            case "Archer15" -> "Shoot a wall. Hold crouch and fire through the eye. Each of two bounces doubles the arrow’s base damage.";
            case "Archer19" -> "Plant an eye with an arrow. Crouch and fire through it. Bounce a shot back into the eye to fire a duplicate.";
            case "Archer20" -> "Shoot a wall. Hold crouch to fire through the eye and blind enemies within six blocks of impact.";
            case "Archer17" -> "Aim at a perch. A bird gathers up to six of your grounded arrows within 24 blocks. Crouch to whistle them back.";
            case "Archer14" -> "Shoot up to three arrows into the ground. The birds they hatch dive at the next hostile mob you hit.";
            case "Archer18" -> "Aim into open sky. Shoot the bird to swap places. Draw a bow within four seconds to hover.";
            case "Archer21" -> "Aim at the landing spot. A bird lifts a small nearby enemy and drops it from eleven blocks above your mark.";
            case "Archer22" -> "Aim into open sky and shoot the bird. Tap your bow within four seconds for an instant full draw.";
            case "Archer23" -> "Arm, then draw a bow within 20 seconds. Hold for three seconds to fire through terrain. Releasing early cancels the beam.";
            case "Archer24" -> "Look at the ground to steer 60 spectral archers. Their arrows pierce cover in a 16-block radius.";
            case "Archer25" -> "Mark a visible block for 30s. Fire arrows to strike hostiles near the mark and enemies you personally marked, even through cover.";
            case "Archer26" -> "Ride a phantom with 100 spectral archers. Flock kills recruit archers. Look to steer and crouch to dismount.";
            case "Fighter0" -> "Arm, then raise your shield just before impact. Your next melee hit returns the damage blocked in the first 0.4s."; 
            case "Fighter1" -> "Hit an enemy while it draws a bow to interrupt the shot.";
            case "Fighter2" -> "Hold crouch to resist knockback during the next 15 seconds.";
            case "Fighter3" -> "Swing at empty air. Hold right to dodge right, otherwise dodge left.";
            case "Fighter4" -> "Raise your shield just before a skeleton arrow hits to stop its next shots for four seconds.";
            case "Fighter5" -> "Disable a shield with an axe to reveal and weaken enemies behind it.";
            case "Fighter6" -> "Kill a hostile mob, then raise your shield within five seconds to grant allies four extra hearts.";
            case "Fighter7" -> "Jump while facing a hostile mob within two blocks to leap over it.";
            case "Fighter9" -> "Land a critical hit to ring bells and stun raiders within 12 blocks.";
            case "Fighter10" -> "Face a blocking opponent within 12 blocks to pull them toward you.";
            case "Fighter17" -> "Sprint to carry one enemy. Land a charged hit first or bank momentum with Juggernaut to carry two."; 
            case "Fighter13" -> "Face the attack and cast. Arrows caught by the cyan wall charge your next hit on a hostile mob.";
            case "Fighter14" -> "Land three fully charged melee hits in 30 seconds. The third launches a surviving mob through the crowd behind it.";
            case "Fighter15" -> "Face a group and cast. Sprint through the orange wall to sweep enemies up to 24 blocks. Pin them against terrain.";
            case "Fighter16" -> "Cast just before enemies reach you. Two blue walls hold mobs between them for 12 seconds.";
            case "Fighter18" -> "Cast before falling. Land within 15 seconds. Each block fallen adds a ring of spikes, up to 32.";
            case "Fighter21" -> "Arm before a drop. Land at the edge of a cliff or stairs to send spikes down to enemies below.";
            case "Fighter22" -> "Land within 15 seconds to drag enemies up to 24 blocks away into your spikes.";
            case "Fighter19" -> "The magenta wall banks two arrows for a counter. Every third arrow flies back toward its shooter.";
            case "Fighter20" -> "Stand behind the green wall within eight blocks. Everyone in its shadow regenerates for 12 seconds.";
            case "Fighter23" -> "Stay close to allies. Absorb attacks for 15 seconds, then release the stored damage in a wave.";
            case "Paladin23" -> "Keep allies within 24 blocks. Lethal hits call iron golems and leave allies at one heart.";
            case "Paladin25" -> "Cast on open ground. Stay within 24 blocks of the citadel to block damage for a minute.";
            case "Assassin0" -> "Hit a hostile while sneaking. Release crouch, move away and crouch again within four seconds to return.";
            case "Assassin1" -> "Walk over leaves for silent steps and a burst of speed.";
            case "Assassin2" -> "Drop charcoal within 15 seconds. A smoke cloud clears nearby targets and hides you for three seconds.";
            case "Assassin4" -> "Jump or fall behind an enemy within four blocks to stun it for two seconds.";
            case "Assassin5" -> "Defeat a hostile with a melee strike while crouching or invisible. Your footsteps go silent for eight seconds.";
            case "Assassin8" -> "Hold crouch while airborne beside a wall to cling to it.";
            case "Assassin9" -> "Stand still in darkness to highlight patrols within 20 blocks.";
            case "Assassin10" -> "Drop charcoal, then crouch to blink to it before someone picks it up.";
            case "Assassin14" -> "Steal an effect from a nearby enemy. Your next three melee hits within 12 seconds apply it. Poison takes priority.";
            case "Assassin17" -> "Carry a glass bottle. Cast near a poisoned enemy to collect its remaining poison.";
            case "Assassin18" -> "Kill a poisoned enemy within 12 seconds to spread its effects to three nearby enemies. Cast near a living target to start.";
            case "Assassin21" -> "Kill a poisoned enemy within 12 seconds to grow a slowing patch. Undead are immune to poison.";
            case "Assassin22" -> "Turn a Venom Ink poison charge, bottled poison or your own poisoning into regeneration.";
            case "Assassin24" -> "Gather within 20 blocks of afflicted allies or enemies. Cast to spread their debuffs at triple strength.";
            case "Assassin25" -> "Strike from behind in darkness to echo the hit to other enemies in shadow within 64 blocks.";
            case "Mage18" -> "Freeze a hostile within 16 blocks. Aim spells into its shell for four seconds. They fire together when it shatters.";
            case "Mage22" -> "Freeze a hostile for four seconds. Its shell shatters and freezes another within eight blocks. Aim spells at either shell.";
            case "Mage14" -> "Catch the next projectile within 16 blocks. Crouch to lock your aim, then crouch again to launch it at double speed.";
            case "Mage17" -> "Catch up to six flying arrows for 15 seconds. Crouch to fire the stored arrows together toward your crosshair.";
            case "Mage13" -> "Aim at a hostile mob within 18 blocks. Cast again on its shrinking fuse to detonate early.";
            case "Mage15" -> "Blink through a burning mob. Crouch to chain up to four blinks. Struck decoys explode.";
            case "Mage16" -> "Blink through burning mobs. Crouch to chain. Smoke blinds and slows enemies at both ends.";
            case "Mage19" -> "Blink through a burning mob to reset its fuse to eight seconds and double the blast radius.";
            case "Mage20" -> "Link up to eight burning mobs nearby. Each takes half the damage suffered by the others.";
            case "Mage27" -> "Blink through a burning mob. Return to your ember and crouch within 15 seconds to repeat the blink.";
            case "Mage25" -> "Aim at the ground under a group of mobs. The three suns trap and burn enemies inside their triangle.";
            case "Bard4" -> "Play a lullaby to put nearby animals to sleep for eight seconds.";
            case "Bard2" -> "Hit on a drum beat for a half-damage echo. Listen for two beats per second.";
            case "Bard3" -> "Call a nearby tamed horse, donkey or mule that has no rider.";
            case "Bard5" -> "Jump and land on a beat to launch nearby enemies. Higher falls hit harder.";
            case "Bard18","Bard21" -> "Lead a line of hostiles. Aim and tap crouch on a beat to send them charging. Stampede knocks down enemies in their path.";
            case "Bard22" -> "Charm up to three enemies. They lure more mobs when the song ends.";
            case "Bard9" -> "Sing inside a cave. A gold wave traces connected walls, floors and ceilings within 18 blocks, fading to turquoise.";
            case "Bard17" -> "Interrupt each charging enemy within 12 blocks once over eight seconds. A hissing creeper loses its target for three seconds.";
            case "Bard0" -> "Replay the latest nearby world sound you heard. Mobs within 14 blocks of the sound path toward its source.";
            case "Bard6" -> "Aim at a jukebox after playing note blocks. Crouch to start playback. Cast while crouching to recall a saved score.";
            case "Bard13","Bard19" -> "Place tuned note blocks within six blocks. Mix instruments to gain speed, strength, regeneration and resistance.";
            case "Bard20" -> "Play two melodies together. The second now reaches every ally in the first melody’s range.";
            case "Bard15" -> "Save a first melody with Canon, then play new notes. Nearby allies carry the second melody.";
            case "Bard16" -> "Stand at least 12 blocks from other players and cast to summon a spectral accompanist.";
            case "Bard24" -> "Cast near a crowd of hostile mobs. They fight each other, then fly up on the final beat.";
            case "Bard26" -> "Lead nearby hostile mobs. They lunge on the beat and favour powerful targets. Recruits cannot hurt players.";
            case "Fighter24" -> "Cast on solid ground. Hold crouch on landing to chain up to five slams.";
            case "Fighter25" -> "Stay near allies to bank damage. Tap crouch to release a wave up to 100 blocks.";
            case "Fighter26" -> "Walk into a wall on foot. The tunnel shows the distance to a safe exit. Tap crouch on solid ground to stomp.";
            case "Mage0" -> "Cast a spell first. Store it on a block for 20 seconds. Tap the block with a stick or blaze rod, or crouch to release.";
            case "Mage2" -> "Cast a spell, then aim Relay at a redstone lamp. The lamp repeats the spell after one second.";
            case "Mage10" -> "Store your last spell on a campfire. Tap it twice with a stick or blaze rod, or crouch once per charge.";
            case "Mage26" -> "Pause nearby hostiles, their shots and your other cooldowns for 60 seconds. Spells repeat when time resumes.";
            case "Mage1" -> "Aim at an unlit campfire within 32 blocks.";
            case "Mage3" -> "Cool yourself instantly. Carry a glass bottle and a snowball to also extinguish allies within eight blocks.";
            case "Mage8" -> "Aim at fire or stand beside a burning mob. Put out the flames and vanish into steam for three seconds.";
            case "Mage11" -> "Hold a snowball to arm falling throws for 15 seconds. Steeper drops make larger impacts. Empty hand casts an instant frost burst.";
            case "Mage7" -> "Sprint at the water’s edge to freeze a path ahead of you.";
            case "Mage12" -> "Cast beside water. Break a tile you just froze to launch forward.";
            case "Mage28" -> "A chilled enemy trails blue ice. Slide over it to recover your last spell once. Crouch to stop sliding.";
            case "Mage5" -> "Drop raw iron, copper or gold nearby before casting.";
            case "Mage9" -> "Aim at a lantern to launch a bolt. Or cast while looking away, then shoot a lantern with an arrow within 15 seconds.";
            case "Mage23" -> "Aim at the ground. Surviving hostiles become living fuses for two seconds, then blast enemies within seven blocks.";
            case "Mage24" -> "Stop nearby hostiles and their shots for 12 seconds. Your spells repeat when time resumes.";
            case "Paladin2" -> "Block to charge a resistance ring around you.";
            case "Paladin4" -> "Raise your shield facing incoming arrows to send them back.";
            case "Paladin6" -> "Stand still to project a wide barrier in front of you.";
            case "Paladin8" -> "Sound the horn to draw attackers away from villagers within 24 blocks. Use Survival to draw their attacks.";
            case "Paladin7" -> "Watch for three seconds. Interrupt an evoker or illusioner casting at another player. Follow with Pursuit.";
            case "Paladin9" -> "Aim at the ground in a doorway to seal it against mobs.";
            case "Paladin12" -> "Move to the last caster you interrupted within 30 seconds.";
            case "Paladin14" -> "Block to brand attackers. Strike a hostile to discharge your brands.";
            case "Paladin15" -> "Catch incoming shots in your dome to give nearby allies absorption.";
            case "Paladin17" -> "Block a hostile hit to call lightning on the attacker.";
            case "Paladin18" -> "Strike after branding. Lightning jumps from foe to foe, clearing your shield cooldown with each jump.";
            case "Paladin22" -> "Strike after branding. Each brand draws in nearby foes. The bolt hits everyone within three blocks of a brand.";
            case "Paladin19" -> "Reflect incoming hostile projectiles, including fireballs.";
            case "Paladin20" -> "Each caught shot cleanses nearby allies.";
            case "Paladin21" -> "Block a hit to silence nearby spellcasters for three seconds.";
            case "Paladin0" -> "Bind to a nearby ally, then raise your shield to block their next ranged hit. Crouching allies take priority.";
            case "Paladin24" -> "Party hits chain lightning through visible hostiles and heal your bound ally. Cast Vow to choose them first.";
            case "Paladin26" -> "Look toward branded enemies to fly between them. Hold crouch to stop dashing while the storm keeps striking.";
            case "Paladin1" -> "Move in front of your bound ally. Use Vow to choose them first.";
            case "Paladin5" -> "Ask your ally to crouch within 24 blocks. Pull them to safety and grant fire resistance.";
            case "Paladin3" -> "Reveal hostiles targeting your bound ally.";
            case "Paladin10" -> "Sprint to speed up your bound ally within 24 blocks.";
            case "Paladin11" -> "Watch for a red flash as the next melee attack, projectile or spell threatens your bound ally.";
            case "Paladin13","Paladin16" -> "Both players crouch to swap places. You take their next hit. Lifeboat also extinguishes both players.";
            case "Paladin27" -> "Plant a rally point. Within 20 seconds, both crouch to pull your ally back to the marker.";
            case "Assassin16" -> "Survive one lethal hit with one heart, breaking your disguise. The daily limit is disabled for testing.";
            case "Assassin13","Assassin19" -> "Leave a decoy. Crouch to blink back and leave a second decoy. Mirror Gang doubles both groups.";
            case "Assassin15","Assassin20" -> "Defeat a hostile mob first. Mask Maker cycles your last two faces on crouch. Striking ends the disguise.";
            case "Druid5" -> "Follow the glowing bee to flowers within 12 blocks.";
            case "Druid11" -> "Call a fox to retrieve a loose item nearby. Leave the way back clear.";
            case "Druid16" -> "Call a wolf to carry an injured pet you own back to safety and heal it.";
            case "Druid0" -> "Crouch to bloom and heal nearby allies each second.";
            case "Druid4", "Druid29" -> "Aim at the foot of a cliff. Hold jump beside the vine to climb. Espalier also feeds climbers.";
            case "Druid10" -> "Break red or brown mushrooms to blind and slow enemies within six blocks.";
            case "Druid14" -> "Roots sprout beneath attackers. Hold jump beside a vine to climb out.";
            case "Druid17" -> "Protect nearby allies. Hostile mobs that hurt them take damage and get rooted.";
            case "Druid18" -> "Aim at enemies, then crouch within three blocks of golden fruit to heal and spread roots.";
            case "Druid21" -> "Hold fruit to bank healing for 30 seconds. Berries or melon store 3 hearts, apples or chorus fruit 4, golden apples 6.";
            case "Druid22" -> "Aim at a wall. Vines climb it and drag down enemies, including spiders.";
            case "Druid30" -> "Aim at the first root, then crouch facing ground 2–16 blocks away to join both roots. Allies can cross.";
            case "Druid2" -> "Walk into a tree trunk to climb. Crouch to stop.";
            case "Druid6" -> "Land on a moss block within 15 seconds to cancel fall damage.";
            case "Druid8" -> "Move beside flowers for a burst of speed.";
            case "Druid12" -> "Jump off leaves, then tap jump again in midair.";
            case "Druid13" -> "Become a wolf. Sprint and jump with your packmate, who echoes your hits.";
            case "Druid15" -> "Take parrot form. Tap jump to flap, hold forward to glide, then crouch to dive through an enemy and return as a wolf.";
            case "Druid19" -> "Crouch over a small hostile to lift it. Flap with jump. Crouch again to drop it.";
            case "Druid20" -> "Summon three spectral wolves. Nearby enemies take damage every second. Moon phase is unrestricted for testing.";
            case "Druid27" -> "Tap jump in parrot form to deflect incoming projectiles.";
            case "Druid28" -> "Strike as a wolf, crouch to take flight, release and crouch again over your mark to summon another wolf.";
            case "Druid23" -> "Hold jump to rise. Hold forward while airborne to fly where you look. Wolves pin nearby enemies.";
            case "Druid25" -> "Allies within 24 blocks gain a pack. Hold jump to rise and forward to fly. Crouch while flying into terrain to dive through.";
            case "Druid26" -> "Mark camps first. Allies crouch within 16 blocks when summoned to share camps. Turn at the trunk to choose. Crouch to travel or return.";
            case "Druid24" -> "Jump near the trunk to climb. Each nearby ally gets one golden apple. Enemies within 32 blocks are snared.";
            case "Cleric0" -> "Link to a nearby ally for eight seconds. Half of your incoming healing reaches them.";
            case "Cleric1" -> "Carry paper to bandage a nearby ally or yourself.";
            case "Cleric2" -> "Drink a potion within 20 seconds to heal the linked player.";
            case "Cleric3" -> "Walk to heal and leave light. Beacon Step returns to your first lit footprint.";
            case "Cleric4" -> "Reach an ally below two hearts and heal them.";
            case "Cleric5" -> "Aim at a campfire. It cleanses the first afflicted player nearby.";
            case "Cleric6" -> "The linked player passes healing to the first injured friend they approach.";
            case "Cleric7" -> "Return to the start of your last Pilgrim trail within 32 blocks.";
            case "Cleric9" -> "Link two nearby allies, or yourself and a friend. Crouching allies take priority.";
            case "Cleric11","Cleric17" -> "Walk to heal and leave light. Halo repels zombies. Dawnstep ignites nearby undead while moving.";
            case "Cleric13","Cleric20" -> "Aim at the ground. Spare healing fills the lamp. Lighthouse reaches through walls in rain.";
            case "Cleric14","Cleric22" -> "Heal an injured ally to mark nearby undead. Strike one to heal linked players or cleanse nearby allies.";
            case "Cleric15" -> "Aim at the ground. The lantern prevents one fatal hit within five blocks.";
            case "Cleric16" -> "Reclaim all healing left in your active lantern.";
            case "Cleric18","Cleric21" -> "Ring a bell within 20 seconds. Chimes repeats the healing wave at half strength.";
            case "Cleric19" -> "Protect a nearby ally against one fatal hit and grant absorption on rescue.";
            case "Cleric24","Cleric26" -> "Stay near injured allies. Actual healing calls down rays against nearby enemies.";
            case "Assassin26" -> "Clouds follow enemies, steal Strength and heal nearby allies. Stay within 64 blocks of marked enemies.";
            case "Assassin23" -> "Stay near ordinary hostile mobs. Executions extend the cast by a second, up to 30 seconds.";
            case "Druid1" -> "Aim at mature wheat, carrots, potatoes or beetroot.";
            case "Druid7" -> "Aim through a leaf canopy.";
            case "Druid9" -> "Aim at a planted sapling. Wait three seconds, then crouch nearby for an apple and sweet berries.";
            case "Bard23" -> "Record 8 seconds within 24 blocks. Hits, healing, spells and cleanses repeat 8 and 16 seconds later.";
            case "Bard25" -> "For 45 seconds, nearby hits, healing, spells and cleanses repeat four times. Stay within 24 blocks to be heard.";
            case "Cleric23","Cleric25" -> "Gather within 24 blocks. Dawn Chorus recalls allies to your active lantern or to you. Second Sunrise repeats rescues.";
            default -> "Cast near your target. Nearby players count as allies during this test.";
        };
    }
}
