package steel.heritage;

/** One vote per slot occupied by an element. Round only after summing all inputs. */
final class GemPalette {
    static final int UNBOUND=0xe6e1ff;
    private int red,green,blue,total;

    void add(int rgb,int slots){
        if(slots!=2 && slots!=4)slots=1;
        red+=((rgb>>>16)&255)*slots;
        green+=((rgb>>>8)&255)*slots;
        blue+=(rgb&255)*slots;
        total+=slots;
    }

    int color(){
        if(total==0)return UNBOUND;
        return (average(red)<<16)|(average(green)<<8)|average(blue);
    }

    private int average(int sum){return (sum+total/2)/total;}
}
