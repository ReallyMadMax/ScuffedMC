package steel.heritage;

public final class GemPaletteCheck {
    private static void check(GemPalette gem,int expected){
        if(gem.color()!=expected)throw new AssertionError(Integer.toHexString(gem.color()));
    }

    public static void main(String[] args){
        GemPalette gem=new GemPalette();
        check(gem,GemPalette.UNBOUND);
        gem.add(0xff0000,4);
        check(gem,0xff0000);
        gem.add(0x0000ff,2);
        check(gem,0xaa0055);
        gem.add(0x00ff00,1);
        check(gem,0x922449);
        GemPalette reversed=new GemPalette();
        reversed.add(0x00ff00,1);
        reversed.add(0x0000ff,2);
        reversed.add(0xff0000,4);
        check(reversed,gem.color());
        GemPalette old=new GemPalette();
        old.add(0xff0000,0);
        old.add(0x0000ff,1);
        check(old,0x800080);
    }
}
