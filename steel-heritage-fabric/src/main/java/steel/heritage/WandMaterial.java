package steel.heritage;

/** Shared by the build-time model baker and the client's Wandcraft preview. */
public enum WandMaterial {
    Oak("oak",0xa96836,0xffd275,0x452840,0),
    Birch("birch",0xf8dfa2,0xe8ad46,0x536367,1),
    Spruce("spruce",0x77452c,0xffc778,0x293d3b,2),
    Jungle("jungle",0xb36f50,0xe9bb5c,0x286447,3),
    Acacia("acacia",0xe37037,0xffdd83,0x4b3242,2),
    DarkOak("dark_oak",0x50302b,0xd8a75d,0x261e32,1),
    Cherry("cherry",0xffb6c0,0xffdf96,0x893d65,3),
    Mangrove("mangrove",0xab3d35,0xf2a354,0x492038,0),
    PaleOak("pale_oak",0xe4dbd5,0xe1eafb,0x6c547c,2),
    Bamboo("bamboo",0xe6c754,0xffea93,0x566c35,0),
    Crimson("crimson",0x983359,0xff966a,0x351634,1),
    Warped("warped",0x22948b,0x9dfce6,0x25264b,3),
    Iron("iron",0xc5d4df,0xffcc6f,0x344358,0),
    Gold("gold",0xffc129,0xffed96,0x743f21,3),
    Diamond("diamond",0x39e5e3,0xe5ffff,0x12578a,2),
    Netherite("netherite",0x56465c,0xfca65b,0x1c142a,1);

    // A negative index keeps the compact silhouette. Existing bindings retain it too.
    public int staffIndex(){
        return switch(this){
            case DarkOak -> 0;
            case Mangrove -> 1;
            case Crimson -> 2;
            case Warped -> 3;
            case Netherite -> 4;
            default -> -1;
        };
    }
    public final String id;
    public final int shaft,trim,grip,setting;
    WandMaterial(String id,int shaft,int trim,int grip,int setting){
        this.id=id;
        this.shaft=shaft;
        this.trim=trim;
        this.grip=grip;
        this.setting=setting;
    }
}
