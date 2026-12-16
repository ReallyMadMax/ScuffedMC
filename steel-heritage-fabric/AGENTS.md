# Ancestry release checks

For every change, test with all live mods. Keep these rules when updating or publishing the client and server.

- Build the Terratonic candidate with the current live server feature list and datapack overlay from steel-mod-requests/tools/deploy_live.py. Never drop features on failure. Use an isolated test server with copied config and throwaway saves. Never run test commands against the live world.
- Run two clients together, one using each live CurseForge instance (OpenGL and Vulkan). Load every enabled jar, substituting only the candidate mod and adding the test driver. Confirm the graphics backends from the logs. Verify the exact jar and server binary hashes before release.
- Exercise direct spells, Channel, homing, Barrier, Reflection, Interception and persistent fields in Creative and Survival. Both modes must resolve spell contacts and defenses. Creative takes no health damage. Survival retains its normal PvP damage. Check Dark and Void on both clients through startup, terrain shading, cleanup and subsequent casts.
- Run tools/fullpack/wide.py and tools/fullpack/bench.py on both clients before the spell rehearsal. Check for a ghost item on the cursor and in the bag after shift-clicking a wand back into the bench.
- Use tools/fullpack with the pinned JDK and the workspace headless tooling. Also run targeted Rust tests, the ignored wand stress tests and client checks. A reduced pack or unit tests alone cannot establish release readiness. Report any missing coverage.
