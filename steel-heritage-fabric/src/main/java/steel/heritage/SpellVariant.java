package steel.heritage;

/** Pick once per cast. The headless gallery replaces this selector in its isolated jar. */
final class SpellVariant {
    static int index(long seed,int count){return Math.floorMod(seed,count);}
}
