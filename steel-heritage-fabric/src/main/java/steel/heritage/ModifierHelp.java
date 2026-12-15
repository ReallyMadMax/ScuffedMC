package steel.heritage;

import java.util.List;
import java.util.Locale;
import net.minecraft.network.chat.Component;
import net.minecraft.core.component.DataComponents;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.world.item.ItemStack;

/** Shared by inventory tooltips, the creative catalog and Wandcraft. */
public record ModifierHelp(WandSocket rune, int rank, boolean sigil) {
    public static ModifierHelp tooltip(ItemStack stack) {
        if(stack.is(net.minecraft.world.item.Items.PAPER)){
            var data=stack.get(DataComponents.CUSTOM_DATA);
            if(data==null)return null;
            String raw=data.copyTag().getStringOr("ancestry_sigil_v1","");
            if(raw.length()>128 || !raw.contains("\"Rune\""))return null;
            try {
                var pair=com.google.gson.JsonParser.parseString(raw).getAsJsonArray();
                if(pair.size()!=2 || !pair.get(0).getAsJsonObject().has("Rune"))return null;
                var rune=WandSocket.valueOf(pair.get(0).getAsJsonObject().get("Rune").getAsString());
                var tier=ElementRune.Rank.valueOf(pair.get(1).getAsString().toUpperCase(Locale.ROOT));
                return new ModifierHelp(rune,tier.ordinal(),true);
            }catch(IllegalArgumentException|IllegalStateException|UnsupportedOperationException|com.google.gson.JsonParseException ignored){
                return null;
            }
        }
        if(!(net.minecraft.client.Minecraft.getInstance().gui.screen() instanceof WandScreen))return null;
        var rune=read(stack);
        return rune==null ? null : new ModifierHelp(rune,0,false);
    }

    public void describe(List<Component> lines,boolean advanced){
        if(sigil) lines.removeIf(c->c.getString().startsWith("Modifier slot · "));
        lines.add(1,Component.literal((sigil?"":"Wandcraft · ")+effect(rune)).withColor(0x92e8e2));
        lines.add(2,Component.literal(detail()).withColor(0xffda92));
        if(advanced && rank>0 && switch(rune){case Size, Power, Reach, Lasting -> false; default -> true;})
            lines.add(3,Component.literal("Shared rank bonus · +"+(rank*3)+"% spell power").withColor(0xababab));
    }

    private static String n(double value){
        return java.math.BigDecimal.valueOf(value).setScale(2,java.math.RoundingMode.HALF_UP)
                .stripTrailingZeros().toPlainString();
    }

    // Standalone stats before links, elemental affinity and the finished spell's power.
    // Match Steel's recipe/rarity.rs, recipe/extensions.rs and per-effect limits.
    private String detail(){
        double k=Math.pow(10,rank/7.0);
        return switch(rune){
            case Lingering -> n(4*k)+" s · 25% damage every 0.5 s · Link Lasting before it";
            case Channel -> "5 pulses/s · Mana paid per pulse · Familiar and timed triggers keep normal recovery";
            case Homing -> "8-block search · "+n(Math.min(100,22*k))+"% steering per tick";
            case Bounce -> "+1 ricochet per bolt";
            case Size -> "+"+n(50*k)+"% blast radius";
            case Swift -> "+"+n(.55*k)+" blocks per tick";
            case Reach -> "+"+n(50*k)+"% linked range";
            case Power -> "+"+n(35*k)+"% linked strength";
            case Haste -> "−"+n(Math.round(10*k)/20.0)+" s recovery · 0.4 s minimum";
            case Lasting -> "+"+n(50*k)+"% linked duration";
            case Fork -> "+1 bolt · +4 extra mana";
            case Magnet -> "+"+n(3*k)+" blocks of pickup range";
            case Mercy -> "No direct damage · Allies only";
            case Cleanse -> "Removes all harmful effects on impact";
            case Ward -> "Absorption I · 8 s base duration";
            case Mend -> n(2*k)+" base health restored";
            case Harvest -> "Haste II · 8 s base duration";
            case Repel -> "Outward push with a small upward lift";
            case Surge -> "+"+n(50*k)+"% damage · −25% range";
            case Focus -> "+"+n(50*k)+"% range · −25% radius";
            case Bloom -> "+"+n(50*k)+"% radius · −25% damage";
            case Thrift -> "−"+n(Math.min(100,25*k))+"% mana cost (min 1) · +25% recovery";
            case Scatter -> "+2 bolts · Double spread";
            case Sight -> "+"+n(25*k)+"% speed · Spread ÷ "+n(1+k);
            case Reverse -> "+"+n(50*k)+"% speed · Reverses aim";
            case Stasis -> "−50% speed · +"+n(50*k)+"% effect duration";
            case Overdrive -> "+"+n(35*k)+"% power · +6 extra mana";
            case Pierce -> "+1 target per bolt";
            case Relay -> "8-block base jump range";
            case Echo -> "0.6 s delay · "+n(50*k)+"% burst strength";
            case Split -> "3 sparks · "+n(30*k)+"% strength each · 5 blocks";
            case Dash -> n(Math.sqrt(k))+" forward impulse";
            case Blink -> "Up to "+n(8*k)+" blocks forward";
            case Ascension -> n(Math.sqrt(1.6*k))+" upward impulse";
            case Glide -> n(6*k)+" s of slow falling";
            case Grapple -> n(12*k)+" blocks of pull range";
            case Recoil -> n(1.1*k)+" backward impulse";
            case Exchange -> n(4*k)+"-block search radius";
            case Recall -> "Return after "+n(5*k)+" s";
            case Excavation -> n(Math.min(8,1.5*k))+"-block mining radius";
            case Cultivation -> n(Math.min(8,3*k))+"-block growth radius";
            case Irrigation -> n(Math.min(8,4*k))+"-block watering radius";
            case Transmutation -> n(Math.min(8,2*k))+"-block conversion radius";
            case Smelting -> n(Math.min(8,2*k))+"-block smelting radius";
            case Illumination -> n(30*k)+" s of light";
            case Absorption -> n(Math.min(8,3*k))+"-block drain radius";
            case Weathercall -> n(5*k)+"-block radius · Strikes every second";
            case Familiar -> n(3*k)+" base damage · 30 s lifetime"+(rank==7?" · 720 HP":"");
            case Sentinel -> n(4*k)+" base damage · Guards for 20 s";
            case Swarm -> Math.min(30,Math.round(3*k))+" spirits · 20 s lifetime";
            case Decoy -> "Distracts enemies for "+n(8*k)+" s";
            case Possession -> "Controls a mob for "+n(8*k)+" s";
            case Resurrection -> n(4*k)+" base damage · Revived for 20 s";
            case Totem -> n(4*k)+"-block radius · Pulses every second";
            case Inheritance -> "Familiars fire copies of your bolt";
            case Wall -> Math.min(48,Math.round(5*k))+" blocks wide · 3 blocks high";
            case Bridge -> Math.min(48,Math.round(8*k))+" blocks long";
            case Pillar -> Math.min(48,Math.round(5*k))+" blocks tall";
            case Dome -> Math.min(8,Math.round(3*k))+"-block dome radius";
            case Staircase -> Math.min(48,Math.round(5*k))+" steps";
            case Platform -> Math.round(3*k)+" blocks per side";
            case Cage -> "Traps for "+n(6*k)+" s";
            case Permanence -> "Survival cost · 1 glass per block";
            case Barrier -> n(6*k)+" damage shield";
            case Reflection -> n(25*(rank+1))+"% of ranged damage reflected";
            case Fortification -> n(Math.min(90,15*k))+"% damage reduction";
            case Thorns -> n(20*k)+"% damage returned to attackers";
            case Sanctuary -> "Heals every second for "+n(6*k)+" s";
            case Purification -> "Removes one effect every "+n(Math.round(60/k)/20.0)+" s";
            case Interception -> Math.round(k)+" projectile blocks per cast";
            case SecondWind -> "Restores "+n(Math.min(100,20*k))+"% max health once";
            case OnImpact -> "Delays movement until the bolt hits";
            case OnKill -> "10 s window to land a killing blow";
            case OnDamage -> "10 s window · Activates on incoming damage";
            case CriticalHealth -> "Activates at 25% health or less";
            case OnExpiration -> "10 s base delay · Scales with duration";
            case Proximity -> n(4*k)+"-block detection radius";
            case DelayedCast -> "Mana is spent when the timer starts";
            case Periodic -> "3 pulses · "+n(Math.round(60/k)/20.0)+" s apart";
            case Reservoir -> "+"+Math.round(40*k)+" maximum mana";
            case Wellspring -> "+"+Math.round(5*k)+" mana per second";
        };
    }

    static WandSocket read(ItemStack stack) {
        var key=BuiltInRegistries.ITEM.getKey(stack.getItem());
        if(!key.getNamespace().equals("minecraft"))return null;
        var data=stack.get(DataComponents.CUSTOM_DATA);
        String sigil=key.getPath().equals("paper") && data!=null
            ? data.copyTag().getStringOr("ancestry_sigil_v1","") : "";
        return WandSocket.ingredient(key.getPath(),sigil);
    }

    static String effect(WandSocket rune) {
        return switch(rune) {
            case Lingering -> "Leaves a damaging area where the spell hits.";
            case Channel -> "Hold use or the wand key to sustain an elemental beam.";
            case Homing -> "Steers bolts toward visible enemies ahead.";
            case Bounce -> "Lets bolts ricochet off a surface.";
            case Size -> "Widens the blast, Barrier, Reflection and other areas in any order.";
            case Swift -> "Makes bolts travel faster.";
            case Reach -> "Extends the linked effect’s range.";
            case Power -> "Boosts linked damage, healing or strength.";
            case Haste -> "Shortens recovery between casts.";
            case Lasting -> "Extends the linked effect’s duration.";
            case Fork -> "Fires additional bolts in a fan.";
            case Magnet -> "Pulls nearby drops toward you.";
            case Mercy -> "Targets players and disables hostile effects.";
            case Cleanse -> "Clears harmful status effects.";
            case Ward -> "Grants temporary absorption hearts.";
            case Mend -> "Restores health to players.";
            case Harvest -> "Grants Haste II for faster mining.";
            case Repel -> "Pushes enemies away from the burst.";
            case Surge -> "Increases damage at the cost of range.";
            case Focus -> "Increases range but shrinks the burst.";
            case Bloom -> "Widens the burst but reduces damage.";
            case Thrift -> "Costs less mana but takes longer to recover.";
            case Scatter -> "Widens the volley and reduces damage per bolt.";
            case Sight -> "Tightens the spread and speeds up bolts.";
            case Reverse -> "Fires a faster bolt behind you.";
            case Stasis -> "Slows bolts and extends timed effects.";
            case Overdrive -> "Spends extra mana for more power.";
            case Pierce -> "Passes through an additional target.";
            case Relay -> "Chains the bolt to another nearby enemy.";
            case Echo -> "Repeats the burst after a short delay.";
            case Split -> "Releases sparks in three directions.";
            case Dash -> "Propels you forward.";
            case Blink -> "Teleports you forward up to an obstacle.";
            case Ascension -> "Launches you upward.";
            case Glide -> "Slows your descent.";
            case Grapple -> "Pulls you toward the impact point.";
            case Recoil -> "Pushes you backward when you cast.";
            case Exchange -> "Swaps places with a nearby enemy.";
            case Recall -> "Returns you to your starting point after a delay.";
            case Excavation -> "Mines nearby blocks like an iron pickaxe.";
            case Cultivation -> "Grows nearby crops.";
            case Irrigation -> "Hydrates nearby farmland.";
            case Transmutation -> "Changes blocks based on the spell’s element.";
            case Smelting -> "Smelts excavated drops using furnace recipes.";
            case Illumination -> "Creates temporary light.";
            case Absorption -> "Hits water or lava on contact and drains it. Size works in any slot.";
            case Weathercall -> "Calls down repeated elemental strikes.";
            case Familiar -> "Summons an elemental companion to guard you.";
            case Sentinel -> "Summons a guardian at the impact point.";
            case Swarm -> "Summons a group of allied spirits.";
            case Decoy -> "Draws hostile mobs toward a decoy.";
            case Possession -> "Temporarily redirects a hostile mob.";
            case Resurrection -> "Raises a slain enemy as an ally.";
            case Totem -> "Pulses elemental blessings around a totem.";
            case Inheritance -> "Lets summons use your elemental burst.";
            case Wall -> "Raises a temporary glass wall. Spell hits can break it.";
            case Bridge -> "Builds a temporary glass bridge.";
            case Pillar -> "Raises a temporary glass pillar.";
            case Dome -> "Creates a glass dome. Spell hits can break it.";
            case Staircase -> "Raises stone stairs. Crouch-cast to start at your feet.";
            case Platform -> "Creates a temporary glass platform.";
            case Cage -> "Traps the target in a temporary cage.";
            case Permanence -> "Makes structures last. Costs glass in survival.";
            case Barrier -> "Fixed shield. Size adds cells, Power strengthens each. Dim cells are damaged.";
            case Reflection -> "Returns one frontal shot or one continuous channel. Size widens the mirror.";
            case Fortification -> "Armor follows you and reduces incoming damage.";
            case Thorns -> "Returns damage to hostile mobs and opposing players.";
            case Sanctuary -> "Periodically heals nearby players.";
            case Purification -> "Repeatedly cleanses nearby players.";
            case Interception -> "Spends a charge to stop an incoming projectile.";
            case SecondWind -> "Heals you once at a quarter health or less.";
            case OnImpact -> "Waits for a collision before triggering.";
            case OnKill -> "Casts when you defeat an enemy.";
            case OnDamage -> "Triggers when hit within ten seconds.";
            case CriticalHealth -> "Triggers at critical health within ten seconds.";
            case OnExpiration -> "Triggers when the spell duration ends.";
            case Proximity -> "Triggers when an enemy nears the casting point.";
            case DelayedCast -> "Waits two seconds before casting.";
            case Periodic -> "Repeats the spell in timed pulses.";
            case Reservoir -> "Raises the wand’s maximum mana.";
            case Wellspring -> "Restores mana faster.";
        };
    }
}
