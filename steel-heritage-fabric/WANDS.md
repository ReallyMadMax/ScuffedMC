# Ancestry wandcraft

[Project to-do list and Omega Unique plan](TODO.md)

Any class can weave a spell at a **crafting table**. Wands and staves can only be equipped and cast from the main hand. Right-click or press **V** to fire. Crouching while casting centers one burst on you. You can rebind “Cast held wand” in Controls. Your equipped talent still uses Y.

## Wand Crafting Bench

On the matching Ancestry playtest server, craft one bench at a regular crafting table. Leave all four corners empty.

| Left | Center | Right |
|---|---|---|
| | Amethyst shard | |
| Amethyst shard | Crafting table | Amethyst shard |
| | Amethyst shard | |

Place the bench with the gold wand facing you. Use it to open **Wandcraft** directly. Break it with an axe to take it with you.

## Wandcraft screen

Use the bench, or open a regular crafting table and choose **Wandcraft** above the grid. Choose one center handle. Use a stick for a plain wand, or use planks or a wood sigil directly for a specific wood. Put elements and modifiers in any open side socket. Hover over the result for costs and stats. **Preview** shows the binding animation without consuming ingredients. **Combine** picks up the finished item. Place it in your inventory. The Wand Crafting Bench only accepts Ancestry recipes. Use a regular crafting table for ordinary recipes.

**Reading the wand** — Hover over a [finished wand](clips/wand-hover-mixed.png) or the [bench result](clips/wand-hover-bench.png). Two columns show the actual ingredients, with each element’s rank first, such as **Mythic · Fire**. Read across each row. The eight segments below the ingredients show the slots used. A high-tier element may fill multiple segments. The wood, modifier effects, mana cost, damage, radius, range and recovery follow.

**Editing a wand** — Place a finished wand in the center of an empty crafting table, or shift-click it from your inventory in Wandcraft. The server moves its original handle, elements and modifiers into their saved slots. Take out, swap or reorder ingredients freely. Close the table to return the finished wand or staff automatically. A valid edit uses one of each ingredient and returns any extras. An unchanged item keeps its name and mana. To take it apart, remove the center handle before closing. Older recipes with both wood and a stick return both ingredients. Incomplete recipes return loose ingredients. New recipes still need **Combine**. Both the bench and a regular crafting table can open a wand.

The raised tiles ripple under the sockets. Each element animates its path into the central dial. For example, blaze powder sets the channel on fire, feathers send translucent gusts and spider eyes release green fumes. Modifiers send colored pulses. Upgraded sigils use their tier colors. Only elements color the crystal. Each occupied element slot contributes one share of the blend. A four-slot Fire rune and two-slot Air rune give two parts Fire to one part Air. The wand floats above the dial at up to three times its original size, scaled to fit the screen. Preview and Combine lift the tiles as the rings collapse and the dial releases a wave. Click to dismiss.

Place an element or modifier in any open socket on either arc. Drag a socket with an empty cursor to swap positions, including across the bench. Click without moving to pick up its contents. Drag a rune straight from the inventory or pick it up and click an empty socket. A mint outline means it fits. Red means the placement is unavailable.

Each side has four slots of capacity. The connections spread 32 degrees apart and recenter when the count changes. A Phoenix takes the whole side you choose. Large runes can move neighboring ingredients to the other side to make room. Its single frame shows the same 2×2 artwork as the inventory. The other four points can hold modifiers or additional elements within the recipe limits. Removing a rune restores the available sockets. Reopening Wandcraft resets cosmetic positions. The recipe keeps the order of occupied modifiers and elements.

The normal crafting view still accepts the same recipes. Use that view for making upgrade sigils.

| Top left | Top center | Top right |
|---|---|---|
| Element | Element | Element |
| Empty | Stick, planks or wood sigil | Modifier |
| Modifier | Modifier | Modifier |

Use up to **two elements** and fill any remaining sockets with modifiers. A handle with only modifiers can hold all eight, but fires no projectile and spends no mana. Divine must be the only element, including on older wands. It still accepts modifiers. Repeats of other elements count toward the two-element limit. To use a legacy three-element wand or staff, reopen it in the bench and remove one element. Empty sockets can be on either side. Hover over the result to preview the spell. Taking it spends one item from each occupied slot. The wand holds those exact items, including their ranks and custom names. The wand stores one spell and can be traded. Recovery is shared across your wands.

## Unique rune companions

[Watch the twelve close-ups beside their in-game wands](clips/voxel-familiars.mp4) · [Download individual videos](clips/individual-voxel-familiars.zip)

A four-slot Unique element replaces the crystal with a creature hovering freely above the wand or staff. The phoenix sweeps its wings and flicks its fiery tail. Cthulhu blinks and curls its tentacles. Each hydra neck sways independently, with the head following the bend. Each creature has its own moving highlights on details such as eyes, crystals and wing tips. With two Unique runes, the fork opens up and both familiars circle above the handle. The inlay keeps the blended color. Two Unique runes occupy all eight slots, leaving no room for the Familiar modifier. The orbit is cosmetic.

The client reads the original rune from the bound item's contents. The crafting preview and staff icon use frames rendered from the same joints as the held model. The 12 companions are sculpted in 3D independently of the inventory icons. Edit geometry in `tools/BakeFamiliars.java` and poses in `FamiliarMotion.java`, then run `./build.sh`. The build checks each model against its joint list.

The wand and staff handle textures use 32×32 material swatches and the held crystal uses 128×128. The table uses 144×320 wand bodies and 144×496 staff bodies, with the same proportions and socket locations as before.

## Wands and two-slot staffs

[Compare the silhouettes](clips/staff-bases.png) · [Watch the crafting table, hotbar and observer view](clips/staff-demo.mp4)

Dark oak, mangrove, crimson and warped bases bind as staffs at every wood rank. Dark oak has a straight shaft and high guard. Mangrove bends under an asymmetric hook, crimson has paired horns and warped has an S-shaped lower shaft. The other eight woods make one-slot wands. Wood rank and spell bonuses still use the original rules.

A staff occupies two neighboring slots in the same inventory or hotbar row. Put it in the left cell with space to its right. Either number key equips it. With a staff on 3–4 the wheel moves between 2, the staff and 5. Slots 8–9 wrap to 1. The right cell points to the same stack, so picking up or dropping a staff moves it exactly once.

The lower tray in Wandcraft expands for a staff. Take the result from either side. To edit it, put it back into either half of the empty tray or the center socket. Use the staff wood directly in the center. Staffs have the same eight-slot spell budget. Previously crafted wands keep their original shape and inventory size until rebound. Install the matching Steel server and Ancestry client together.

## Wand models

[Compare all 16 materials](clips/wand-materials.png) · [Watch the table and both players’ views](clips/wand-motion.mp4) · [View another player's wand](clips/wand-observer.png)

The twelve plank types and their wood sigils choose the body, wrapping and crystal setting. [View the higher-resolution crystal in hand and at the bench](clips/gem-closeup.mp4). The shaft inlay and the underlying crystal take the slot-weighted element blend. Each element gets a section of the crystal in recipe order from tip to grip. [Compare Common, Epic and Unique Fire](clips/fire-gem-grades.mp4). Common has fine fractures, Uncommon adds green, Rare has blue edges, and Epic has purple chevrons. [Compare Legendary Fire with Mythic Fire and Ice](clips/mythic-pulse.mp4). Legendary has three staggered sparkles. On Mythic, the inlays and surrounding glow pulse in the element’s color, with bright motes rising from the gem. The glow is visual and leaves world light levels unchanged. [Compare Mythic, Divine and Unique Fire in hand and at the table](clips/fire-tiers-verified.mp4). Divine replaces the crystal with a star, a rotating segmented halo and three orbiting lights. The first Divine rune colors the rays. Unique takes precedence and displays an animated familiar above the setting. Any element can pair with any wood. At the table, the wand and crystal rise and fall together. In either hand, the wand follows the player’s natural movement. The crystal spins in both views. The individual finishes use the actual ingredients stored inside the wand.

Iron, gold, diamond and netherite are visual samples. The extra netherite staff model can be previewed with the item model `steel_heritage:wand/netherite_staff`. With the Ancestry client and command permissions, use these in a test world to hold each finish. These sticks have no spell or gameplay bonuses. The two decimal RGB values control the gem and its lighter facets.

```mcfunction
/give @s stick[item_model="steel_heritage:wand/iron",custom_model_data={colors:[2137343,9424383]}]
/give @s stick[item_model="steel_heritage:wand/gold",custom_model_data={colors:[16736279,16756619]}]
/give @s stick[item_model="steel_heritage:wand/diamond",custom_model_data={colors:[8583935,12647679]}]
/give @s stick[item_model="steel_heritage:wand/netherite",custom_model_data={colors:[11487743,14132479]}]
```

[WandMaterial](src/main/java/steel/heritage/WandMaterial.java) defines the palettes and settings. [BakeWands](tools/BakeWands.java) builds the held models and animated preview from the same parts. Run `./build.sh` to regenerate both. The item textures under `build/classes/assets/steel_heritage/textures/item/` use separate base and crystal sheets. The matching GUI sheets live under `textures/gui/`.

### Modifier settings

Each socket carries its own animated mark. Click **Preview** to watch the modifiers charge the crystal. Equip the finished wand and press **V** to see the spell in flight and on impact.

[Watch the mounted repeater and arrow](clips/wand-placed.mp4) at the table, in hand and from another player's view. Echo sits flat against the shaft using Minecraft’s powered repeater model. Reach embeds a projectile in the side. Common Power uses a diamond. Homing uses a miniature target block.

[Watch the four faces turn in Wandcraft](clips/shaft-turn.gif). Each face of the shaft holds one modifier. Charms and marks fill the front, right, left and back in crafting order. Reach prefers the left, then the right, back and front. Each mount takes the next free face, including repeats. In hand, the mounts stay fixed to the wood and effects continue to play on all sides. The crystal and its orbiting modifiers have separate paths.

| Placement | Modifiers |
| --- | --- |
| Marks around the shaft | Echo, Size, Fork, Mercy, Cleanse, Ward, Mend, Harvest, Repel, Thrift, Sight |
| Embedded in the side | Reach |
| Rotates with the crystal | Power, Haste, Surge, Focus, Overdrive, Pierce |
| Circles the gem | Homing, Blink, Familiar |
| Pinned beneath the crystal | Glide, Recoil, Cultivation, Weathercall, Possession, Resurrection, Totem, Reflection, Second Wind, Periodic, Lingering |
| Small sparks near the gem | Swift, Lasting, Magnet, Bloom, Scatter, Reverse, Split |
| Traces a figure eight | Stasis, Relay |
| Bounces between the prongs | Bounce |

[WandSocket](src/main/java/steel/heritage/WandSocket.java) defines the symbols and paths. The enamel marks share the `wand_sockets.png` sheet. The thirteen item mounts use their ingredient textures at every grade.

## Wand capacity

Elements and modifiers share an eight-point budget. The center handle costs nothing. Each modifier costs one point. Raw elements and Common through Epic element runes use one slot each. Legendary, Mythic and Divine runes use two. Unique runes use four. Counts are per ingredient, regardless of stack size.

For example, a Unique Phoenix (4), Legendary Air (2), cherry wood (0), Power (1) and Bounce (1) fill all eight slots. The meter above the inventory previews your total while you hover with an item. Wandcraft rejects over-budget drops. If the normal crafting view already contains an over-budget recipe, remove an item to get back within the limit.

## Lingering

Use **Dragon’s Breath** to leave the spell at the point of impact. After the initial hit, the field deals 25% of impact damage every half second to eligible targets in sight and in range. Walking out stops the pulses. The field checks for new targets each time. Mercy disables hostile fields.

Place **Lasting** (lapis lazuli) immediately before **Lingering** to extend the common field from four to six seconds. Channel refreshes the timer when it hits the same point again. Damage pulses do not repeat mining, knockback or status effects.

Lingering fields have a continuous sound at the impact point. Moving effects pulse as their animation repeats. Solid formations pulse once a second. The sound fades out when the field expires.

## Channel

Add an **End Rod** to a modifier socket. Hold right-click or the wand key (default **V**) to send a continuous beam along your aim. Release to stop. Each element gives the beam its own color and motion. Each of the 66 distinct element pairs has its own combination effect. Fire with Water or Ice produces white steam. Water droplets travel toward the target, and lightning arcs connect moving drops. Fire with Light launches individual suns that keep flying after release until contact or maximum range.

Reach adds 12 blocks per Common arrow to the standard 24-block beam, from any modifier socket. Gunpowder increases beam width, hit detection and compatible impact areas. Excavation mines the block under the beam on each pulse within range. A bounce applies contact effects and spends only the remaining range. Blocks and targets stop the beam unless a modifier redirects it.

The server checks aim and mana five times per second. Each pulse costs one fifth of the normal cost rounded up, with a minimum of three mana. A basic single-element Channel wand costs four mana per pulse. Holding at zero mana resumes when enough has regenerated. Crouching casts a single local burst. Familiar and timed trigger bindings keep their normal activation and recovery.

## Mana

Open [Ancestry • Wands and Staffs](clips/wand-catalog.png) for 31 ready-to-cast items. The last five are Fire with Channel, Reservoir, Wellspring, both together, and Earth with Mercy and Mend. Use **V** to fire or **Crouch + V** for a local burst. Mercy spends mana and deals zero damage. **Elements and Woods** holds 193 ingredients and **Spell Modifiers** holds 640. JEI indexes all three tabs.

[Watch the XP bar switch to mana during combat](clips/mana-xp.mp4).

Wands start with **100 mana** and staffs with **160 mana**. Both recover **10 mana per second** at normal speed. Mana Reservoir increases capacity by 40 at Common and 400 at Unique. Mana Wellspring increases regeneration by 5 per second at Common and 50 per second at Unique. Both use the eight-tier multiplier and can be combined. Mana and recovery stay with the individual item while it is unequipped, moved, traded or saved during the same server session. A fresh binding or a server restart gives the item a full charge.

Select a wand or staff to show mana in the XP bar. The light blue section shows the next cast’s cost. The white tick marks the amount that would remain. If mana is low, a pink tick shows the charge required to cast again. The green XP level stays visible, and switching away restores normal XP progress. A number on the hotbar icon counts down the remaining recovery in seconds. A rejected cast spends nothing.

A basic one-element oak wand costs 11 mana and recovers for 1.1 seconds, enough to refill between casts. Adding redstone, a repeater, a firework star and a fire charge raises the cost to 53 with a 1.4 second recovery. Only 14 mana regenerates in that time.

A cast costs 6 mana plus 5 per element and 6 per modifier. Fork adds another 4 per extra bolt. Scatter, Starburst, Aftershock and Overdrive each add another 6. Each rarity step above Common adds 1 mana per ingredient. Apply Thrift, round up and keep the final cost between 1 and 100 mana. Secondary bursts are included in the previewed price. Crouching pays the same price for a single burst without flight effects.

## Element runes

In the regular 3×3 crafting table, place an [element ingredient](#elements) in the center with an amethyst shard on either side. Put the catalyst directly above it. Leave all other cells empty. You can still use raw ingredients in wand recipes. Obsidian gives Void. Gold ingots still give Divine magic directly, separate from the Divine rune tier.

| Element tier | Catalyst | Player inventory | Base impact (HP) | Duration and impulse | Extra mana |
|---|---|---|---:|---:|---:|
| Common | Leave empty | 1×1 | 4 | 1.000× | 0 |
| Uncommon | Emerald | 1×1 | 5 | 1.389× | 1 |
| Rare | Diamond | 1×1 | 7 | 1.931× | 2 |
| Epic | Echo shard | 1×1 | 10 | 2.683× | 3 |
| Legendary | Gold block | 2×1 | 15 | 3.728× | 4 |
| Mythic | Netherite ingot | 2×1 | 22 | 5.179× | 5 |
| Divine | Nether star | 2×1 | 24 | 7.197× | 6 |
| Unique | Netherite block | 2×2 | 26 | 10.000× | 7 |

Base impact is the damage from a single rune before wood, modifiers, matchups, defenses and secondary effects. Two runes deal their average base impact plus one third, including matching elements. Common Ice and Mythic Fire average 13 HP and deal 17.33 HP together. A linked Power booster affects only its target rune’s share.

Timed effects and impulse use each rune’s own multiplier of `10^(tier index / 7)`. Tick durations round down and knockback still respects the movement limit. Raw gold ingots grant the separate Divine element at Common strength. Rebind older wands at the bench to refresh their printed damage.

Grab a large rune or staff by any square. The same square stays under the cursor when you place it. The whole item must fit without overlapping anything else. Two-wide runes fit in the hotbar. Unique runes require two rows of main storage. Each rune uses one recipe input, replaces the corresponding number of sockets on the platform and is consumed once. Chests use compact icons.

[Survival inventory](clips/runes-survival.png) · [Binding Fire, Air and Void](clips/rune-wand.png) · [Sprite sheet](src/main/resources/assets/steel_heritage/textures/gui/element_runes.png) · [Sprite rectangles and inventory dimensions](src/main/resources/assets/steel_heritage/textures/gui/element_runes.json)

To rebuild the atlas from the original 1344×756 chart, source `../steel-env.sh` and run `java tools/PackRunes.java "/path/to/chart.jpeg"` from the Fabric project. The atlas uses 12 columns and 8 rows of 96-pixel cells. JSON keys follow `tier/element`. Each rectangle is in pixels, with `columns` and `rows` measured in inventory slots.

## Upgrade wood or a modifier

Use the same table. Place a **raw plank or modifier ingredient in the center**, an amethyst shard on either side and a catalyst immediately above. Leave all other squares empty. Take the colored paper sigil and use it in place of that ingredient in a wand recipe. Pick the tier directly. Upgrades consume the material and catalyst.

| Tier | Color | Catalyst | Bonus multiplier | Added spell power |
|---|---|---|---:|---:|
| Common | White | Use raw ingredient | 1.000× | 0% |
| Uncommon | Green | Emerald | 1.389× | 3% |
| Rare | Blue | Diamond | 1.931× | 6% |
| Epic | Purple | Echo shard | 2.683× | 9% |
| Legendary | Gold | Gold block | 3.728× | 12% |
| Mythic | Pink | Netherite ingot | 5.179× | 15% |
| Divine | Cyan | Nether star | 7.197× | 18% |
| Unique | Pale gold | Netherite block | 10.000× | 21% |

[Watch all eight ranks on modifiers, wood and wands](clips/eight-ranks.mp4). Common keeps the plain sprite. Uncommon and Rare add green glints and blue flashes. Epic has purple trails. Legendary has a gold sweep and three sparkles. Mythic adds a pink flame ring. Divine has crossed cyan orbits with four moving stars and pulsing gold diamonds. Unique has wings and a jeweled crown.

Except for Reflection, the multiplier is `10^(tier index / 7)`, from Common at index 0 to Unique at index 7. Each step multiplies the bonus by about 1.389. Calculations use full precision. The shared power column excludes directional boosters.

The multiplier applies to scalable bonuses such as extra range, healing and damage. Penalties and counts such as bounces stay fixed. Upgraded wood and modifiers other than directional boosters also contribute to a shared power bonus for damage, healing, force and effect duration. A wand's name uses the wood color. Each modifier keeps its own tier.

## Try these first

**Stormglass** uses prismarine crystals and a copper ingot across the top. Put mangrove planks in the center and a target block to the right. Finish with gunpowder, nether quartz and a slimeball. Two seeking bolts pull enemies inward and discharge through a wide area. [Watch from another player's view](clips/testing-ancestry-storm-wand.mp4).

**Miner’s dawn** uses a gold ingot on top. Put cherry planks in the center and honeycomb to the right. Finish with a shield, milk bucket and bone meal. Crouch and cast to heal nearby players, clear harmful effects and grant absorption, night vision and mining haste. The full milk bucket stays inside the wand until you remove it at the table.

**Steam veil** uses blaze powder and prismarine crystals with bamboo planks in the center. Bounce the spell off a wall to blind hostiles around a corner. Players within the burst gain fire resistance and water breathing.

**Meteor shower** combines Lightning and Cosmic on cherry wood. Add Surge, Scatter, Starburst and Aftershock. Three projectiles spread out, each releases three sparks and each original landing bursts again.

**Medic’s relay** uses Divine with Mercy, Homing, Relay and Aftershock. Aim toward two friends. The first hit heals, the bolt turns toward the other player and the last impact repeats.

## Elements

You hear the spell launch and see its trail in flight. Elemental animations and modifier glyphs appear at impact. Crouch-casting places the impact at your feet. Defensive and utility self-casts show their shield, structure or support glyph. The full elemental burst plays when the cast damages a target. Mercy suppresses the damaging burst. Sanctuary and Purification keep their circles between pulses. Each element has three launch and three impact sounds. Fused spells blend their elements and play at most one extra modifier accent per impact.

Offensive spells affect hostile mobs and, when PvP is enabled, opposing players. Beneficial effects go to the caster and friendly players. Add Mercy (honeycomb) to cast friendly spells on other players. Repeating an element raises base damage. Repeated status effects follow normal effect stacking rules.

| Ingredient | Element | Hostiles | Players |
|---|---|---|---|
| Blaze powder | Fire | Ignite | Fire resistance |
| Snowball | Ice | Slow | Speed |
| Flint | Earth | Weaken | Resistance |
| Copper ingot | Lightning | Briefly slow to a crawl | Haste |
| Amethyst shard | Cosmic | Pull inward | Jump boost |
| Obsidian | Void | Pull inward and slow | Remove blindness |
| Ink sac | Dark | Blind | Invisibility |
| Glowstone dust | Light | Reveal | Night vision |
| Gold ingot | Divine | Prolonged weakness | Heal |
| Prismarine crystals | Water | Extinguish and push | Extinguish and breathe underwater |
| Feather | Air | Lift | Slow falling |
| Wheat seeds | Nature | Prolonged slow | Regeneration |
| Spider eye | Venom | Poison | Remove poison |

Each client picks a visual seed per impact. Repeated casts vary in shape, layout and movement, including single or twin funnels for Air and Fire + Air. Paired elements share a seed to keep related effects together. This does not change damage, area, timing or mana cost.

**Fire, Lightning, Light and Divine** brighten nearby blocks from the impact outward. The glow retreats toward the impact as the animation ends.

**Dark** opens a black hole and temporarily dims nearby terrain, including light from glowstone and the sky. The darkness spreads from the impact, contracts as the core closes and takes priority when paired with a luminous element. This is a client visual effect, so light sources stay intact and server light levels are unchanged. **Void** opens a single jagged violet tear with Minecraft’s End portal shader inside. With Iris shaders active, a view-dependent starfield fills the opening instead. The wider the tear, the farther and more strongly it dims nearby terrain. Normal light returns as the seam closes.

**Water + Lightning** arcs to visible hostiles within 1.75 times the listed radius. **Water + Fire** trades ignition for blinding steam.

## Elemental affinities

Click **?** between **Combine** and **Preview** in Wandcraft. With two elements in the grid, both runes are outlined in gold. The chart averages different elements against each defense. Matching elements show one gold rune and an x2 label, with twice the usual bonuses and penalties. Equal and opposite bonuses cancel. Hover over any rune to see the exact combined percentage, including neutral results. With one or no elements, the wheel starts on the equipped element or Fire. Hover to preview another element or click to keep it selected. The percentages show how much more or less damage that element deals against the listed defenses. Divine sits in the center and always has a neutral matchup. Click **Back** or press Escape to return to the same recipe.

[Interactive affinity wheel](clips/affinity-wheel.html) · [Star chart](clips/affinity-wheel.png) · [Matchup chart](clips/elemental-affinities.png) · [Mixed wand calculator](clips/elemental-affinities.html) · [Full matrix](clips/elemental-affinities.csv)

Divine deals and receives neutral elemental damage against every element. Its Sanctuary modifier bonus is unchanged. Void deals and takes 30% more damage against every other element except Divine. Void against Void is neutral. Double Void makes that bonus 60% in both directions. The other matchups retain their original major (±30%) and minor (±15%) bonuses and penalties. Unlisted matchups are neutral.

Each attack socket faces each defense socket. Average all pairs, including neutral results. If either wand has two identical elements, double the result once per matchup. Fire + Fire gains 60% against Nature and loses 60% against Water, even against Water + Water. Neutral matchups stay neutral. A Water + Nature bolt into Fire averages +30% and −30% for a neutral hit. Rarity still changes the underlying stats.

- A bolt that crosses a fixed Barrier spends its elemental damage against that panel. Only the unabsorbed fraction continues. The target’s active Fortification or Second Wind sets the matchup for a direct hit. Ward supplies the defense if no other guard applies. Ordinary mob damage and physical projectiles have no elemental type.
- Reflection scales the usual return from the original hit by the opposite percentage. Interception adjusts its three-block radius in the same direction. Against Water, a Fire interception reaches 2.1 blocks. Against Nature it reaches 3.9.
- Temporary Wall and Dome panels inherit all cast elements. Their matchup adjusts both damage and remaining life. A major advantage cuts 3.6 seconds from the struck panel’s life and a minor advantage cuts 1.8. A double element doubles those adjustments. Resistance adds time up to 15.6 seconds from placement, or 19.2 seconds when either wand has a double. Ice cover resists Fire by 15% (30% with a double), an exception to the direct combat chart. Ordinary and permanent glass take neutral damage.
- Each equipped element boosts its signature modifier’s effect by 15%. The bonus applies once per matching modifier even with repeated gems. It preserves rarity multipliers, tradeoffs and directional links. Look for the element and +15% on the crafted wand. Lightning extends Relay's jump from 8 to 9.2 blocks, Water increases Common Barrier from 6 to 6.9 HP, Fire boosts Starburst spark damage and Earth boosts Mend healing.

To refresh the chart, matrix and calculator after editing the server's wand/affinity.rs, run `python3 tools/affinity_chart.py` from the client project.

## World effects

Block impacts follow the struck face. Spells grow out of walls and down from ceilings. The orientation applies to the visual effect, including its perimeter, modifier marks and aftershocks. Damage, terrain edits and the bolt path still use the original spell rules.

All 66 distinct pairs of the 12 mixable elements have custom impact animations. Divine is a neutral solo element. Swapping the ingredients preserves the effect. Each cast varies the shapes or paths, with a stable seed throughout its animation. Two copies of the same element enhance its base effect and widen its visible Channel beam. The extra visuals do not expand the hitbox.

| Example | Motion |
|---|---|
| Ice | A fan of tilted ice shards erupts from the surface |
| Nature | Thorny vines sprout and curl outward |
| Divine | One of three swords falls into the impact point under a rotating halo |
| Earth + Light | A cluster of amethyst crystals grows outwards |
| Earth + Void | Three tilted portal discs split a single boulder into four sections |
| Air + Nature | Pink petals drift in the breeze |
| Nature + Void | Thorny vines enclose a single rift |
| Ice + Dark | Black ice bursts into fragments |
| Ice + Void | A still crown of ice encircles the portal |
| Air + Dark | Opposing funnels feed the black hole from above and below |
| Water + Dark | A whirlpool spirals into the core |
| Light + Dark | Two black moons cross opposite sides of the sun along paths fixed at impact |
| Earth + Ice | A single stepped iceberg rises from the hit face and breaks into chips as it recedes |
| Ice + Lightning | A bolt shatters a rising iceberg into flying chips |
| Fire | Nine patches of 3D ground fire shed embers and burn out together |
| Water | A shower of voxel drops splashes outward and leaves expanding ripples |
| Air | Five layers of wind form a rising funnel with flecks circling through it |
| Fire + Air | The wind draws ground fires inward, lifts them and ignites the funnel from base to rim |
| Fire + Water | Voxel droplets extinguish animated 3D ground fires, releasing splashes and rising clusters of steam |
| Fire + Cosmic | Three planets orbit a miniature sun |
| Fire + Nature | A rose fires arcs of flame from the blossom |
| Earth + Air | Wind lifts tumbling stones into a dust devil |
| Water + Void | Water flows between two starry openings |

The impact renderer mixes voxel geometry with textured particle quads. Rings and wind arcs can tilt in world space. Shards, flames and other small silhouettes face the viewer. Run `java tools/BakeSpellShapes.java` from the mod root to regenerate the particle textures after editing their formulas.

## Directional bonuses

**Local playtest change** — Gunpowder (Size) widens the blast for every element from any modifier socket. A 2.5-block blast reaches 3.75 blocks at Common and 15 at Unique. Every compatible modifier gets the same Size bonus, even before Gunpowder or separated by other modifiers. Consecutive Size modifiers amplify one another, so two Common copies give +75% in total. Excavation still uses its own mining radius and block limits. Each impact that breaks blocks plays one explosion. A miss stays quiet.

Read modifiers from top to bottom on the left, then top to bottom on the right. Skip empty sockets, wood and elements. Each arrow previews one target. Size applies to every compatible area regardless of which one the arrow shows. The final link targets the primary element. A Phoenix keeps priority on either side. Hover an arrow to see the exact target. Drag to change the order before combining. In the normal grid, the middle-right slot comes first, then the bottom row from left to right.

Hover over the arrow to highlight its target. A violet arrow needs a complete recipe. Mint means the bonus applies, with the old value crossed out and the new value in green. A muted red arrow means the target has no matching stat. Reorder it or remove the booster to avoid spending mana for no benefit.

| Booster | Element target | Modifier targets |
|---|---|---|
| Reach | Impact radius | Swift or Focus flight distance, Homing search radius, Starburst spark travel, Loot magnet pickup bonus |
| Size | Entire blast | Loot magnet pickup bonus and compatible area effects such as Excavation |
| Power | That element’s share of direct damage | Mend healing, Aftershock repeat strength, Starburst spark strength |
| Lasting | Timed effects of that element | Lingering, Ward, Mining haste or summon duration |

Identical consecutive boosters amplify the next booster’s percentage. Common Reach gives +50%, so two in sequence make the second give +75%. Unique Reach gives +500%, taking a 2.5-block radius to 15 blocks. Unique Power gives +350%. A common Reach turns 24 blocks of flight into 36 on Swift, or 36 into 54 with spruce wood. Each booster still costs one slot and its usual mana. Its rarity improves the local percentage without adding shared power. Previously crafted wands retain their original bonuses until rebound.

## Modifiers

Hover over a modifier sigil to see its effect and standalone stats at that rank. The numbers below describe Common ingredients. Links, elemental affinities and the finished spell can change the result. Advanced tooltips (F3 + H) also show the shared spell power bonus for eligible ranks. Each rank above Common contributes 3%, up to 21% at Unique. Power, Reach, Size and Lasting boost their linked target instead.

| Ingredient | Effect |
|---|---|
| Target block | Homing steers toward a visible target ahead |
| Slimeball | Bounce adds one reflection |
| Gunpowder | Size adds 50% to the blast and all compatible area effects in any order |
| Sugar | Swift speeds up the bolt |
| Arrow | Reach adds 50% to the linked range |
| Diamond | Power adds 35% to the linked damage, healing or secondary strength |
| Redstone | Quick cast shortens recovery |
| Lapis lazuli | Lasting adds 50% to the linked duration |
| Dragon’s breath | Lingering leaves a damaging area at impact for 4 seconds |
| Nether quartz | Fork adds a bolt and reduces damage per bolt |
| Iron ingot | Loot magnet draws nearby eligible drops toward you |
| Glistering melon slice | Mend heals players |
| Honeycomb | Mercy targets other players and disables hostile effects |
| Milk bucket | Cleanse clears harmful effects |
| Shield | Ward grants absorption |
| Bone meal | Mining haste grants Haste II |
| Piston | Repel pushes enemies away |

All modifier pairings and duplicates fit if the socket budget allows. Identical on/off effects stay on. Mercy suppresses hostile impact effects, including Repel and direct damage from Surge. More ingredients usually mean longer recovery. Crouching skips flight modifiers.

## Tradeoffs and triggered effects

Values below are for Common ingredients. Pierce and Bounce stack by copy.

| Ingredient | Modifier | Effect |
|---|---|---|
| Blaze rod | Surge | +50% damage, −25% range |
| Glow ink sac | Focus | +50% range, −25% radius |
| Phantom membrane | Bloom | +50% radius, −25% damage |
| Rabbit’s foot | Thrift | −25% mana cost, +25% recovery time |
| Breeze rod | Scatter | Two extra bolts, wider fan and reduced damage per bolt |
| Compass | Trueflight | Halve spread and gain 25% speed |
| Chorus fruit | Backcast | Fire behind you at 1.5× speed |
| Clock | Slow time | Half speed and 50% longer timed effects |
| Fire charge | Overdrive | +35% power for 6 additional mana |
| Prismarine shard | Pierce | Continue through one more target |
| Eye of ender | Relay | Redirect once to another nearby visible target |
| Redstone repeater | Aftershock | Repeat the final burst after 0.6 seconds with half damage and healing |
| Firework star | Starburst | Release three short-range sparks with 30% damage and healing each |

Relay triggers before Pierce. Neither can revisit a directly hit target. Only the original bolts can generate a second wave. Sparks and delayed bursts do not split or repeat.

## Wood

Use a stick in the center for a plain handle with no wood bonus. A Unique element and four modifiers fit with or without wood.

| Planks | Benefit |
|---|---|
| Oak | +15% base power |
| Birch | 0.3 seconds faster recovery, down to a 0.4 second minimum |
| Spruce | +12 blocks of range |
| Jungle | Longer lasting effects |
| Acacia | Faster flight |
| Dark oak | +2 base damage |
| Cherry | Heal on every burst |
| Mangrove | +1.25 blocks of radius |
| Pale oak | Innate homing |
| Bamboo | One free bounce |
| Crimson | +60% base power when Fire is present |
| Warped | +60% base power when Cosmic is present |


## Expansion playtest

The 48 additions use the same four modifier positions and eight-slot budget. All 81 modifiers can be paired in either order. Shape, movement, terrain and guard effects resolve on the primary cast or impact. Aftershock, Starburst and inherited bursts repeat the elemental impact, without recursively creating summons, terrain edits or more triggers.

For the nine illustrated modifiers marked **Named paper**, rename **paper** at an anvil using the exact modifier name below, including spaces. Put it between two amethyst shards in the middle row of the standard crafting table. Leave the top center empty for Common, or use the normal sigil catalyst there. Take the illustrated sigil to Wandcraft. For the wooden villager, name the paper **Totem**.

[View the modifier icons at Common, Rare and Unique](clips/modifier-items.png)

Older wands keep their spells until rebound. Unpacking returns the original ingredients. To retain Homing, replace a returned ender pearl with a target block. To retain Totem, replace a returned Totem of Undying with a wooden Totem sigil.

[Reach on Bridge](clips/expanded-modifiers.png) · [Ice bridge, light and Swarm in a second client](clips/expanded-bridge.png)

### Movement

Dash, Ascension and Recoil combine into a physics impulse. Distance depends on collisions and momentum. Blink stops at obstacles. Recall saves the position before movement. Exchange targets a hostile. Grapple pulls toward impact.

| Modifier | Ingredient | Common stat | Linked booster |
|---|---|---|---|
| Dash | Wind charge | 6 distance | Reach |
| Blink | Ender pearl | 8 distance | Reach |
| Ascension | Shulker shell | 8 height | Reach |
| Glide | Elytra | 6 seconds | Lasting |
| Grapple | Fishing rod | 12 pull range | Reach |
| Recoil | Named paper | 1.1 impulse | Power |
| Exchange | Ender chest | 4 search radius | Reach |
| Recall | Recovery compass | 5 seconds | Lasting |

### Environment

Excavation uses iron pickaxe drops and skips block entities and unbreakable blocks. The sound comes from the material you break. Larger hits sound deeper and louder, with a second crunch at five or more blocks. Add Smelting for furnace recipes and Loot Magnet to collect. Cultivation covers wheat, carrots, potatoes and beetroot. Fire converts sand to glass, Ice freezes water, Nature grows grass on dirt. Sponge shots land on water or lava. One Common Gunpowder raises the drain radius from 3 to 4.5 blocks in either order. Nearby liquid can flow back into the cleared area. Weathercall pulses elemental strikes locally. Area edits are limited to an eight-block radius and 256 changed cells per impact.

| Modifier | Ingredient | Common stat | Linked booster |
|---|---|---|---|
| Excavation | Iron pickaxe | 1.5 radius | Size |
| Cultivation | Named paper | 3 radius | Size |
| Irrigation | Water bucket | 4 radius | Size |
| Transmutation | Fermented spider eye | 2 radius | Size |
| Smelting | Furnace | 2 radius | Size |
| Illumination | Lantern | 30 seconds | Lasting |
| Absorption | Sponge | 3 radius | Size |
| Weathercall | Named paper | 5 radius | Size |

### Summons

Place **Lasting** (lapis lazuli) immediately before the summon modifier. A Common Lasting adds 50% to its lifetime. Placing it after the summon directs the boost elsewhere. Duration does not increase HP.

| Summon | Base lifetime | Common Lasting | Recovery on a Familiar wand |
|---|---:|---:|---:|
| Familiar | 30 s | 45 s | 45 s base, 60 s with Common Lasting |
| Swarm, Sentinel, Resurrection | 20 s | 30 s | Ordinary recovery without Familiar |
| Decoy, Possession (Common) | 8 s | 12 s | Ordinary recovery without Familiar |

Familiar, Swarm, Sentinel and Resurrection have a 60-second lifetime cap. Familiar recovery starts on cast and equals its lifetime plus 15 seconds. Thrift adds 25% recovery time. Quick Cast and birch cannot shorten Familiar recovery. All of a player’s Familiar wands share this cooldown, even if the creature dies early. Other spells remain available.

A single cast can summon a pair if **two Familiar modifiers are each Divine or Unique**. Both share the same lifetime and cooldown. Extra projectiles and repeated triggers cannot multiply the pair. Swarm has its own count.

Familiar, Swarm and revived allies guard the caster. They hold a position nearby, focus a visible hostile within 18 blocks of the caster, and move to roughly 5.5 blocks from it. They strike once per second within 10 blocks and hold their ground for two seconds when the last target disappears. A new target interrupts that pause. They turn gradually on return and face the same direction as the caster at rest. The intended combat leash is 14 blocks. Beyond 22 blocks a separated companion recalls to clear space by its owner. Mercy keeps these summons in support range of their owner. Power directly before Familiar increases attack strength. With Inheritance, a Familiar fires from its own position and uses the wand’s projectile and impact modifiers. It cannot repeat summons, movement, terrain edits or trigger chains.

#### Familiar positioning

Every Familiar form uses the same roles. Grounded forms walk at up to 4.2 blocks per second and flyers move at up to 6. They turn by up to 9 degrees per tick while guarding.

- **Guard** — Barrier, Reflection, Interception, Fortification, Thorns, Second Wind, Wall or Dome send the familiar about 2.8 blocks ahead. It tracks approaching projectiles, recent attacks and hostile mobs. It has to face the attack and physically get between it and the caster. An enemy can flank it, rush inside or kill it. Barrier capacity, a single Reflection and Interception charges belong to the summon. Wall and Dome deploy once on a threat, with the rear left open. Placed blocks expire on their own timer.
- **Support** — Mercy, Ward, Mend, Cleanse, Harvest, Sanctuary, Purification or Totem keep the familiar behind and to one side, within range and sight for owner support. Mercy suppresses attacks.
- **Hybrid** — Guard positioning takes priority. A familiar can still support the owner and attack nearby hostile mobs once in position. Without guard or support modifiers it pursues targets normally.

[Watch a phoenix respond to a flank in a two-player duel](clips/familiar-defense.mp4)

Iron golems, snow golems, foxes and the Unique Earth stone golem walk using the server’s collision shapes. They can climb slabs and full blocks with clear headroom. They stop at taller walls. This is local steering, so they can get stuck behind obstacles. Other Familiar forms fly. The stone golem has separate legs driven by movement. Flying rigs retain wing, limb and breathing animation without the wand’s display rotation.

[Watch both golems on steps](clips/golem-steps.mp4) · [Watch the phoenix turn and return](clips/phoenix-return.mp4)

With Familiar, the first Unique element in recipe order summons the same creature as the crystal. A Unique Familiar sigil also unlocks a large form using the linked element when no element is Unique. The unranked gold element shares Light’s creature. The server uses a silent, scaled bee with a synchronized model identifier and a 2.75 × 2.5 × 2.75 block collision box. Both players need the matching client to see the custom rig. Both ordinary and Unique Familiar companions can be defeated. A small bar above the creature shows remaining HP rounded up and maximum HP. It turns amber at half health and red at one quarter. It hides beyond 32 blocks and when the HUD is hidden.

[Wand duel](clips/familiar-health.mp4) · [Arrow damage](clips/familiar-arrows.mp4) · [Health bar close-up](clips/familiar-health.png)

Familiar health uses the highest tier among its elements and Familiar sigils, with no stacking. Other upgrades leave HP alone.

| Common | Uncommon | Rare | Epic | Legendary | Mythic | Divine | Unique |
|---|---|---|---|---|---|---|---|
| 24 | 28 | 33 | 38 | 45 | 53 | 62 | 720 |

Opponents can hit the companion with normal attacks and wand spells, including area impacts. Owner damage is blocked. Player attacks respect PvP and alliance checks. Death ends the familiar's attacks or blessings immediately and grants no familiar loot or XP. Other summon modifiers keep their own rules.

[See all twelve summons](clips/unique-summons.mp4) · [Watch a phoenix engage a target](clips/phoenix-hunt.mp4)

Sentinel stays at impact. Decoy attracts hostiles. Possession redirects an eligible mob. Resurrection requires a kill from this burst. Inheritance lets allies use the elemental impact. Totem pulses elemental blessings. Summons use existing entity models.

| Modifier | Ingredient | Common stat | Linked booster |
|---|---|---|---|
| Familiar | Named paper | 3 damage | Power or Lasting |
| Sentinel | Armor stand | 4 damage | Power or Lasting |
| Swarm | Bee nest | 3 spirits | Power or Lasting |
| Decoy | Carved pumpkin | 8 seconds | Lasting |
| Possession | Named paper | 8 seconds | Lasting |
| Resurrection | Totem of Undying | 4 damage | Power or Lasting |
| Totem | Named paper | 4 radius | Size |
| Inheritance | Enchanted book | — | - |

### Construction

Staircase creates stone stairs that rise in the direction of the shot. Crouch-cast to start one block ahead of your feet. Glass structures use stained glass matched to the wand. A fused wand alternates the two colors across the structure. Both colors of temporary Wall and Dome glass retain the full elemental combination. They expire after 12 seconds, or the listed time for Cage. Permanence costs one glass per placed block in survival. Construction fills empty space only. Maximum span is 48 blocks, dome radius 8, with up to 1,024 active temporary cells per player.

| Modifier | Ingredient | Common stat | Linked booster |
|---|---|---|---|
| Wall | Brick | 5 width | Size |
| Bridge | Scaffolding | 8 length | Reach |
| Pillar | Pointed dripstone | 5 height | Reach |
| Dome | Glass pane | 3 radius | Size |
| Staircase | Stone stairs | 5 steps | Reach |
| Platform | Smooth stone slab | 3 width | Size |
| Cage | Iron bars | 6 seconds | Lasting |
| Permanence | Netherite scrap | — | - |

### Defense

With PvP enabled, Creative players can be targeted and trigger defenses just like Survival players. Creative players lose no health. Survival players take normal spell damage, including from Creative casters.

When PvP is enabled, Homing, Relay, Proximity, splash damage and Weathercall include opposing players. Direct bolts apply elemental effects on damaging hits. Mercy can reach players without spending Interception charges. Weathercall checks for visible targets once per second, starting one second after impact. Each pulse checks PvP eligibility again.

[Reflection, Channel and Swift](clips/Reflection-channel.mp4) · [Wall and Dome self-casts](clips/Wall-forward.mp4) · [All eight defenses](clips/persistent-guards/Magecraft-guards.mp4) · [Barrier under fire](clips/Barrier-cells.mp4) · [Overlapping hits on an Ice Wall](clips/glass-spread/Ice-Wall.mp4)

A self-cast **Wall** starts one block ahead of your feet, perpendicular to your horizontal facing. A self-cast **Dome** stays centered on your feet. Aimed casts build at the impact point. Both structures skip occupied spaces.

**Wall and Dome** stop the current shot at the block it strikes. Bounce can ricochet off that cover. Damaging bolts and beams can crack any glass block or pane where the caster can build. The struck block takes full damage. Cracks spread across connected glass, fading with distance from the impact. Larger spells reach farther, up to eight blocks and 256 glass blocks per hit. Overlapping hits add up even when they land on different blocks. Each block takes 9 damage to break. Cracks fade after 10 seconds without another hit. Mercy leaves glass intact. Temporary panels can still expire before they break.

**Barrier** stays where you raised it, 1.35 blocks ahead of you. Step aside and it still catches hostile wand shots crossing its face. Step outside its protection and a shot can hit you directly. The panel lasts 10 seconds at base duration. Size (Gunpowder) adds more hexagons of the same size. One Common Size increases the radius from 1 to 1.5 blocks. Two adjacent Common copies give 1.75 blocks. The radius caps at 8 blocks.

Each hexagon has its own absorption, increased by Power. An impact costs the struck cell the damage it absorbs and each of its six neighbors a quarter of that amount. Excess damage continues through. Aim at the same spot to open a hole while the surrounding shield stays up. The edges show the casting element, alternating between both colors for a fused wand. A damaged cell dims, cracks audibly below 40% and fades away when it breaks.

**Fortification** keeps armor plates on the wearer and reduces incoming damage by up to 90%. A hit adds a metallic double click and a floor pulse.

**Reflection** follows your facing until it catches a hostile shot or expires. The first bolt to cross the diamond turns back toward its original caster. It keeps its speed, elements, remaining modifiers and impact effects. A moving shooter stays targeted until the first collision. Cover or another enemy can still intercept the return. A returned spell cannot reflect again. Mercy, melee and misses leave the mirror intact.

A continuous Channel counts as one use. The first pulse spends the mirror. Later pulses from that same hold that cross its face keep reflecting, even after the original timer ends. Other attacks can get through. Release and press again to start a new channel.

The diamond spans 2 blocks at its widest point. One Common Size (Gunpowder) widens it to 3 blocks, with the same 8-block radius cap as Barrier. Each Reflection rank adds 25 percentage points. Power, matching crystal bonuses and elemental matchups apply to the base return. Stacking Reflection adds damage to one use.

| Common | Uncommon | Rare | Epic | Legendary | Mythic | Divine | Unique |
|---|---|---|---|---|---|---|---|
| 25% | 50% | 75% | 100% | 125% | 150% | 175% | 200% |

**Thorns** wraps the wearer in a vine and retaliates against hostile mobs and opposing players. Returned Thorns damage cannot start a chain. **Interception** shows orbiting lights until its charges run out. It spends one charge to destroy an incoming projectile or hostile bolt within range. A stopped bolt cannot trigger impact effects, Split or Echo.

**Second Wind** shows a heart until a hit would leave the wearer at or below 25% health. It heals once. **Sanctuary** marks the healing area with a gold circle. **Purification** marks the cleansing area in green. Both circles stay visible between pulses.

Casting a new personal guard replaces the previous one. Use multiple modifiers on the same wand to combine them. On Impact delays activation. A Familiar carries its own guard.

The defensive modifier's rarity determines the layers of the effect. The defending wand supplies its colors. A direct bolt leaves a small splash of the attacking element at the contact point. The normal burst remains on the ground for Ward spells.

| Modifier | Ingredient | Common stat | Linked booster |
|---|---|---|---|
| Barrier | Glass | 6 absorption per hexagon | Power for absorption, Size for radius |
| Reflection | Named paper | 25% returned | Power for damage, Size for width |
| Fortification | Iron chestplate | 15 reduction % | Power |
| Thorns | Cactus | 20 returned % | Power |
| Sanctuary | Golden apple | 6 seconds | Lasting |
| Purification | Ghast tear | 1 cleanses per 3s | Power |
| Interception | Turtle scute | 1 charge | Power |
| Second Wind | Named paper | 20 heal % | Power |

### Conditions

Conditions gate the cast in socket order. On Impact requires collision and defers movement to contact. On Kill, On Damage Taken and On Critical Health wait up to ten seconds. Proximity watches the original casting point. On Expiration waits for the spell duration, based on ten seconds. Delayed Cast waits two seconds. Periodic runs three times. Mana is paid when arming. Each caster has up to 64 active jobs.

| Modifier | Ingredient | Common stat | Linked booster |
|---|---|---|---|
| On Impact | Tripwire hook | — | - |
| On Kill | Wither skeleton skull | — | - |
| On Damage Taken | Comparator | — | - |
| On Critical Health | Golden carrot | — | - |
| On Expiration | Dead bush | — | - |
| Proximity | Sculk sensor | 4 radius | Size |
| Delayed Cast | Redstone torch | — | - |
| Periodic | Named paper | 1 pulses per 3s | Power |


## Refreshing the playtest catalog

After changing server ingredients or starter wands, export the canonical item stacks and rebuild the client. The build uses JEI from LSS TERRATONIC by default. Set `JEI_JAR` to override the path.

```bash
cd /mnt/Fast/dev/SteelMC
ANCESTRY_CATALOG_OUT=/mnt/Fast/dev/steel-heritage-fabric/src/main/resources/assets/steel_heritage/wandcraft.nbt cargo test -p steel-core --lib wand_playtest_catalog
cd ../steel-heritage-fabric
source ../steel-env.sh
./build.sh
python3 tools/affinity_wheel.py
```
