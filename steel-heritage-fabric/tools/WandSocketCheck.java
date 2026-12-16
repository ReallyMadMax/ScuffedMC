package steel.heritage;

import java.util.Collections;
import java.util.HashSet;

public final class WandSocketCheck {
    private static void checkCharms(){
        var motifs=java.util.Arrays.stream(WandSocket.values())
            .filter(s->s.charmTexture()!=null).toList();
        if(motifs.size()!=16 || !motifs.contains(WandSocket.Lingering))throw new AssertionError("Missing illustrated modifier");
        var upgraded=new java.util.BitSet();
        upgraded.set(0,4);
        for(var a:motifs)for(var b:motifs)for(var c:motifs)for(var d:motifs){
            var slots=WandSocket.layout(java.util.List.of(a,b,c,d),upgraded);
            for(int i=0;i<4;i++){
                var p=slots.get(i).pose(0);
                if(slots.get(i).pinned() && (p.y()-p.size()/2<8.5 || p.y()+p.size()/2>13.5))
                    throw new AssertionError("Outside collar "+slots);
                for(int j=0;j<i;j++){
                    var q=slots.get(j).pose(0);
                    if(slots.get(i).onShaft() && slots.get(j).onShaft()){
                        if(slots.get(i).face()==slots.get(j).face())throw new AssertionError(slots);
                    }else if(Math.hypot(Math.hypot(p.x()-q.x(),p.z()-q.z()),p.y()-q.y())<(p.size()+q.size())*.5)
                        throw new AssertionError("Conflicting sockets "+slots);
                }
            }
        }
        var shafts=java.util.List.of(WandSocket.Reach,WandSocket.Echo,WandSocket.Totem,WandSocket.Fork);
        for(var a:shafts)for(var b:shafts)for(var c:shafts)for(var d:shafts){
            int seen=0;
            for(var slot:WandSocket.layout(java.util.List.of(a,b,c,d),upgraded)){
                var p=slot.pose(0);
                int face=Math.floorMod((int)Math.round(Math.atan2(p.x(),p.z())/(Math.PI/2)),4);
                if(slot.face()!=face || SocketFlare.frame(slot,0,128)<0)throw new AssertionError(slot);
                seen|=1<<face;
            }
            if(seen!=15)throw new AssertionError("Duplicate face");
        }
        System.out.println("65,536 illustrated four-slot layouts passed");
    }

    public static void main(String[] args){
        checkCharms();
        var upgraded=new java.util.BitSet();
        upgraded.set(1);
        var pair=WandSocket.layout(Collections.nCopies(2,WandSocket.Power),upgraded);
        if(!pair.get(0).vanilla() || pair.get(1).vanilla())throw new AssertionError("Mixed Power tiers");
        var marks=new HashSet<Integer>();
        for(var socket:WandSocket.values()){
            String sigil="[{\"Rune\":\""+socket+"\"},\"Epic\"]";
            if((socket.ingredient!=null && WandSocket.ingredient(socket.ingredient,"")!=socket) ||
               WandSocket.ingredient("paper",sigil)!=socket)throw new AssertionError(socket);
            int bits=0;
            for(int row:socket.rows)bits=(bits<<5)|row;
            if(bits==0 || !marks.add(bits))throw new AssertionError(socket);
            for(int n=1;n<=8;n++){
                var slots=WandSocket.layout(Collections.nCopies(n,socket),new java.util.BitSet());
                if(n==1 && socket.mount==WandSocket.Mount.FACE){
                    var face=slots.getFirst().pose(0);
                    if(Math.abs(face.y()-(9.13+11.4)/2)>.001 || face.size()>1.55)
                        throw new AssertionError("Off-center shaft mark "+socket);
                }
                if(slots.size()!=n)throw new AssertionError(socket);
                for(int t=0;t<6000;t+=23)for(int i=0;i<n;i++){
                    var p=slots.get(i).pose(t);
                    if(socket==WandSocket.Reach){
                        double tip=Math.hypot(p.x(),p.z())-Math.cos(WandSocket.ARROW_TILT)*p.size()/2;
                        if(Math.abs(tip)>=.775 || Math.abs(tip)<.4)throw new AssertionError("Arrow depth");
                    }
                    if(socket==WandSocket.Echo && n==1 && p.z()!=.775)throw new AssertionError("Repeater base");
                    if((socket.mount==WandSocket.Mount.FACE || socket.physical()) && !p.equals(slots.get(i).pose(0)))
                        throw new AssertionError(socket);
                    for(int j=0;j<i;j++){
                        var q=slots.get(j).pose(t);
                        double distance=Math.hypot(Math.hypot(p.x()-q.x(),p.z()-q.z()),p.y()-q.y());
                        // The arrow occupies only five pixels across its sixteen-pixel length.
                        double width=socket==WandSocket.Reach?5./16:1;
                        if(!socket.shaft() && !(distance>=(p.size()+q.size())*.5*width))throw new AssertionError(socket+" "+n+" "+t);
                    }
                }
            }
        }
        System.out.println(marks.size()+" distinct symbols, ingredients, sigils and repeated mounts passed");
    }
}
