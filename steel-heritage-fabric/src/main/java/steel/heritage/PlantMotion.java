package steel.heritage;

import static steel.heritage.ElementMotion.Shape.*;

final class PlantMotion {
    static double tree(ElementMotion.Plot out,double t,long seed,double base,double height){
        double phase=ElementMotion.sample(seed,3);
        double size=height*FirePair.pop(t*2.2);
        var tree=SpellVariant.index(seed,2)==0?OAK:WILLOW;
        out.shape(tree,0,base+size,0,size,1.25+.36*phase+.081*Math.sin(6*t+phase),0,0xffffff);
        return size;
    }
}
