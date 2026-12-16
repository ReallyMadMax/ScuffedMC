package steel.heritage;

import java.util.*;
import static java.lang.Math.*;
import static steel.heritage.WandSocket.Mount.*;

/** The five integers encode a five-pixel-wide mark, top row first. */
public enum WandSocket {
    Homing("target",ORBIT,14,17,21,17,14),
    Bounce("slime_ball",BOUNCE,17,17,10,4,31),
    Size("gunpowder",FACE,27,17,4,17,27),
    Swift("sugar",DUST,20,10,5,10,20),
    Reach("arrow",SIDE,4,14,21,4,4),
    Power("diamond",CRYSTAL,4,14,27,14,4),
    Haste("redstone",CRYSTAL,6,12,31,6,12),
    Lasting("lapis_lazuli",DUST,0,10,21,10,0),
    Fork("quartz",FACE,17,17,10,4,4),
    Magnet("iron_ingot",DUST,17,17,17,17,14),
    Mercy("honeycomb",FACE,10,31,31,14,4),
    Cleanse("milk_bucket",FACE,4,10,17,17,14),
    Ward("shield",FACE,31,17,17,10,4),
    Mend("glistering_melon_slice",FACE,4,4,31,4,4),
    Harvest("bone_meal",FACE,14,21,4,4,4),
    Repel("piston",FACE,0,10,17,10,0),
    Surge("blaze_rod",CRYSTAL,4,14,21,14,14),
    Focus("glow_ink_sac",CRYSTAL,17,10,4,10,17),
    Bloom("phantom_membrane",DUST,4,21,14,21,4),
    Thrift("rabbit_foot",FACE,7,9,21,10,16),
    Scatter("breeze_rod",DUST,21,21,0,14,4),
    Sight("compass",FACE,0,14,21,14,0),
    Reverse("chorus_fruit",DUST,4,8,31,9,5),
    Stasis("clock",LOOP,31,10,4,10,31),
    Overdrive("fire_charge",CRYSTAL,4,14,17,4,14),
    Pierce("prismarine_shard",CRYSTAL,4,14,4,31,4),
    Relay("ender_eye",LOOP,24,24,4,3,3),
    Echo("repeater",FACE,10,5,21,5,10),
    Split("firework_star",DUST,21,14,31,14,21),
    Dash("wind_charge",FACE,8,20,10,20,8),
    Blink("ender_pearl",ORBIT,17,10,0,10,17),
    Ascension("shulker_shell",FACE,4,14,21,14,21),
    Glide("elytra",CHARM,17,27,21,10,4),
    Grapple("fishing_rod",FACE,7,5,4,20,12),
    Recoil(null,CHARM,5,10,20,10,5),
    Exchange("ender_chest",FACE,2,31,0,31,8),
    Recall("recovery_compass",FACE,14,17,5,9,14),
    Excavation("iron_pickaxe",FACE,14,21,8,4,2),
    Cultivation(null,CHARM,4,22,14,4,14),
    Irrigation("water_bucket",FACE,4,10,21,0,31),
    Transmutation("fermented_spider_eye",FACE,14,17,4,17,14),
    Smelting("furnace",FACE,31,17,14,21,31),
    Illumination("lantern",FACE,4,17,14,17,4),
    Absorption("sponge",FACE,17,10,31,10,17),
    Weathercall(null,CHARM,14,31,2,12,8),
    Familiar(null,ORBIT,17,31,21,14,4),
    Sentinel("armor_stand",FACE,14,31,21,31,14),
    Swarm("bee_nest",FACE,17,4,17,4,17),
    Decoy("carved_pumpkin",FACE,14,21,17,10,14),
    Possession(null,CHARM,14,21,31,10,17),
    Resurrection("totem_of_undying",CHARM,4,14,4,17,14),
    Totem(null,CHARM,14,21,14,4,14),
    Inheritance("enchanted_book",FACE,17,10,4,14,21),
    Wall("brick",FACE,21,31,21,31,21),
    Bridge("scaffolding",FACE,17,31,17,17,17),
    Pillar("pointed_dripstone",FACE,14,4,4,4,14),
    Dome("glass_pane",FACE,14,17,17,17,31),
    Staircase("stone_stairs",FACE,1,3,7,15,31),
    Platform("smooth_stone_slab",FACE,0,14,31,14,0),
    Cage("iron_bars",FACE,31,21,21,21,31),
    Permanence("netherite_scrap",FACE,14,17,31,14,14),
    Barrier("glass",FACE,31,17,21,10,4),
    Reflection(null,CHARM,4,10,21,10,4),
    Fortification("iron_chestplate",FACE,31,21,31,10,4),
    Thorns("cactus",FACE,21,31,10,4,4),
    Sanctuary("golden_apple",FACE,4,14,17,21,31),
    Purification("ghast_tear",FACE,4,10,21,10,0),
    Interception("turtle_scute",FACE,1,18,12,18,1),
    SecondWind(null,CHARM,10,31,21,10,4),
    OnImpact("tripwire_hook",FACE,4,21,31,21,4),
    OnKill("wither_skeleton_skull",FACE,14,21,31,14,10),
    OnDamage("comparator",FACE,17,10,31,4,4),
    CriticalHealth("golden_carrot",FACE,10,31,27,14,4),
    OnExpiration("dead_bush",FACE,31,10,4,10,17),
    Proximity("sculk_sensor",FACE,4,10,17,10,0),
    DelayedCast("redstone_torch",FACE,14,21,5,17,14),
    Periodic(null,CHARM,14,17,22,16,14),
    Reservoir(null,CHARM,14,4,17,31,14),
    Wellspring(null,CHARM,4,14,21,4,14),
    Channel("end_rod",FACE,4,14,4,4,14),
    Lingering("dragon_breath",CHARM,4,10,4,17,14);

    enum Mount { CHARM, FACE, SIDE, DUST, CRYSTAL, ORBIT, BOUNCE, LOOP }
    final Mount mount;
    final String ingredient;
    final int[] rows;
    WandSocket(String ingredient,Mount mount,int... rows){
        this.ingredient=ingredient;
        this.mount=mount;
        this.rows=rows;
    }

    public String id(){return name().toLowerCase(Locale.ROOT);}
    public String vanillaItem(){
        return switch(this){
            case Power -> ingredient;
            default -> null;
        };
    }
    /** The same art is used for every grade, including an inscribed vanilla item. */
    public String charmTexture(){
        if(mount!=CHARM && mount!=ORBIT)return null;
        if(this==Homing)return "minecraft:block/target_side";
        return ingredient==null?"steel_heritage:item/modifier/"+id():"minecraft:item/"+ingredient;
    }
    public boolean particles(){return mount==DUST;}
    public boolean physical(){return this==Echo || this==Reach;}
    public int ink(){return ModifierMotion.Rune.valueOf(name()).ink;}
    public int shine(){return ModifierMotion.Rune.valueOf(name()).shine;}
    public boolean marked(int x,int y){return (rows[y]&(16>>x))!=0;}

    static WandSocket ingredient(String item,String sigil){
        for(var socket:ALL){
            if(socket.ingredient!=null && socket.ingredient.equals(item))return socket;
            if(sigil.contains("\"Rune\"") && sigil.contains("\""+socket.name()+"\""))return socket;
        }
        return null;
    }
    private static final WandSocket[] ALL=values();

    /** Model pixels relative to the spindle. Both render paths use this same pose. */
    public static final double ARROW_TILT=.30;
    public record Pose(double x,double y,double z,double yaw,double size){}
    public record Slot(WandSocket socket,int index,int count,boolean vanilla,int face){
        public boolean pinned(){return socket.mount==CHARM;}
        public boolean onShaft(){return face>=0;}
        public double direction(){return face*PI/2;}
        public double flareScale(){
            if(socket==Reach)return .35;
            return socket.charmTexture()!=null?.55:1;
        }
        public Pose pose(long ms){
            double phase=TAU*index/count;
            double lane=index-(count-1)*.5;
            double shaftY=count<=4?10.265:index<4?11.4:9.28;
            return switch(socket.mount){
                case CHARM, FACE -> {
                    double a=direction();
                    double r=pinned()?1.04:socket==Echo?.775:.88;
                    // Stay within the tangent width of each face at the corners.
                    double size=pinned()?(count==1?2.65:1.93):1.40;
                    yield new Pose(r*sin(a),shaftY,r*cos(a),a,size);
                }
                case SIDE -> {
                    double a=direction(), size=3.6;
                    double reach=size*.5*cos(ARROW_TILT);
                    yield new Pose((.53+reach)*sin(a),shaftY-.015+size*.5*sin(ARROW_TILT),
                        (.53+reach)*cos(a),a+PI/2,size);
                }
                case DUST -> {
                    int period=switch(socket){case Swift->1650;case Magnet->3750;case Bloom->4500;default->3100;};
                    double a=(socket==Reverse?-1:1)*TAU*(ms%period)/period+phase;
                    double r=2.75+.28*sin(3*a);
                    yield new Pose(r*sin(a),16.7+.95*sin(2*a)+lane*.45,r*cos(a),0,1.1+.25*cos(3*a));
                }
                case CRYSTAL -> {
                    // A second row keeps five to eight inlays on actual facets.
                    double a=WandMotion.angle(ms)+(count==3 || count>4?(index%4)*PI/2:phase);
                    // The east/west bevels stand slightly proud of the front facet.
                    double radius=1.50+.21*abs(sin(a-WandMotion.angle(ms)));
                    yield new Pose(radius*sin(a),count<=4?15.8:index<4?16.59:15.01,radius*cos(a),a,count<=4?1.54:1.26);
                }
                case ORBIT -> {
                    double a=TAU*(ms%3100)/3100+phase;
                    // Clear the widest staff crest and the smaller dust and bounce paths.
                    double r=5.75;
                    yield new Pose(r*sin(a),16.1+.85*lane+.86*sin(a),r*cos(a),0,socket==Homing?1.48:2.32);
                }
                case BOUNCE -> {
                    double a=TAU*(ms%1800)/1800+index*PI;
                    yield new Pose(4.05*cos(a),13.4+4.8*abs(sin(a))+lane*1.86,2.2,0,1.65);
                }
                case LOOP -> {
                    int period=socket==Stasis?5600:3900;
                    double a=TAU*(ms%period)/period+index*PI;
                    yield new Pose(4.5*sin(a),19.6+lane*1.86+1.14*sin(2*a),2.35+.38*cos(a),0,1.48);
                }
            };
        }
    }

    public boolean shaft(){return mount==CHARM || mount==FACE || mount==SIDE;}
    // Reserve the front for a mark, prefer the left edge for an embedded arrow.
    // When mixed, fill the remaining faces without sharing a seat.
    private static final int[] FACES={0,1,3,2}, ARROWS={3,1,2,0};
    static List<Slot> layout(List<WandSocket> sockets,BitSet upgraded){
        if(sockets.isEmpty())return List.of();
        var slots=new ArrayList<Slot>();
        int used=0;
        for(var socket:sockets){
            int index=0,count=0,face=-1;
            for(int i=0;i<sockets.size();i++){
                var other=sockets.get(i);
                if(socket.shaft()?other.shaft():other.mount==socket.mount){
                    if(i<slots.size())index++;
                    count++;
                }
            }
            if(socket.shaft()){
                if(index==4)used=0;
                for(int candidate:socket.mount==SIDE?ARROWS:FACES){
                    if((used&(1<<candidate))!=0)continue;
                    used|=1<<candidate;
                    face=candidate;
                    break;
                }
            }
            slots.add(new Slot(socket,index,count,socket.vanillaItem()!=null && !upgraded.get(slots.size()),face));
        }
        return List.copyOf(slots);
    }
}
