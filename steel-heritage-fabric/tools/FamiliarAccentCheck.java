import steel.heritage.FamiliarMotion;

/** Check the highlight anchors against the exposed front faces of the live rigs. */
final class FamiliarAccentCheck {
    public static void main(String[] args){
        int count=0;
        for(var kind:FamiliarMotion.values()){
            var model=new BakeFamiliars(kind);
            if(kind.accents().size()<2)throw new AssertionError(kind);
            for(var a:kind.accents()){
                int front=model.bones.get(a.part()).skin().stream()
                    .filter(p->p.side()==5 && p.x()==a.x() && -p.y()==a.y())
                    .mapToInt(BakeFamiliars.Surface::z).max().orElse(-100);
                if(front!=a.z())throw new AssertionError(kind+" "+a+" front="+front);
                if(a.pulse(0)!=a.pulse(FamiliarMotion.PERIOD) || a.star(-a.phase())!=a.size())
                    throw new AssertionError(kind+" pulse");
                count++;
            }
        }
        System.out.println("Verified "+count+" highlights on "+FamiliarMotion.values().length+" rigs");
    }
}
