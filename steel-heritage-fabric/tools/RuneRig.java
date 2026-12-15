import java.awt.*;
import java.awt.image.BufferedImage;
import static java.lang.Math.*;

/** Cutout animation for the Unique row. Pivots and outlines use 96px cell coordinates. */
final class RuneRig {
    private static final int SIZE=96;
    private final BufferedImage body=layer(), frame=layer();
    private final Graphics2D g=frame.createGraphics();
    private final JointFill joints;
    private final double phase,beat;
    private static BufferedImage layer(){
        return new BufferedImage(SIZE,SIZE,BufferedImage.TYPE_INT_ARGB);
    }

    RuneRig(BufferedImage atlas,int element,double t){
        phase=2*PI*t;
        beat=sin(phase);
        body.setData(atlas.getSubimage(element*SIZE,7*SIZE,SIZE,SIZE).getData());
        // Mask the original chart before joint reconstruction so it cannot bridge these gaps.
        if(element==2)clearGolemBackground();
        if(element==7)trimSeraph();
        joints=new JointFill(body);
        g.setRenderingHint(RenderingHints.KEY_INTERPOLATION,RenderingHints.VALUE_INTERPOLATION_BILINEAR);
    }

    private void clearGolemBackground(){
        // The blue-gray chart is enclosed by the limbs, out of reach of PackRunes' flood fill.
        for(int y=39;y<86;y++)for(int x=23;x<=71;x++){
            int rgb=body.getRGB(x,y);
            if((rgb&255)>(rgb>>16&255))body.setRGB(x,y,0);
        }
        // In the resting pose the right fist touches the knee. Separate their outlines
        // so the joint filler does not stretch the knee as the fist swings away.
        for(int y=64;y<=69;y++)body.setRGB(67+(y-64)/3,y,0);
        // Remove the dark strip of ground between the boots as well.
        for(int y=84;y<=92;y++)for(int x=45;x<55;x++)body.setRGB(x,y,0);
    }

    private void trimSeraph(){
        // Trace one side of the feathers and robe. Keep the circular halo around the head.
        var outline=new Polygon();
        int[] side={48,18,41,19,37,22,36,27,32,24,23,19,11,9,
            10,16,12,24,17,31,22,39,6,38,8,45,15,50,25,53,30,53,
            24,58,16,74,26,70,34,64,38,59,36,69,30,76,40,83,45,85,46,90,48,90};
        for(int i=0;i<side.length;i+=2)outline.addPoint(side[i],side[i+1]);
        for(int i=side.length-2;i>=0;i-=2)outline.addPoint(SIZE-side[i],side[i+1]);
        for(int y=0;y<SIZE;y++)for(int x=0;x<SIZE;x++)
            if(!outline.contains(x+.5,y+.5))body.setRGB(x,y,0);
    }

    // Leave a small overlap at each joint so it stays connected throughout the stroke.
    private BufferedImage cut(int px,int py,int... points){
        var polygon=new Polygon();
        for(int i=0;i<points.length;i+=2)polygon.addPoint(points[i],points[i+1]);
        var part=layer();
        for(int y=0;y<SIZE;y++)for(int x=0;x<SIZE;x++){
            if(!polygon.contains(x+.5,y+.5))continue;
            part.setRGB(x,y,body.getRGB(x,y));
            if((x-px)*(x-px)+(y-py)*(y-py)>20)body.setRGB(x,y,0);
        }
        return part;
    }

    private void pivot(int x,int y,double degrees,double width,double height,int... points){
        var part=cut(x,y,points);
        var saved=g.getTransform();
        g.translate(x,y);
        g.rotate(toRadians(degrees));
        g.scale(width,height);
        g.translate(-x,-y);
        joints.move(part,g.getTransform());
        g.drawImage(part,0,0,null);
        g.setTransform(saved);
    }

    private void wing(int side,int x,int y,double stroke,int... points){
        // Fold in on the upstroke, then sweep down from the shoulder.
        pivot(x,y,side*(stroke*23-3),.86+.07*stroke,1-.26*stroke,points);
    }

    // Each strip follows the previous one with a phase delay, from root to tip.
    private void curl(int x,int y,double length,double amplitude,double offset,int... points){
        var part=cut(x,y,points);
        for(int row=0;row<SIZE;row++){
            double d=max(0,min(1,(row-y)/length));
            double shift=amplitude*d*sin(phase+offset-3*d);
            var saved=g.getTransform();
            g.translate(shift,0);
            joints.moveRow(part,g.getTransform(),row);
            g.drawImage(part,0,row,SIZE,row+1,0,row,SIZE,row+1,null);
            g.setTransform(saved);
        }
    }

    private void voidBeast(){
        curl(37,36,-25,7,0, 20,0,38,0,38,22,40,37,34,39,26,29,25,17,20,17);
        curl(55,36,-25,7,3, 50,0,67,0,67,23,60,32,54,38,50,35);
        curl(37,55,30,7,1, 10,66,23,59,32,59,38,54,40,58,28,68,28,90,10,90);
        curl(44,56,32,6,3, 28,70,39,61,42,55,47,56,46,92,28,92);
        curl(52,56,34,7,5, 47,57,53,56,60,70,61,92,46,92);
        curl(58,54,31,6,2, 54,55,58,54,65,62,70,68,82,84,80,92,62,92,60,70);
        pivot(32,52,14*beat,1,1, 5,51,23,51,32,50,32,57,22,59,6,65);
        pivot(61,52,-14*sin(phase+.8),1,1, 60,49,71,52,91,49,92,65,76,65,61,56);
        // Close the iris briefly, leaving the surrounding dark socket intact.
        double open=min(1,abs(phase-4.6)*2.8);
        var eye=cut(-10,-10, 35,47,39,39,48,37,57,42,58,50,53,56,40,56);
        g.setColor(new Color(32,9,59));
        g.fillOval(35,37,24,20);
        int h=max(1,(int)round(20*open));
        g.drawImage(eye,35,47-h/2,59,47-h/2+h,35,37,59,57,null);
    }

    BufferedImage pose(int element){
        double stroke=(1-cos(phase*2))/2;
        switch(element){
            case 1 -> { // Sea serpent arches its neck above the waves.
                pivot(54,45,10*beat,1,1, 12,0,80,0,71,39,58,50,43,45,19,47);
                curl(53,64,26,5,2, 0,66,24,68,43,83,75,69,96,65,96,96,0,96);
            }
            case 2 -> { // Golem rocks its fists in opposition.
                pivot(28,31,9*beat,1,1, 0,0,34,0,30,30,31,40,28,53,25,64,26,78,0,82);
                pivot(69,31,9*beat,1,1, 64,0,96,0,96,82,71,78,69,70,68,64,69,59,69,46,64,38);
                pivot(45,26,-7*beat,1,1, 33,0,56,0,53,23,45,30,36,24);
            }
            case 3 -> { // Griffin
                wing(-1,31,49,stroke, 0,0,26,0,30,33,27,42,32,51,23,53,0,45);
                wing(1,49,53,stroke, 55,31,96,0,96,45,67,55,51,61,45,54);
            }
            case 4 -> { // Frost queen raises her staff, hair streaming behind.
                pivot(23,45,9*beat,1,1, 0,0,31,0,27,36,30,49,32,91,25,91,19,54,0,30);
                curl(58,26,32,6,0, 55,9,96,8,96,60,68,53,57,40);
            }
            case 5 -> { // Thunder god brandishes his bolt.
                pivot(75,38,7*beat,1,1, 70,0,96,0,89,38,76,41,71,37);
                pivot(33,44,13*beat,1,1, 3,51,24,46,32,38,37,46,24,67,5,68);
            }
            case 6 -> voidBeast();
            case 7 -> { // Seraph's upper and lower wings move out of phase.
                for(int side:new int[]{-1,1}){
                    int edge=side<0?0:96,root=48+side*10;
                    wing(side,root,40,stroke, edge,0,root+side*14,0,root+side*14,16,root+side*5,22,root,40,root+side*6,52,edge,53);
                    pivot(root,56,side*12*beat,.93,1, edge,53,root,52,root+side*3,68,edge,82);
                }
            }
            case 8 -> { // Demon
                wing(-1,33,34,.65*stroke, 0,0,31,0,34,33,29,51,0,73);
                wing(1,62,34,.65*stroke, 65,0,96,0,96,73,67,51,61,33);
            }
            case 9 -> { // Dryad opens her arms.
                pivot(33,42,15*beat,1,1, 0,47,28,41,33,37,36,48,14,75,0,72);
                pivot(62,42,-15*beat,1,1, 96,47,68,41,62,37,59,48,82,75,96,72);
                pivot(48,29,6*beat,1,1, 26,0,70,0,65,22,54,32,41,32,29,23);
            }
            case 10 -> { // Hydra heads lunge in sequence.
                pivot(51,38,13*beat,1,1, 31,0,65,0,59,34,47,43,39,39,42,24,31,25);
                pivot(36,45,14*sin(phase+2.1),1,1, 0,17,29,16,41,35,37,48,30,49,18,36,0,40);
                pivot(32,57,15*sin(phase+4.2),1,1, 0,41,21,39,34,50,30,61,0,72);
            }
            case 11 -> { // Star dragon
                wing(-1,37,48,stroke, 0,0,30,0,32,33,40,44,34,52,18,59,0,75);
                wing(1,57,47,stroke, 63,0,96,0,96,75,70,56,54,49,61,34);
                pivot(48,39,8*beat,1,1, 29,0,61,0,59,38,46,42,29,38);
            }
        }
        g.drawImage(body,0,0,null);
        g.setComposite(AlphaComposite.DstOver);
        g.drawImage(joints.surface(),0,0,null);
        g.dispose();
        return frame;
    }
}
