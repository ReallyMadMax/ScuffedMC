package steel.heritage;

import java.util.Map;

// Design previews only. Character identity is the only gameplay data in protocol v1.
final class Catalog {
    record Entry(String name, String role, String perk, String description, String item, String effect, String training) {}
    record Bonus(String name, String description) {}

    static final Entry[] ANCESTRIES = {
        new Entry("Human", "Adaptable", "Well Rested", "+10% XP from mob kills for 5 minutes after sleeping.", "Wayfarer’s Compass", "Points to your bed, or to world spawn if you have no bed.", "Explore new chunks while holding it."),
        new Entry("Dwarf", "Stout", "Stoneborn", "+1 maximum heart and +15% mining speed on stone and ores. −5% sprint speed.", "Deepforge Pickaxe", "Mines stone and ores 10% faster than an iron pickaxe.", "Mine ores with it."),
        new Entry("Elf", "Keen-eyed", "Lightfoot", "+8% movement speed on grass, moss, and leaf blocks. −1 maximum heart.", "Leafstep Boots", "While worn, reduce fall damage by 15%.", "Travel over leaves or grass in these boots."),
        new Entry("Orc", "Powerful", "Heavy Hand", "+1 melee attack damage. +10% hunger drain while sprinting.", "Clan Axe", "The first hit on a full-health mob deals 1 extra damage.", "Defeat hostile mobs with this axe."),
        new Entry("Halfling", "Surefooted", "Soft Landing", "Take 25% less fall damage.", "Forager’s Satchel", "Stores up to 3 stacks of food in separate slots.", "Eat food from the satchel."),
        new Entry("Tiefling", "Infernal heritage", "Emberblood", "Take 20% less fire damage. Take 10% more damage from freezing.", "Ember Charm", "While carried, shortens burning by 2 seconds.", "Defeat hostile mobs in the Nether.")
    };
    // Class order matches the bitmap font.
    static final Entry[] CLASSES = {
        new Entry("Fighter", "Frontline", "Arms Training", "+10% melee damage. Shields lose 20% less durability when blocking.", "Ironbound Sword", "After blocking a hit, your next sword strike within 3 seconds deals 1 extra damage.", "Hit hostile mobs with the sword."),
        new Entry("Mage", "Spellcraft", "Spark", "Cast a short-range magical bolt. 12-second cooldown.", "Spark Wand", "Casting Spark with this wand extends its range by 3 blocks.", "Hit hostile mobs with Spark."),
        new Entry("Archer", "Ranged", "Steady Draw", "+15% damage with fully drawn bow shots.", "Hunter’s Bow", "Fully drawn shots have a 10% chance to return a normal arrow to your inventory.", "Hit mobs with this bow. Long shots earn more XP."),
        new Entry("Assassin", "Ambush", "Opening Strike", "The first melee hit after sneaking for 2 seconds deals +20% damage. 10-second cooldown.", "Shade Dagger", "Striking a mob from behind deals 15% extra damage.", "Land hits from behind with the dagger."),
        new Entry("Cleric", "Healing", "Mend", "Heal yourself or a nearby ally for 2 hearts. 45-second cooldown.", "Sun Amulet", "While carried, Mend restores half an extra heart.", "Restore missing health with Mend."),
        new Entry("Paladin", "Defense", "Ward", "After blocking a hit, nearby allies gain 1 absorption heart. 30-second cooldown.", "Oath Shield", "Block a hit to gain 1 absorption heart for 5 seconds. Recharges in 30 seconds.", "Block attacks with this shield."),
        new Entry("Druid", "Nature", "Grasping Roots", "Slow nearby hostile mobs for 3 seconds. 25-second cooldown.", "Grove Talisman", "While carried, increases the radius of Grasping Roots by 1 block.", "Catch hostile mobs in Grasping Roots."),
        new Entry("Bard", "Support", "Marching Song", "Give nearby allies +10% movement speed for 5 seconds. 30-second cooldown.", "Traveler’s Lute", "Playing Marching Song on this lute extends its range by 4 blocks.", "Boost nearby allies with Marching Song.")
    };
    static final Map<String, Bonus> PAIRINGS = Map.ofEntries(
        Map.entry("Dwarf/Fighter", new Bonus("Iron Stance", "After blocking a hit, take 25% less knockback for 3 seconds. 12-second cooldown.")),
        Map.entry("Dwarf/Mage", new Bonus("Rune Caster", "Spark deals 20% more damage while you stand on stone.")),
        Map.entry("Elf/Archer", new Bonus("Canopy Shot", "Fully drawn bow shots slow targets for 2 seconds while you stand on leaves. 12-second cooldown.")),
        Map.entry("Elf/Druid", new Bonus("Deep Roots", "Grasping Roots lasts 1 extra second while you stand on grass or moss.")),
        Map.entry("Orc/Fighter", new Bonus("Battle Roar", "A melee kill gives you +10% movement speed for 4 seconds. 20-second cooldown.")),
        Map.entry("Halfling/Assassin", new Bonus("Soft Step", "Landing without taking fall damage readies Opening Strike. 15-second cooldown.")),
        Map.entry("Tiefling/Mage", new Bonus("Cinder Bolt", "Spark also ignites the target for 2 seconds.")),
        Map.entry("Tiefling/Paladin", new Bonus("Cinder Ward", "Allies affected by Ward take 25% less fire damage for 4 seconds.")),
        Map.entry("Human/Bard", new Bonus("Rallying Verse", "Marching Song lasts 2 extra seconds for allies within 6 blocks."))
    );

    static int index(Entry[] entries, String name) {
        for (int i = 0; i < entries.length; i++) {
            if (entries[i].name().equals(name)) return i;
        }
        return -1;
    }
}
