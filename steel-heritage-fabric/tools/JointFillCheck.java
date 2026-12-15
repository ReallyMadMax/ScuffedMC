import java.awt.geom.AffineTransform;
import java.awt.image.BufferedImage;

/** A moving red/blue joint should blend across the gap, preserving open space below it. */
class JointFillCheck {
    public static void main(String[] args){
        var source=new BufferedImage(12,12,BufferedImage.TYPE_INT_ARGB);
        var arm=new BufferedImage(12,12,BufferedImage.TYPE_INT_ARGB);
        for(int y=1;y<11;y++){
            source.setRGB(3,y,0xffff0000);
            if(y==7 || y==8)continue;
            source.setRGB(4,y,0xff0000ff);
            arm.setRGB(4,y,0xff0000ff);
        }
        var fill=new JointFill(source);
        fill.move(arm,AffineTransform.getTranslateInstance(5,0));
        var patch=fill.surface();
        for(int x=4;x<9;x++){
            if(patch.getRGB(x,3)>>>24!=255)throw new AssertionError("Joint split at "+x);
            if(patch.getRGB(x,7)!=0)throw new AssertionError("Filled an intentional opening");
        }
        if(patch.getRGB(6,3)!=0xff800080)throw new AssertionError("Incorrect interpolated midpoint");
    }
}
