package steel.heritage;

import java.util.Arrays;

/** The recipe IDs stay stable. Only visible sockets and their links get positions. */
final class SocketLayout {
    static final int CAPACITY=8, PITCH=18;
    private static final int HALF=CAPACITY/2, CENTER_Y=67;
    private static final int[] INPUTS={1,2,3,4,6,7,8,9};
    private final int[] order=INPUTS.clone();
    private final int[] costs=new int[10];
    private final int[] bank={0,-1,-1,-1,-1,0,1,1,1,1};
    // Old wands stored an extra wood item beside the stick. It must remain
    // retrievable even if large runes fill both banks.
    static final int LEGACY_WOOD=-1;
    private int pinned;
    private final Node[] nodes=new Node[10];
    private static final int MOVE_MS=390, COLLAPSE_MS=300;
    private final Node[] from=new Node[10],goal=new Node[10],departing=new Node[10];
    private final long[] started=new long[10];
    private boolean initialized;
    private int used;

    record Node(int id,int x,int y,int width,int height) {
        int left(){return x-width/2;}
        int top(){return y-height/2;}
        boolean contains(double mx,double my){
            return mx>=left() && mx<left()+width && my>=top() && my<top()+height;
        }
    }

    int used(){return used;}
    Node node(int id){return nodes[id];}
    Node hit(double x,double y){
        for(Node n:nodes)if(n!=null && n.contains(x,y))return n;
        return null;
    }

    boolean update(int[] current){
        if(initialized && pinned==0 && Arrays.equals(current,costs))return false;
        initialized=true;
        System.arraycopy(current,0,costs,0,costs.length);
        layout();
        return true;
    }

    Node departing(int id){return departing[id];}
    boolean moving(int id){return !java.util.Objects.equals(nodes[id],goal[id]);}

    private static double ease(long elapsed,int duration){
        double t=Math.clamp((double)elapsed/duration,0.,1.);
        return t*t*t*(10+t*(6*t-15));
    }
    private static int lerp(int a,int b,double t){return a+(int)Math.round((b-a)*t);}
    private static Node interpolate(Node a,Node b,double t){
        return new Node(a.id,lerp(a.x,b.x,t),lerp(a.y,b.y,t),
            lerp(a.width,b.width,t),lerp(a.height,b.height,t));
    }
    private static boolean sameSide(Node a,Node b){
        return a!=null && b!=null && (a.x<WandScreen.CENTER)==(b.x<WandScreen.CENTER);
    }

    // Removed sockets are purely visual while they retract. They cannot accept clicks.
    boolean animate(int[] current,long now){
        if(!initialized){
            update(current);
            System.arraycopy(nodes,0,goal,0,nodes.length);
            System.arraycopy(nodes,0,from,0,nodes.length);
            return true;
        }
        boolean changed=pinned!=0 || !Arrays.equals(costs,current);
        if(changed){
            Node[] visible=nodes.clone();
            update(current);

            for(int id:INPUTS){
                Node next=nodes[id],old=visible[id];
                if(java.util.Objects.equals(goal[id],next)){
                    nodes[id]=old;
                    continue;
                }
                started[id]=now;
                goal[id]=next;
                from[id]=old!=null?old:departing[id];

                departing[id]=null;
            }
        }
        for(int id:INPUTS){
            Node a=from[id],b=goal[id];
            long elapsed=now-started[id];
            if(b==null){
                if(a==null)continue;
                if(elapsed>=COLLAPSE_MS){
                    from[id]=departing[id]=null;
                }else{
                    Node focus=null;
                    for(Node n:goal)if(sameSide(n,a) && (focus==null || n.width>focus.width))focus=n;
                    int x=focus==null?a.x:focus.x,y=focus==null?a.y:focus.y;
                    departing[id]=interpolate(a,new Node(id,x,y,0,0),ease(elapsed,COLLAPSE_MS));
                }
            }else if(elapsed<MOVE_MS && !b.equals(a)){
                if(!sameSide(a,b))a=new Node(id,b.x,b.y,0,0);
                nodes[id]=interpolate(a,b,ease(elapsed,MOVE_MS));
                changed=true;
            }else if(nodes[id]!=b || a!=b){
                nodes[id]=b;
                from[id]=b;
                changed=true;
            }
        }
        return changed;
    }

    // The recipe slots are typed, but the visible sockets are not.
    // Exchange empty slot identities before the item enters the menu so its
    // animation starts exactly where the player dropped it.
    void place(int id,int target){
        if(id==5 || target==5 || costs[id]==LEGACY_WOOD || costs[target]==LEGACY_WOOD)return;
        if(target!=id){
            exchange(id,target);
            for(Node[] layer:new Node[][]{nodes,goal,from,departing}){
                Node a=layer[id],b=layer[target];
                layer[id]=rename(b,id);
                layer[target]=rename(a,target);
            }
            long time=started[id];started[id]=started[target];started[target]=time;
        }
        pinned=id;
    }

    private static Node rename(Node n,int id){
        return n==null?null:new Node(id,n.x,n.y,n.width,n.height);
    }

    private void exchange(int a,int b){
        for(int i=0;i<order.length;i++){
            if(order[i]==a)order[i]=b;
            else if(order[i]==b)order[i]=a;
        }
        int side=bank[a];bank[a]=bank[b];bank[b]=side;
    }

    int nextOpen(){
        int balance=0;
        for(int id:order)balance+=costs[id]*bank[id];
        int first=0;
        for(int id:order)if(bank[id]!=0 && costs[id]==0){
            if(first==0)first=id;
            if(bank[id]*balance<=0)return id;
        }
        return first;
    }

    private void layout(){
        Arrays.fill(nodes,null);
        if(costs[4]==LEGACY_WOOD){
            nodes[4]=new Node(4,123,34,22,22);
            bank[4]=0;
        }
        used=0;
        for(int id:INPUTS)used+=Math.max(0,costs[id]);
        if(used>CAPACITY){
            // Show every ingredient of an over-budget vanilla recipe for retrieval.
            for(int id:INPUTS)bank[id]=costs[id]<=0?0:id<4?-1:1;
        }else{
            // At most 256 partitions. Keep the requested side, then minimize
            // movement of already seated items when a large rune needs space.
            int best=Integer.MAX_VALUE,chosen=0;
            for(int mask=0;mask<(1<<order.length);mask++){
                int left=0,right=0,score=0;
                for(int i=0;i<order.length;i++){
                    int id=order[i];
                    if(costs[id]<=0)continue;
                    int side=(mask&(1<<i))==0?-1:1;
                    if(side<0)left+=costs[id];else right+=costs[id];
                    if(bank[id]!=side)score+=id==pinned?100:1;
                }
                if(left<=HALF && right<=HALF && score<best){
                    best=score;chosen=mask;
                    if(score==0)break;
                }
            }
            int left=HALF,right=HALF;
            for(int i=0;i<order.length;i++){
                int id=order[i];
                if(costs[id]<=0)continue;
                bank[id]=(chosen&(1<<i))==0?-1:1;
                if(bank[id]<0)left-=costs[id];else right-=costs[id];
            }
            for(int id:order)if(costs[id]==0){
                if(bank[id]<0 && left>0)left--;
                else if(bank[id]>0 && right>0)right--;
                else bank[id]=0;
            }
            for(int id:order)if(bank[id]==0 && costs[id]==0){
                if(left>right){bank[id]=-1;left--;}
                else if(right>0){bank[id]=1;right--;}
            }
        }
        pinned=0;
        // Modifiers read top to bottom on the left, then on the right.
        int[] previous=order.clone();
        int n=0;
        for(int side:new int[]{-1,1,0})for(int id:previous)if(bank[id]==side)order[n++]=id;
        distribute(-1);
        distribute(1);
    }

    private void distribute(int side){
        int count=0,totalHeight=0;
        for(int id:order)if(bank[id]==side){
            count++;
            totalHeight+=height(id);
        }
        int index=0;
        for(int id:order)if(bank[id]==side){
            int w=costs[id]>1?22+PITCH:22,h=height(id);
            // Each additional connection widens the fan by 32 degrees.
            // A single node sits on the horizontal axis of its side.
            double angle=Math.toRadians((index-(count-1)*.5)*32);
            int x=WandScreen.CENTER+side*(int)Math.round(99*Math.cos(angle));
            int y=CENTER_Y+(int)Math.round(47*Math.sin(angle));
            if(count==1)x=WandScreen.CENTER+side*84;
            if(count>=3 && totalHeight>count*22){
                // Recovery layout for over-budget recipes from the vanilla grid.
                x=WandScreen.CENTER+side*(65+44*(index%2));
                y=CENTER_Y-22+44*(index/2);
            }else if(count==2 && totalHeight>44){
                y=CENTER_Y+(index==0?-22:22);
            }
            nodes[id]=new Node(id,x,y,w,h);
            index++;
        }
    }

    private int height(int id){return costs[id]==4?22+PITCH:22;}

    // The vanilla crafting recipe reads occupied inputs in ascending slot order.
    // Reassign their visual IDs after a drag so each item remains under its node.
    private boolean sortOccupied(java.util.function.BiConsumer<Integer,Integer> swap){
        boolean changed=false;
        for(int i=0;i<order.length;i++){
            int a=order[i];
            if(a==4 || costs[a]==0)continue;
            int lowest=i;
            for(int j=i+1;j<order.length;j++){
                int b=order[j];
                if(b!=4 && costs[b]>0 && (a<4)==(b<4) && b<order[lowest])lowest=j;
            }
            if(lowest==i)continue;
            int b=order[lowest];
            if(swap!=null)swap.accept(a,b);
            exchange(a,b);
            changed=true;
        }
        return changed;
    }

    void commit(java.util.function.BiConsumer<Integer,Integer> swap,int[] current){
        if(!sortOccupied(swap))return;
        System.arraycopy(current,0,costs,0,costs.length);
        layout();
        System.arraycopy(nodes,0,goal,0,nodes.length);
        System.arraycopy(nodes,0,from,0,nodes.length);
    }

    /** Dragging changes the order around the arc without moving any items. */
    boolean drag(int id,double x,double y){
        Node source=nodes[id];
        if(costs[id]==LEGACY_WOOD || source==null)return false;
        int from=-1,to=-1;
        double best=Double.POSITIVE_INFINITY;
        for(int i=0;i<order.length;i++){
            int other=order[i];
            if(other==id)from=i;
            if(bank[other]==0)continue;
            Node n=nodes[other];
            double distance=Math.hypot(n.x-x,n.y-y);
            if(distance<best){best=distance;to=i;}
        }
        if(from==to || to<0)return false;
        Arrays.fill(departing,null);
        exchange(id,order[to]);
        pinned=id;
        layout();
        System.arraycopy(nodes,0,goal,0,nodes.length);
        System.arraycopy(nodes,0,this.from,0,nodes.length);
        return true;
    }
}
