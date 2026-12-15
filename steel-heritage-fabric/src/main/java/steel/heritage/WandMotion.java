package steel.heritage;

/** A common clock for the table sprites and the two held-model layers. */
public final class WandMotion {
    public static final int FRAMES=48;
    private static final int PERIOD=FRAMES*54;

    private WandMotion(){}

    public static float angle(long ms){
        return (float)(Math.TAU*(ms%PERIOD)/PERIOD);
    }

    public static int frame(long ms){
        return (int)(ms%PERIOD)*FRAMES/PERIOD;
    }

    /** Vertical displacement in model pixels. */
    public static float lift(long ms){
        return .48f*(float)Math.sin(angle(ms));
    }
}
