import java.awt.geom.AffineTransform;
import java.awt.image.BufferedImage;

import static java.lang.Math.*;

/** Remember where the cutouts took adjacent texels. Reconstruct the surface
 * between them behind the moving layers, leaving original empty spaces open. */
final class JointFill {
    private final int size;
    private final int[] colors;
    private final double[] x,y;
    private final int[] parts;
    private int partId;

    JointFill(BufferedImage source){
        size=source.getWidth();
        colors=source.getRGB(0,0,size,size,null,0,size);
        x=new double[colors.length];
        y=new double[colors.length];
        parts=new int[colors.length];
        for(int i=0;i<colors.length;i++){
            x[i]=i%size+.5;
            y[i]=i/size+.5;
        }
    }

    void move(BufferedImage part,AffineTransform transform){
        for(int row=0;row<size;row++)moveRow(part,transform,row);
    }

    void moveRow(BufferedImage part,AffineTransform transform,int row){
        if(row==0)partId++;
        for(int col=0;col<size;col++){
            if(part.getRGB(col,row)>>>24==0)continue;
            int i=row*size+col;
            parts[i]=partId;
            x[i]=(col+.5)*transform.getScaleX()+(row+.5)*transform.getShearX()+transform.getTranslateX();
            y[i]=(col+.5)*transform.getShearY()+(row+.5)*transform.getScaleY()+transform.getTranslateY();
        }
    }



    BufferedImage surface(){
        var image=new BufferedImage(size,size,BufferedImage.TYPE_INT_ARGB);
        for(int row=0;row<size-1;row++)for(int col=0;col<size-1;col++){
            int a=row*size+col,b=a+1,c=a+size,d=c+1;
            if(parts[a]==parts[b] && parts[a]==parts[c] && parts[a]==parts[d])continue;
            // Use the diagonal that keeps a transparent corner out of the seam.
            if((colors[a]>>>24)==0 || (colors[d]>>>24)==0){
                triangle(image,a,b,c);
                triangle(image,b,c,d);
            }else{
                triangle(image,a,b,d);
                triangle(image,a,c,d);
            }
        }
        return image;
    }

    // Barycentric interpolation extends the local shading across each exposed joint.
    private void triangle(BufferedImage image,int a,int b,int c){
        if((colors[a]>>>24)==0 || (colors[b]>>>24)==0 || (colors[c]>>>24)==0)return;
        double bx=x[b]-x[a],by=y[b]-y[a],cx=x[c]-x[a],cy=y[c]-y[a];
        double det=bx*cy-by*cx;
        if(abs(det)<1e-6)return;
        int left=max(0,(int)min(x[a],min(x[b],x[c]))),right=min(size-1,(int)max(x[a],max(x[b],x[c])));
        int top=max(0,(int)min(y[a],min(y[b],y[c]))),bottom=min(size-1,(int)max(y[a],max(y[b],y[c])));
        for(int j=top;j<=bottom;j++)for(int i=left;i<=right;i++){
            double dx=i+.5-x[a],dy=j+.5-y[a];
            double u=(dx*cy-dy*cx)/det,v=(dy*bx-dx*by)/det,w=1-u-v;
            if(min(w,min(u,v))< -1e-6)continue;
            int rgb=0xff000000;
            for(int shift=0;shift<=16;shift+=8){
                double value=w*(colors[a]>>shift&255)+u*(colors[b]>>shift&255)+v*(colors[c]>>shift&255);
                rgb|=(int)round(value)<<shift;
            }
            image.setRGB(i,j,rgb);
        }
    }
}
