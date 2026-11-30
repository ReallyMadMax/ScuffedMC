# steel-map-converter

Imports the filled maps of a vanilla Minecraft world into a Steel domain, so map
items brought over from vanilla keep showing their pictures.

## Usage

**Stop the Steel server first.** Steel keeps no lock file on its worlds, so the tool
cannot tell whether the server is running, and a running server would hand out the
imported map ids again.

```bash
cargo run --release -p steel-map-converter -- <VANILLA_WORLD> <STEEL_WORLD> [--dry-run]
```

- `VANILLA_WORLD` is the vanilla world folder, the one holding `level.dat`.
- `STEEL_WORLD` is the folder of the Steel domain's default world, such as
  `saves/minecraft/worlds/overworld`. Steel stores a domain's maps there, in
  `data/maps/`.
- `--dry-run` prints the report without writing anything.
- `--remap-dimension VANILLA=STEEL` stores maps of a vanilla dimension under another
  Steel world key. Repeat it per dimension when importing into a domain that is not
  named `minecraft`, for example
  `--remap-dimension minecraft:overworld=survival:overworld`.

Maps keep their vanilla ids, because map items refer to them. A map whose id Steel
already has is skipped and listed, never overwritten. Steel's id counter
(`data/maps/last_id.toml`) is raised past the vanilla counter and every vanilla map
id found, before any map is written.

The report lists every imported, skipped, and failed map, notes what vanilla's lenient
loading dropped (such as a banner marker without a position), and prints the final
`last_id`. The command exits with status 1 if any map failed.

## What it reads

Both vanilla layouts: `data/minecraft/maps/<id>.dat` with `last_id.dat`, and the
layout from before data version 4772, `data/map_<id>.dat` with `idcounts.dat`. Files
may be gzipped or plain NBT, from any data version up to 26.3's. The tool runs the
vanilla datafixes that touch map data: legacy dimension ids, the old banner and frame
position formats and field names, and the text-component fixes that reach banner
names (JSON names, string style flags, and old hover and click events).

A map is refused, with the reason in the report, when vanilla itself would not load
it, or when converting it exactly would need vanilla code Steel has not ported:

- banner names that are not strict JSON (vanilla parses them leniently);
- banner names with `show_item` hover events in maps older than 26.3, whose items
  would need vanilla's item-stack datafixes;
- pre-1.16 `show_text` hover events holding click or hover events, which vanilla's
  datafixer only half-converts;
- click URLs with bracketed IPv6 hosts, `change_page` values with non-ASCII digits,
  and banner names nested deeper than 64 levels;
- maps saved by a newer Minecraft than Steel targets.
