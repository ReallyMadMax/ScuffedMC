package steel.heritage;

/** Verify both legal layouts and retrieval from over-budget vanilla tables. */
public final class SocketLayoutCheck {
    public static void main(String[] args){
        for(int occupied=0;occupied<16;occupied++)for(int id=1;id<=3;id++){
            for(int wood=0;wood<=1;wood++)
                checkPhoenix(occupied,id,wood);
        }
        checkOrder();
        checkFreePlacement();
        SocketLayout board=new SocketLayout();
        int[] costs=new int[10];
        for(int variant=0;variant<2048;variant++){
            int bits=variant;
            for(int i=1;i<=9;i++){
                if(i==5)continue;
                if(i<=3){costs[i]=new int[]{0,1,2,4}[bits&3];bits>>=2;}
                else{costs[i]=(i==4?-1:1)*(bits&1);bits>>=1;}
            }
            board.update(costs);
            check(board,costs);
            for(int id=1;id<=9;id++)if(board.node(id)!=null){
                int x=board.node(id).x();
                board.drag(id,x,105);
                check(board,costs);
                board.drag(id,x,32);
                check(board,costs);
            }
        }
        System.out.println("2048 ingredient combinations and drag reorders passed");
    }
    static void checkFreePlacement(){
        for(int item:new int[]{1,2,3,6,7,8,9})for(int target:new int[]{1,2,3,4,6,7,8,9}){
            for(int size:new int[]{1,2,4}){
                if(item>=6 && size>1)continue;
                var grid=new SocketLayout();
                int[] costs=new int[10];
                grid.animate(costs,0);
                var wanted=grid.node(target);
                grid.place(item,target);
                costs[item]=size;
                grid.animate(costs,1);
                grid.animate(costs,500);
                var placed=grid.node(item);
                if((placed.x()<156)!=(wanted.x()<156) || size==1 && (placed.x()!=wanted.x() || placed.y()!=wanted.y()))
                    throw new AssertionError("Moved drop from "+wanted+" to "+placed);
                check(grid,costs);
                if(!grid.drag(item,312-placed.x(),placed.y()))throw new AssertionError("Cannot cross board");
                if((grid.node(item).x()<156)==(wanted.x()<156))throw new AssertionError("Wrong side after drag");
                check(grid,costs);
            }
        }
    }

    static void checkOrder(){
        SocketLayout board=new SocketLayout();
        int[] costs=new int[10];
        costs[1]=4;
        costs[4]=SocketLayout.LEGACY_WOOD;
        costs[7]=costs[9]=1;
        board.animate(costs,0);
        var end=board.node(9);
        if(!board.drag(7,end.x(),end.y()))throw new AssertionError("Drag failed");
        int[] contents={0,0,0,0,0,0,0,7,0,9};
        board.commit((a,b)->{
            int temp=contents[a];
            contents[a]=contents[b];
            contents[b]=temp;
        },costs);
        if(contents[7]!=9 || contents[9]!=7 || !end.equals(board.node(9))
            || board.node(7).y()>=board.node(9).y())throw new AssertionError("Recipe and visual order differ");
    }

    static void checkPhoenix(int occupied,int id,int wood){
        SocketLayout grid=new SocketLayout();
        int[] costs=new int[10];
        costs[4]=wood==0?0:SocketLayout.LEGACY_WOOD;
        for(int i=6;i<=9;i++)costs[i]=(occupied>>(i-6))&1;
        grid.animate(costs,0);
        grid.drag(6,222,102);
        SocketLayout.Node[] before=new SocketLayout.Node[10];
        for(int i=6;i<=9;i++)before[i]=grid.node(i);
        for(int step=0;step<2;step++){
            costs[id]=step==0?4:0;
            for(int ms=0;ms<=420;ms+=10){
                grid.animate(costs,500*step+ms);
                for(int i=6;i<=9;i++){
                    var old=before[i];
                    var n=grid.hit(old.x(),old.y());
                    if(n==null || n.x()!=old.x() || n.y()!=old.y() || n.width()!=22 ||
                        (costs[i]!=0 || wood==0) && n.id()!=i)
                        throw new AssertionError("Right arc shifted at "+ms+"ms: "+old+" became "+n);
                }
                if(step==0 && ms==150 && (grid.node(id).width()<=22 || grid.node(id).width()>=40 ||
                    grid.departing(id==1?2:1)==null))throw new AssertionError("Abrupt merge");
            }
            check(grid,costs);
        }
    }
    static void check(SocketLayout grid,int[] costs){
        int empty=0,left=0,unique=0;
        for(int i=1;i<=9;i++){
            var n=grid.node(i);
            if(n==null){
                if(costs[i]!=0)throw new AssertionError("Lost item "+i);
                continue;
            }
            if(costs[i]==0)empty++;
            if(i!=4 && n.x()<156)left++;
            if(costs[i]==4)unique++;
            if(n.left()<20||n.left()+n.width()>292||n.top()<19||n.top()+n.height()>117)
                throw new AssertionError("Outside board "+n);
            for(int x:new int[]{n.left(),n.left()+n.width()-1})
                for(int y:new int[]{n.top(),n.top()+n.height()-1})
                    if(n!=grid.hit(x,y))throw new AssertionError("Overlap "+n+" with "+grid.hit(x,y));
        }
        int used=0, occupied=0;
        for(int i:new int[]{1,2,3,6,7,8,9})if(costs[i]>0){used+=costs[i];occupied++;}
        boolean legacy=costs[4]==SocketLayout.LEGACY_WOOD;
        if(grid.used()!=used || legacy && (grid.node(4)==null || grid.node(4).x()!=123))throw new AssertionError("Wood must be independent");
        if(empty!=Math.min((legacy?7:8)-occupied,Math.max(0,8-grid.used())))throw new AssertionError("Incorrect open socket count");
        if(unique>0 && used<=8){
            for(int i=1;i<=3;i++)if(costs[i]==4){
                var n=grid.node(i);
                if(n.y()!=67 || n.width()!=40 || n.height()!=40)throw new AssertionError("Unique footprint "+n);
            }
        }
    }
}
