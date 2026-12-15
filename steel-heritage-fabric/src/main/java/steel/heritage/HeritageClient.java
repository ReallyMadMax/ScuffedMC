package steel.heritage;

import java.nio.charset.StandardCharsets;
import java.util.HashMap;
import java.util.Map;
import java.util.UUID;

import net.fabricmc.api.ClientModInitializer;
import net.fabricmc.fabric.api.client.networking.v1.ClientConfigurationNetworking;
import net.fabricmc.fabric.api.client.networking.v1.ClientPlayConnectionEvents;
import net.fabricmc.fabric.api.client.networking.v1.ClientPlayNetworking;
import net.fabricmc.fabric.api.networking.v1.PayloadTypeRegistry;
import net.minecraft.network.FriendlyByteBuf;
import net.minecraft.network.chat.Component;
import net.minecraft.network.chat.FontDescription;
import net.minecraft.network.codec.StreamCodec;
import net.minecraft.network.protocol.common.custom.CustomPacketPayload;
import net.minecraft.resources.Identifier;

public final class HeritageClient implements ClientModInitializer {
    public static boolean hasCharacter() { return Powers.hasCharacter(); }
    public static boolean useWand(net.minecraft.world.item.ItemStack item) {
        if (!hasCharacter() || WandAppearance.read(item)==null) return false;
        Powers.useWand();
        return true;
    }
    public static boolean flooding() { return Powers.flooding(); }
    public static boolean glossaryEquipped() { return Powers.glossaryEquipped(); }
    public static void missedAttack() {
        if (Powers.footworkArmed()) ClientPlayNetworking.send(new Message("miss"));
    }
    private static final Map<UUID, Component> LABELS = new HashMap<>();
    private static final FontDescription ICONS = new FontDescription.Resource(Identifier.parse("steel_heritage:classes"));

    record Message(String text) implements CustomPacketPayload {
        static final Type<Message> TYPE = new Type<>(Identifier.parse("steel:heritage_v1"));
        // Steel's clientbound packet prefixes the string. The serverbound payload consumes the remaining bytes.
        static final StreamCodec<FriendlyByteBuf, Message> INCOMING = StreamCodec.of(
            (buf, msg) -> buf.writeUtf(msg.text), buf -> new Message(buf.readUtf(2048)));
        static final StreamCodec<FriendlyByteBuf, Message> OUTGOING = StreamCodec.of(
            (buf, msg) -> buf.writeBytes(msg.text.getBytes(StandardCharsets.UTF_8)),
            buf -> new Message(buf.readCharSequence(buf.readableBytes(), StandardCharsets.UTF_8).toString()));

        public Type<Message> type() { return TYPE; }
    }

    @Override
    public void onInitializeClient() {
        WandCatalog.register();
        Powers.init();
        PayloadTypeRegistry.serverboundPlay().register(Message.TYPE, Message.OUTGOING);
        PayloadTypeRegistry.clientboundConfiguration().register(Message.TYPE, Message.INCOMING);
        PayloadTypeRegistry.serverboundConfiguration().register(Message.TYPE, Message.OUTGOING);
        PayloadTypeRegistry.clientboundPlay().register(Message.TYPE, Message.INCOMING);
        ClientConfigurationNetworking.registerGlobalReceiver(Message.TYPE, (msg, context) -> {
            if (msg.text.equals("hello")) {
                context.responseSender().sendPacket(msg);
            } else if (msg.text.equals("choose")) {
                var client = context.client();
                client.execute(() -> client.gui.setScreen(new SelectionScreen(client.gui.screen(), context.responseSender())));
            }
        });
        ClientPlayNetworking.registerGlobalReceiver(Message.TYPE, (msg, context) -> {
            String[] parts = msg.text.split(" ");
            if (Powers.receive(parts)) return;
            if (parts.length != 3) return;
            int icon = Catalog.index(Catalog.CLASSES, parts[2]);
            if (icon < 0 || Catalog.index(Catalog.ANCESTRIES, parts[1]) < 0) return;
            UUID id;
            try {
                id = UUID.fromString(parts[0]);
            } catch (IllegalArgumentException invalid) {
                return;
            }
            var glyph = Component.literal(String.valueOf((char) ('A' + icon))).withStyle(style -> style.withFont(ICONS));
            LABELS.put(id, Component.empty().append(glyph).append(" " + parts[1]).withColor(0xEFC47D));
        });
        ClientPlayConnectionEvents.DISCONNECT.register((listener, client) -> { LABELS.clear(); Powers.clear(); });
    }

    public static Component label(UUID player) {
        return LABELS.get(player);
    }
}
