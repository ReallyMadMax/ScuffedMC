package steel.heritage;

import java.util.ArrayList;
import static java.lang.Math.*;
import steel.heritage.ElementMotion.Shape;

/** Static voxel surfaces in local coordinates. Only faces adjoining air survive. */
final class QuenchVolume {
    record Face(float x,float y,float z,int rgb){}
    final Face[][] sides=new Face[6][];
    final float half;
    record Strip(float left,float right,float bottom,float top){}
    final Strip[] portal;
    private static final int SWORD_GRID=33, RIFT_GRID=49;
    // Row, fracture center, left reach and right reach, from the ground up.
    private static final int[][] FAULT={
        {0,-6,0,0},{9,-3,2,6},{13,-2,8,7},{14,-2,3,10},{20,-3,9,13},
        {21,0,8,18},{23,1,12,10},{28,4,12,8},{29,1,18,8},{33,0,8,13},
        {37,4,7,4},{38,4,3,10},{41,5,4,3},{48,12,0,0}
    };
    static final int PORTAL=-1;
    private static final QuenchVolume[] CACHE=new QuenchVolume[Shape.values().length];
    static {
        for(Shape type:Shape.values()){
            int n=switch(type){
                case PUFF,WISP,FLECK -> 6;
                case DROP, ICE_DROP -> 9;
                case AMETHYST, ICE_SPIRE -> 13;
                case VENOM_FOAM -> 8;
                case ICEBERG,FROZEN_FIRE -> 21;
                case SUN, TOXIC_PLANET, ICE_WORLD, CORE_ROCK -> 15;
                case GEODE, LEFT_ROCK, RIGHT_ROCK -> 19;
                case PINNACLE -> 25;
                case STRATUM0, STRATUM1, STRATUM2, STRATUM3 -> 20;
                case VOID_PLANE -> 41;
                case BOULDER -> 15;
                case STONE, CANOPY, FROST_LEAVES, CHERRY, DECAY, CLOUD, GAS -> 7;
                case SPROUT, OCEAN_PLANET, LAVA_PLANET -> 9;
                case RINGED_PLANET -> 15;
                case DIVINE_SWORD, SABRE, GREATSWORD -> SWORD_GRID;
                default -> type.plant()?PlantCells.N:type.rift()?RIFT_GRID:type.floorFlame()?11:0;
            };
            if(n!=0)CACHE[type.ordinal()]=new QuenchVolume(type,n);
        }
    }
    static QuenchVolume get(Shape type){return CACHE[type.ordinal()];}

    private QuenchVolume(Shape type,int n){
        half=1f/n;
        int[] plant=type.plant()?PlantCells.read(type):null;
        int stride=n+2;
        int[] cells=new int[stride*stride*stride];
        for(int y=1;y<=n;y++)for(int z=1;z<=n;z++)for(int x=1;x<=n;x++)
            cells[(y*stride+z)*stride+x]=plant!=null?plant[((x-1)*n+y-1)*n+z-1]:color(type,(2.*x-1)/n-1,(y-.5)/n,(2.*z-1)/n-1);
        // Merge each scanline of the aperture into a single two-sided strip.
        var strips=new ArrayList<Strip>();
        if(type.rift() || type==Shape.VOID_PLANE)for(int y=1;y<=n;y++){
            int start=(y*stride+(n+1)/2)*stride;
            int x=1;
            while(x<=n){
                if(cells[start+x]!=PORTAL){x++;continue;}
                int left=x;
                while(cells[start+x]==PORTAL)x++;
                strips.add(new Strip((2*left-2)*half-1,(2*x-2)*half-1,(2*y-2)*half-1,2*y*half-1));
            }
        }
        portal=strips.toArray(Strip[]::new);
        // Same normal order as WandVolume.FACES: +Z, -Z, +X, -X, -Y, +Y.
        int[] offsets={stride,-stride,1,-1,-stride*stride,stride*stride};
        for(int side=0;side<6;side++){
            int d=offsets[side];
            var faces=new ArrayList<Face>();
            for(int y=1;y<=n;y++)for(int z=1;z<=n;z++)for(int x=1;x<=n;x++){
                int idx=(y*stride+z)*stride+x;
                if(cells[idx]!=0 && cells[idx+d]==0)
                    faces.add(new Face((2*x-1)*half-1,(2*y-1)*half-1,(2*z-1)*half-1,cells[idx]));
            }
            sides[side]=faces.toArray(Face[]::new);
        }
    }

    void drawPortal(PortalSurface out){
        for(Strip row:portal)for(int side=-1;side<=1;side+=2){
            float x0=side==1?row.left:row.right, x1=side==1?row.right:row.left;
            out.vertex(x0,row.bottom,0);
            out.vertex(x1,row.bottom,0);
            out.vertex(x1,row.top,0);
            out.vertex(x0,row.top,0);
        }
    }

    // Intersect sloped planes to form steep cliffs with a broad, uneven summit.
    // Lower shoulders overlap the peak, keeping every column rooted at the base.
    private static double ridge(double x,double z){
        return max(max(abs(x),abs(z)),.74*abs(x+z)+.12*abs(x-z));
    }
    private static int ice(double x,double y,double z){
        double shelf=.42-.47*ridge(x,z)+.035*sin(9*x+3*z);
        double peak=1.06-1.41*ridge(x+.12+.18*z,z-.04);
        double east=.74-1.29*ridge(x-.37,z+.19);
        double south=.55-1.17*ridge(x-.22,z-.43);
        double top=min(.91,max(max(peak,east),max(shelf,south))+.032*sin(17*x-11*z));
        if(y>top)return 0;
        if(top-y<1./21 && top>.23)return top>.58?0xf8ffff:0xc5f8ff;
        double vein=.5+.5*sin(19*x+8*z+2*y);
        double ice=y+.12*vein+.055*cos(9*z-4*y);
        return ice<.15?0x1766bf:ice<.29?0x259dde:ice<.43?0x41cbf2:
                ice<.60?0x78e8ff:ice<.79?0xa0efff:0xddfcff;
    }

    // Mirrored pixel relief for the Divine swords, tip at row zero.
    private static int sword(Shape type,int x,int y,int z){
        boolean broad=type==Shape.GREATSWORD,thin=type==Shape.SABRE;
        int gold=0xffbd26, shine=0xffef85, amber=0xc27313;
        if(z>2)return 0;
        int gem=x+abs(y-22);
        if(gem<=2 && z<=2)return gem==2?shine:gem==1?0x23cee6:0xe3ffff;
        if(z>1)return 0;
        if(x>=3 && x<=9){
            int row=22+(broad?-1:1)*max(0,x-(thin?4:6));
            if(thin && x>7)return 0;
            if(broad && x>=7 && abs(y-row)<=2)return y==row?0xb16afa:gold;
            if(y==row || y==row-1)return y==row?shine:gold;
            if(y==row-2 && x<8 && z==0)return amber;
        }
        if(y>=30 && x+abs(y-31)<=1)return y==31&&x==0?0x49edff:gold;
        if(y>=25 && y<30 && x<=1)return y==25||y==29?gold:x==0?0x634298:0x331e64;
        if(y>23 || x>min(broad?4:thin?1:2,(y+1)/2))return 0;
        if(broad)return x==4?gold:x==0?0xc792ff:x==3?0x94cbff:0xfff7d6;
        if(thin)return x==1?0x80edff:shine;
        if(x==2)return z==0?gold:0;
        if(x==0)return y>=16?shine:0xfffffc;
        return z==0?0xfff7b5:0xc2edff;
    }

    // Cut broad, sloping facets into a rounded stone. The lower edge is flat.
    private static int rock(double x,double y,double z){
        double u=x+.18*y-.06, v=z-.14*y, h=2*y-.74;
        if(u*u+.92*h*h+v*v*1.15>1.07 || abs(u-.5*v)>.99 ||
                u+v+.36*h>1.28 || v-.53*u-.14*h>.91 ||
                y>.86-.16*u+.09*v || y>.88+.22*u-.11*v)return 0;
        double grain=.035*sin(12*x+7*z)*cos(13*y-3*z);
        double light=y+.11*z-.13*x+grain;
        if(abs(y-.19*x+.11*z+.04*sin(z*6)-.54)<.035 && x>-.48)return 0xe3c5a2;
        if(light>.77)return 0xeacfa9;
        if(light>.63)return 0xc39c79;
        if(light>.43)return 0xa47a60;
        return light>.22?0x825c4c:0x59434a;
    }

    private static int planet(Shape type,double x,double y,double z){
        double d=x*x+y*y+z*z;
        if(type==Shape.RINGED_PLANET){
            double latitude=y+.35*x-.14*z;
            if(d>.30){
                if(abs(latitude)>.073 || d<.45 || d>1.03)return 0;
                return d<.69?0xffdc9d:0xff996a;
            }
            return latitude>.21?0xffdfa9:latitude>.04?0xee916c:latitude>-.16?0xffbf81:0xc56068;
        }
        if(d>1)return 0;
        if(type==Shape.OCEAN_PLANET){
            if(abs(y)>.78)return 0xc1faff;
            double patch=sin(4*x+3*z)+cos(5*y-3*x)+.6*sin(7*z-y);
            if(patch>.58)return patch>1.3?0x99e55b:0x25b98b;
            return y>0?0x44bbff:0x2964dd;
        }
        double band=y-.24*x+.07*sin(5*z);
        return band>.45?0xffaced:band>.19?0xdb6ad7:band>-.04?0xff8bba:
                band>-.36?0xac47bf:0x6338b5;
    }

    private static double reach(int frame,int x,int y){
        if(y<0 || y>=RIFT_GRID)return -1;
        int n=1;
        while(y>FAULT[n][0])n++;
        int[] lo=FAULT[n-1], hi=FAULT[n];
        double u=(double)(y-lo[0])/(hi[0]-lo[0]);
        double offset=x-(lo[1]+u*(hi[1]-lo[1]));
        int side=offset<0?2:3;
        return (lo[side]+u*(hi[side]-lo[side]))*frame/7.-abs(offset);
    }
    // A union of two torn diagonals keeps the shared center free of internal rims.
    private static double crossReach(int frame,int x,int row){
        int y=row-RIFT_GRID/2;
        double cut=1.4*sin(.82*y)+.7*sin(1.93*y);
        double distance=min(abs(x-.91*y-cut),abs(x+.91*y+.8*cut));
        return (9.8-.32*abs(y)+1.3*sin(1.4*y+.3*x))*frame/7.-distance;
    }
    private static int fissure(int frame,int x,int y,int z,boolean crossed){
        if(z>1)return 0;
        double edge=crossed?crossReach(frame,x,y):reach(frame,x,y);
        if(edge<-.55)return 0;
        // The long horizontal cuts also need a continuous lip above and below.
        if(edge>=1.35 && (crossed?
                crossReach(frame,x,y-1)<-.55 || crossReach(frame,x,y+1)<-.55 :
                reach(frame,x,y-1)<-.55 || reach(frame,x,y+1)<-.55))edge=1;

        if(edge<.45)return z==1?0xb034fc:0x6420af;
        if(edge<1.35)return z==1?0xffdeff:0xdf63ff;
        if(z!=0)return 0;
        return edge<2.15?0x8832e8:PORTAL;
    }
    private static int color(Shape type,double x,double y,double z){
        switch(type){
            case VOID_PLANE -> {
                if(abs(z)>.01)return 0;
                double r=hypot(x,2*y-1);
                return r>1?0:r>.958?0xaa28ed:r>.895?0xf497ff:PORTAL;
            }
            case STRATUM0, STRATUM1, STRATUM2, STRATUM3 -> {
                // Same grid, palette and silhouette on all four pieces. Never rescale a slice.
                int layer=min(3,(int)(5*y));
                return layer==type.ordinal()-Shape.STRATUM0.ordinal()?rock(x,y,z):0;
            }
            case PINNACLE -> {
                // A leaning, faceted crag with slanted mineral seams.
                double u=x-.26*(y-.32),v=z+.17*y;
                double width=.72*pow(1-y,.78)+.022;
                double ridge=max(abs(u),max(abs(v)*1.13,abs(u-.68*v)*.93));
                if(ridge>width || abs(u+v)>width*1.32)return 0;
                double layer=y+.21*x-.08*z+.024*sin(z*12);
                if(abs(layer-.34)<.026 || abs(layer-.70)<.025)return 0xe4ba8b;
                double light=y-.27*u+.12*v+.05*sin(22*layer);
                return light>.78?0xeacfa9:light>.57?0xc39c79:light>.39?0xa47a60:light>.19?0x825c4c:0x59434a;
            }
            case BOULDER, STONE -> {return rock(x,y,z);}
            case CANOPY, FROST_LEAVES, CHERRY, DECAY, CLOUD, GAS -> {
                double grain=sin(13*x+7*z+5*y)*cos(19*z-8*y);
                double height=(2*y-1)*1.24;
                if(x*x+height*height+z*z>1.02+.17*grain)return 0;
                double sun=y+.15*grain-.065*x;
                if(type==Shape.FROST_LEAVES)return sun<.4?0x307ac1:sun<.64?0x5bcfff:sun<.82?0xa3f4ff:0xf0ffff;
                if(type==Shape.DECAY)return sun<.33?0x07050c:sun<.63?0x130c1e:sun<.8?0x22112f:0x412044;
                if(type==Shape.CHERRY)return sun<.33?0xc53773:sun<.63?0xf479ac:sun<.8?0xffaac7:0xffd9e5;
                if(type==Shape.CLOUD)return sun<.33?0x31344e:sun<.63?0x49546b:sun<.8?0x687390:0x97a4b5;
                if(type==Shape.GAS)return sun<.33?0x23612a:sun<.63?0x529321:sun<.8?0x91c929:0xd9f85e;
                return sun<.32?0x146043:sun<.48?0x228943:sun<.63?0x4cbb37:
                        sun<.79?0x81d536:0xc0ec56;
            }
            case SPROUT -> {
                if(abs(z)>.49*(1-x*x)+.08 || abs(2*y-1-.36*(x+1)+.25*abs(z))>.15)return 0;
                return abs(z)<.1?0xa3e745:z<0?0x3bb241:0x1e813a;
            }
            case OCEAN_PLANET, RINGED_PLANET, LAVA_PLANET -> {return planet(type,x,2*y-1,z);}
            default -> {}
        }
        if(type.rift())return fissure(type.riftFrame(),(int)round(x*RIFT_GRID/2),(int)(y*RIFT_GRID),
                (int)round(abs(z)*RIFT_GRID/2),type.crossed());
        if(type==Shape.DIVINE_SWORD || type==Shape.SABRE || type==Shape.GREATSWORD)return sword(type,(int)round(abs(x)*SWORD_GRID/2),
                (int)(y*SWORD_GRID),(int)round(abs(z)*SWORD_GRID/2));
        if(type==Shape.ICEBERG || type==Shape.FROZEN_FIRE)return ice(x,y,z);
        if(type==Shape.ICE_SPIRE){
            double radius=.34*min(1,1.68*(1-y));
            if(abs(x)+.78*abs(z)>radius)return 0;
            return y>.77?0xf6ffff:x<-.08?0x3491ec:z>0?0x8ff4ff:0x54cfff;
        }
        if(type==Shape.AMETHYST){
            double width=.43*min(1,3.2*(1-y));
            if(max(abs(x),.5*abs(x)+.866*abs(z))>width)return 0;
            if(y>.82)return 0xf0baff;
            return x>.12?0xba6aff:z<0?0x9136df:0x5b17ac;
        }
        if(type==Shape.LEFT_ROCK || type==Shape.RIGHT_ROCK){
            boolean left=x<.08*sin(16*y+5*z);
            return left==(type==Shape.LEFT_ROCK)?rock(x,y,z):0;
        }
        if(type==Shape.GEODE || type==Shape.CORE_ROCK || type==Shape.ICE_WORLD){
            double h=2*y-1,r=sqrt(x*x+h*h+z*z);
            if(r>1)return 0;
            double seam=abs(sin(6*x+4*h+sin(8*z))+cos(3*z-6*h));
            if(type==Shape.ICE_WORLD)return seam<.27?0xe4ffff:h>.51?0xb8eeff:z>.15?0x4995eb:0x4270cd;
            if(type==Shape.CORE_ROCK)return seam<.18?0xffb3f9:seam<.4?0xaa55f2:h>.3?0x655183:0x372953;
            // The cavity opens along local -Z.
            if(z<-.24 || r<.68)return 0;
            if(r<.81)return seam<.54?0x592282:0x8036bd;
            return r<.89?0xb8a0d4:h>.18?0x75605b:0x4b4042;
        }
        if(type==Shape.TOXIC_PLANET){
            y=2*y-1;
            if(x*x+y*y+z*z>1)return 0;
            double band=sin(16*y+1.5*sin(5*x+3*z));
            return band<-.42?0x206738:band<.2?0x56ac27:band<.84?0x93d514:0xd3f538;
        }
        if(type==Shape.SUN){
            double v=2*y-1;
            if(x*x+v*v+z*z>1)return 0;
            double grain=sin(12*x+4*v)*cos(11*z-6*v)+.3*sin(24*v+z);
            return grain>.65?0xfff8b8:grain>.05?0xffdc48:grain>-.62?0xffa613:0xff6a09;
        }
        double r=hypot(x,z);
        if(type==Shape.VENOM_FOAM){
            // A half sphere rests flush on the impact plane.
            if(r*r+4*y*y>1)return 0;
            if(x<0 && x>-.55 && z<0 && z>-.55 && y>.34)return 0xe6ff97;
            return y<.14?0x478e12:y<.28?0x75c51a:y<.4?0x9fe92b:0xbef743;
        }
        if(type==Shape.DROP || type==Shape.ICE_DROP){
            double width=y<.34?.68*sqrt(1-pow(1-y/.34,2)):.68*(1-y)/.66;
            if(r>width)return 0;
            if(x<-.2 && y>.27 && y<.56 && abs(z)>.15)return 0xe2ffff;
            return y<.22?0x1468ed:y<.47?0x1ca9ff:y<.72?0x45dfff:0xa2faff;
        }
        if(!type.floorFlame()){
            double d=hypot(r,2*y-1);
            double noise=sin(x*17+y*43+z*9);
            boolean solid=switch(type){
                case PUFF -> d<.77+.14*noise;
                case WISP -> d<1 && d>.55 && noise>.22;
                case FLECK -> d<1.17 && noise>.982;
                default -> false;
            };
            return !solid?0:y<.36?0x93bacf:y<.55?0xd5ebf4:0xffffff;
        }
        // A hot core and five tapering tongues, each with its own sway and height.
        double t=(type.ordinal()-Shape.BURN0.ordinal())*PI/4;
        double heat=0;
        for(int i=0;i<6;i++){
            double a=i*2*PI/5,p=t+i*4.31;
            double length=i==0?.91+.09*sin(2*t):.57+.21*sin(2*p)+.1*cos(3*p);
            double u=y/length;
            double axis=i==0?0:.44+.08*sin(7*y+p);
            double dx=x-axis*cos(a)-y*.23*sin(8*y-2*t+i);
            double dz=z-axis*sin(a)-y*.18*cos(6*y-t+i);
            double edge=hypot(dx,dz)/(i==0?.48:.36);
            double density=1-u-edge*(.86+.14*sin(17*y-3*t+i));
            if(density>-.08)heat=max(heat,.14+.75*(1-u)+.24*density);
        }
        return heat==0?0:heat>.94?0xfff6bd:heat>.76?0xffd836:heat>.58?0xff870c:heat>.38?0xff4808:0xf52904;
    }
}
