# Distant Horizons support for Steel

A compile-in mod that lets [Distant Horizons](https://gitlab.com/distant-horizons-team/distant-horizons)
clients (DH 3.3.x, network protocol 16, MC 26.3) receive far terrain from a Steel server.

- LODs are built **on demand** from chunks the server already has: loaded chunks, or chunks
  saved to disk at `Full` status. Nothing is cached on the server.
- When a client asks whether an area changed, Steel answers from per-chunk last-modified times
  (in memory, or the region's `.lmt` sidecar file) without decoding any chunk.
- Block changes and newly generated terrain are pushed to nearby DH players after a short delay.
- The server never generates chunks for DH. Areas with no saved chunks are declined and the
  client asks again later, so coverage grows as players explore, or you can pregenerate an area
  and set `bounds` to it.

## Enabling

Build the server with the `distant-horizons` feature:

```bash
cargo run --release --features distant-horizons
```

On first start the mod writes `config/distant_horizons.toml` with the defaults below.

## Configuration

| Key | Default | Meaning |
|---|---|---|
| `enabled` | `true` | Turn DH support off without rebuilding |
| `column_mode` | `"full"` | `"full"` sends every block down to the lowest non-empty section; `"surface"` stops at the first solid ground, so caves, ores and containers never leave the server (use this on public servers to avoid x-ray) |
| `bounds.center_x`, `bounds.center_z` | `0`, `0` | Center chunk of the served area |
| `bounds.radius` | `0` | Served radius in chunks; `0` = unbounded |
| `max_request_distance` | `4096` | Furthest LOD request from a player, in chunks |
| `request_rate_limit` | `20` | LOD requests per second per player (also the in-flight cap) |
| `sync_on_load.enabled` | `true` | Answer "has this changed?" checks |
| `sync_on_load.max_request_distance` | `4096` | Furthest check from a player, in chunks |
| `sync_on_load.rate_limit` | `50` | Checks per second per player |
| `real_time_updates.enabled` | `true` | Push updates for changed and generated chunks |
| `real_time_updates.player_distance` | `256` | Players within this many chunks get an update |
| `update_batch_delay_ms` | `2000` | Delay between a change and its pushed update |
| `player_bandwidth_limit` | `500` | KB/s per player; `0` = unlimited |

Client settings are merged with these the way DH does (the lower limit wins).

## Limits

- Only detail level 6 (64×64-block sections) is served; DH clients split coarser requests.
- Only protocol 16 is accepted; other versions get "Incompatible protocol version".
- Beacon beams are not sent.
- Sync-on-load only refreshes detail-6 LODs. Clients check coarser (far) LODs at their own detail
  level; Steel answers those with "requires splitting", which DH's sync path does not follow,
  so far LODs a client already has are refreshed only by pushed updates.
- If the server crashes after sending an LOD built from unsaved changes, the client keeps that
  LOD until the area changes again.

## Manual test checklist

These need real clients and cannot run in CI:

1. A DH 3.3.4-26.3 **Fabric** client and a **NeoForge** client both join; the DH log shows no
   session errors or closes.
2. In a pregenerated area, far terrain appears as LODs beyond the view distance.
3. Placing or breaking a block shows up in the LOD after `update_batch_delay_ms`.
4. While another player explores new terrain, it appears in your LODs.
5. With `column_mode = "surface"`, a known cave or ore vein does not appear in the LODs.

## Licensing

DH is LGPL-3.0-only. The protocol and data-format code is written from the format facts. The
column builder (`src/lod/column.rs`) follows DH's `LodDataBuilder` closely, so it carries DH's
copyright notice and stays under version 3 of the GNU licenses; the rest of the mod shares
Steel's AGPL-3.0-or-later license.
