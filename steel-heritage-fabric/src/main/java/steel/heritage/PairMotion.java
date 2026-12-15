package steel.heritage;

import steel.heritage.ElementMotion.Plot;
import steel.heritage.WandEffects.Tone;

/** Exactly two distinct ingredients. Coordinates are local to the struck face. */
interface PairMotion {
    int ticks();
    void draw(Plot out,double t);
    default boolean followsTerrain(){return false;}

    static PairMotion choose(Tone a,Tone b,long seed){
        if(a==b || a==Tone.Divine || b==Tone.Divine)return null;
        if(a==Tone.Fire || b==Tone.Fire){
            Tone other=a==Tone.Fire?b:a;
            // Steam and firestorms already have their own dedicated paths.
            return other==Tone.Air || other==Tone.Water?null:new FirePair(other,seed);
        }
        if(a==Tone.Water || b==Tone.Water)return new WaterPair(a==Tone.Water?b:a,seed);
        if(a==Tone.Air || b==Tone.Air)return new AirPair(a==Tone.Air?b:a,seed);
        if(a==Tone.Ice || b==Tone.Ice)return new IcePair(a==Tone.Ice?b:a,seed);
        if(a==Tone.Earth || b==Tone.Earth)return new EarthPair(a==Tone.Earth?b:a,seed);
        if(a==Tone.Lightning || b==Tone.Lightning)return new BoltPair(a==Tone.Lightning?b:a,seed);
        if(a==Tone.Light || b==Tone.Light)return new LightPair(a==Tone.Light?b:a,seed);
        if(a==Tone.Venom || b==Tone.Venom)return new PoisonPair(a==Tone.Venom?b:a,seed);
        if(a==Tone.Nature || b==Tone.Nature)return new TreePair(a==Tone.Nature?b:a,seed);
        // Only Cosmic, Dark and Void remain.
        if(a==Tone.Cosmic || b==Tone.Cosmic)
            return new SpacePair(a==Tone.Void || b==Tone.Void?SpacePair.Orbit.DEEP_SPACE:SpacePair.Orbit.ACCRETION,seed);
        return new SpacePair(SpacePair.Orbit.EVENT_HORIZON,seed);
    }
}
