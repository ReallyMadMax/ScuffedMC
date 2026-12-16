# Two-client release rehearsal

Build the server with the live Terratonic features and overlay first. From the workspace root, use a fresh disposable directory for each run. The launcher replaces the two test client directories and compiles its own test driver. It uses the local headless tools, an isolated network and a throwaway save.

```bash
source /mnt/Fast/dev/steel-env.sh
cd steel-heritage-fabric/build
mkdir -p rehearsals
cd "$(mktemp -d rehearsals/run.XXXXXXXX)"
python3 ../../../tools/fullpack/launch.py ../../../../steel-parallel/towns-towers/target/release/steel ../../ancestry-0.1.9+26.3.jar >launch.log 2>&1 &
python3 -B ../../../tools/fullpack/wide.py
python3 -B ../../../tools/fullpack/bench.py
python3 ../../../tools/fullpack/verify.py | tee checks.log
```

Substitute the candidate jar version. Compare the hashes and feature list in launch.log with the release artifacts. Inspect both run.log files for the correct graphics backend and exceptions. Compare active and ended captures for each effect. Review checks.log for contact positions, defensive cues and health in both modes. A beam can break a panel after exhausting its capacity. Check the first pulse separately. The script records observations for manual review. It does not certify a pass by exit code.

Finish within seven minutes. To stop both clients early, run `for d in clients/Headless clients/Rowan; do echo quit > "$d/action"; done` from the rehearsal directory. The sandbox disables automatic config watching and runs without audible sound.

The bench test uses both clients in Creative and Survival. It shift-clicks ingredients, clicks Combine, places the wand on the hotbar, then shift-clicks it back into the bench. An empty cursor and exactly one bound wand after closing are required. Run the test before verify.py so its arena is clear. Keep the test driver's shiftclick action distinct from quick, which bypasses screen routing.

The wide-item test uses a chest and Tom's Storage terminal. It crafts a staff, pulls a stack next to it, then returns the staff and four rune ranks through the terminal. Each client closes and reopens the terminal before checking which cells actually contain stacks. Use the Tom's Storage and Traveler's Backpack integration tests for the no-room and automatic refill cases.
