package steel.heritage;

import com.google.gson.Gson;
import java.io.InputStreamReader;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.util.EnumMap;
import java.util.Map;
import java.util.Objects;
import net.minecraft.client.gui.Font;
import net.minecraft.client.gui.GuiGraphicsExtractor;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.world.inventory.CraftingMenu;
import steel.heritage.WandEffects.Tone;

/** Bench-local view. The crafting menu stays open and owns every stack. */
final class AffinityChart {
    private static final Tone[] RING = {Tone.Water,Tone.Fire,Tone.Nature,Tone.Earth,
        Tone.Lightning,Tone.Air,Tone.Venom,Tone.Cosmic,Tone.Void,Tone.Light,Tone.Dark,Tone.Ice};
    private static final int GOLD=0xffffcf75, PALE=0xffffeed0, GREEN=0xff83f7ab,
        RED=0xffff9097, MUTED=0xffc5afda, INK=0xff150f21;
    private static final int X=97,Y=118;
    private static final Map<Tone,Map<Tone,Integer>> MATCHUPS=load();
    private record Point(int x,int y) {}
    private static final Map<Tone,Point> POINTS=points();
    private Tone selected, second;

    AffinityChart(CraftingMenu menu){
        for(int slot=1;slot<=9;slot++){
            if(slot==5)continue;
            var item=menu.getSlot(slot).getItem();
            var tone=BindingGate.element(item,BuiltInRegistries.ITEM.getKey(item.getItem()).getPath());
            if(tone==null)continue;
            if(selected==null)selected=tone;
            else {second=tone;break;}
        }
        if(selected==null)selected=Tone.Fire;
    }

    // Twice the percentage, so half points survive averaging and cancellation.
    private static int score(Tone first,Tone second,Tone defense){
        int a=MATCHUPS.get(first).get(defense);
        int sum=a+(second==null?a:MATCHUPS.get(second).get(defense));
        return first==second?2*sum:sum;
    }
    private static String percent(int score){
        int n=Math.abs(score);
        return (score>0?"+":score<0?"-":"")+(n/2)+(n%2==0?"":".5")+"%";
    }

    private static Map<Tone,Map<Tone,Integer>> load(){
        var path="/assets/steel_heritage/textures/gui/affinities.json";
        try(var input=new InputStreamReader(Objects.requireNonNull(AffinityChart.class.getResourceAsStream(path)),StandardCharsets.UTF_8)){
            var data=new Gson().fromJson(input,com.google.gson.JsonObject.class);
            var table=new EnumMap<Tone,Map<Tone,Integer>>(Tone.class);
            for(Tone attack:Tone.values()){
                var row=new EnumMap<Tone,Integer>(Tone.class);
                var source=data.getAsJsonObject(attack.name());
                for(Tone defense:Tone.values())row.put(defense,source.get(defense.name()).getAsInt());
                table.put(attack,row);
            }
            return table;
        }catch(IOException e){throw new java.io.UncheckedIOException(e);}
    }

    private static Map<Tone,Point> points(){
        var points=new EnumMap<Tone,Point>(Tone.class);
        points.put(Tone.Divine,new Point(X,Y));
        for(int i=0;i<RING.length;i++){
            double a=i*Math.TAU/RING.length;
            points.put(RING[i],new Point(X+(int)Math.round(72*Math.sin(a)),Y-(int)Math.round(72*Math.cos(a))));
        }
        return points;
    }

    private static Tone hit(double x,double y){
        for(var e:POINTS.entrySet()){
            int r=e.getKey()==Tone.Divine?18:13;
            if(Math.abs(x-e.getValue().x)<=r && Math.abs(y-e.getValue().y)<=r)return e.getKey();
        }
        return null;
    }
    private static boolean back(double x,double y){return x>=258 && x<303 && y>=8 && y<23;}
    boolean click(double x,double y){
        var target=hit(x,y);
        if(second==null && target!=null)selected=target;
        return back(x,y);
    }

    private static void frame(GuiGraphicsExtractor g,int x,int y,int w,int h,int rim,int body){
        g.fill(x-1,y-1,x+w+1,y+h+1,INK);
        g.fill(x,y,x+w,y+h,rim);
        g.fill(x+1,y+1,x+w-1,y+h-1,0xff412a49);
        g.fill(x+2,y+2,x+w-2,y+h-3,body);
        g.fill(x+2,y+2,x+w-2,y+3,0x44ffffff);
    }
    private static void center(GuiGraphicsExtractor g,Font f,String s,int x,int y,int tint){
        g.text(f,s,x-f.width(s)/2,y,tint);
    }
    private static void star(GuiGraphicsExtractor g,int x,int y){
        for(int i=-6;i<=6;i++){
            int w=Math.abs(i)<=1?6-Math.abs(i)*3:Math.max(0,3-Math.abs(i));
            g.fill(x-w,y+i,x+w+1,y+i+1,GOLD);
        }
        g.fill(x-1,y-2,x+2,y+3,0xffffffed);
        g.fill(x-2,y-1,x+3,y+2,0xffffffed);
    }
    private static void icon(GuiGraphicsExtractor g,Tone tone,int x,int y){
        if(tone==Tone.Divine)star(g,x,y);
        else ElementRune.common(tone).draw(g,x-8,y-8,0);
    }
    void draw(GuiGraphicsExtractor g,Font f,int mx,int my){
        var hover=hit(mx,my);
        boolean pair=second!=null;
        var focus=pair || hover==null?selected:hover;
        int rows=0;
        frame(g,3,3,306,232,0xffbd8759,0xff352440);
        frame(g,9,28,176,180,0xff886594,0xff201831);
        frame(g,189,28,114,180,0xff886594,0xff22182f);
        g.text(f,"Element matchups",14,12,GOLD);
        frame(g,258,8,45,15,back(mx,my)?PALE:0xffb48dba,back(mx,my)?0xff855493:0xff523763);
        center(g,f,"Back",280,12,PALE);
        for(int i=0;i<96;i++){
            double a=i*Math.TAU/96;
            int x=X+(int)Math.round(72*Math.sin(a)), y=Y-(int)Math.round(72*Math.cos(a));
            g.fill(x-1,y-1,x+2,y+2,0xff885d87);
            if(i%2==0){
                x=X+(int)Math.round(49*Math.sin(a));y=Y-(int)Math.round(49*Math.cos(a));
                g.fill(x-1,y-1,x+1,y+1,0xff62436e);
            }
        }
        for(Tone tone:RING){
            var p=POINTS.get(tone);
            int n=score(focus,second,tone);
            if(n!=0)rows++;
            boolean active=tone==focus || tone==second;
            int edge=active?GOLD:n>0?GREEN:n<0?RED:0xff756187;
            if(active && pair)g.outline(p.x-14,p.y-14,28,28,GOLD);
            if(active || n!=0)g.outline(p.x-13,p.y-13,26,26,edge);
            frame(g,p.x-11,p.y-11,22,22,edge,active?0xff805137:n>0?0xff205644:n<0?0xff612d42:0xff362b4c);
            icon(g,tone,p.x,p.y);
        }
        frame(g,X-25,Y-21,50,42,focus==Tone.Divine?PALE:GOLD,0xff513448);
        star(g,X,Y-10);
        center(g,f,"Divine",X,Y,GOLD);
        center(g,f,"Neutral",X,Y+10,PALE);
        if(pair){
            icon(g,focus,173,15);
            center(g,f,"+",189,12,GOLD);
            icon(g,second,205,15);
            String title=focus==second?focus.name()+" x2":focus.name()+" + "+second.name();
            center(g,f,title,246,39,GOLD);
        }else{
            icon(g,focus,205,43);
            g.text(f,focus.name(),218,39,PALE);
        }
        g.fill(197,55,295,56,0xff74537b);
        if(focus==Tone.Divine){
            center(g,f,"Always neutral",246,76,GOLD);
            for(int i=0;i<3;i++)center(g,f,new String[]{"No strengths","or weaknesses","in either direction."}[i],246,96+i*12,PALE);
            center(g,f,"Use Divine",246,154,MUTED);
            center(g,f,"on its own.",246,166,MUTED);
        }else if(focus==Tone.Void && (!pair || second==Tone.Void)){
            center(g,f,"Damage dealt",246,72,GREEN);
            center(g,f,percent(score(focus,second,Tone.Fire)),246,86,GREEN);
            center(g,f,"Damage taken",246,104,RED);
            center(g,f,percent(score(focus,second,Tone.Fire)),246,118,RED);
            center(g,f,"Against all but",246,145,PALE);
            center(g,f,"Divine and Void",246,157,PALE);
        }else{
            int y=61;
            int step=Math.min(13,112/Math.max(1,rows));
            for(int sign:new int[]{1,-1}){
                int color=sign>0?GREEN:RED;
                g.text(f,sign>0?"Strong against":"Weak against",198,y,color);
                y+=13;
                for(int amount:new int[]{120,60,45,30,15})for(Tone other:RING){
                    if(score(focus,second,other)!=sign*amount)continue;
                    String value=percent(sign*amount);
                    g.text(f,other.name(),199,y,PALE);
                    g.text(f,value,294-f.width(value),y,color);
                    y+=step;
                }
                y+=4;
            }
            if(!pair)center(g,f,"Void hits +30%",246,190,RED);
        }
        if(pair){
            String detail=hover==null?"Hover a rune for damage":"vs "+hover.name()+"  "+percent(score(focus,second,hover));
            center(g,f,detail,X,217,PALE);
            center(g,f,focus==Tone.Void || second==Tone.Void?"Mutual bonus":"Void hits +30%",246,217,MUTED);
        }else{
            center(g,f,"Hover or click a rune",X,217,PALE);
            center(g,f,"Attack damage",246,217,GOLD);
        }
    }
}
