"""Render a star and selectable matchup views from the same server graph as the calculator."""
from affinity_chart import names,matrix,major,minor,rows,labels,details,icon,root,bonus
from PIL import Image,ImageDraw,ImageFont
from math import pi,cos,sin,hypot
import io,base64,json
S=2
W,H=1420,1020
gold='#ffce78'
mint='#6cebd5'
red='#ff8096'
white='#f1f5ff'
dim='#a0b3d2'
def xy(x,y):return (round(S*x),round(S*y))
def pos(i,r=402):
    if names[i]=='Divine':return (507,505)
    order=['Water','Fire','Nature','Earth','Lightning','Air','Cosmic','Venom','Void','Light','Ice','Dark']
    a=2*pi*order.index(names[i])/len(order)-pi/2
    return (507+cos(a)*r,505+sin(a)*r)
def font(size,bold):return ImageFont.truetype('/usr/share/fonts/truetype/lato/Lato-'+('Heavy' if bold else 'Regular')+'.ttf',S*size)
def render(focus):
    im=Image.new('RGB',xy(W,H),'#1e152a')
    d=ImageDraw.Draw(im)
    def txt(x,y,s,size=19,c=white,b=True,anchor='lm'):
        d.text(xy(x,y),s,anchor=anchor,fill=c,font=font(size,b))
    def ring(x,y,r,c,w=1,bg=None):
        d.ellipse([xy(x-r,y-r),xy(x+r,y+r)],outline=c,width=w*S,fill=bg)
    for r in [182,188,333,343,400,448,451]:
        ring(507,505,r,'#233553')
    for k in range(130):
        a=k*2*pi/130-pi/2
        d.line([xy(507+cos(a)*r,505+sin(a)*r) for r in [452,466 if k%10==0 else 457]],'#617596' if k%10==0 else '#314362',S)
    d.rectangle([xy(20,18),xy(994,992)],outline='#846047',width=3*S)
    for x in [20,970]:
        for y in [18,968]:
            d.rectangle([xy(x,y),xy(x+24,y+24)],fill='#543750',outline=gold,width=3*S)
    edges=[(i,j,matrix[a][b]) for i,a in enumerate(names) for j,b in enumerate(names) if matrix[a][b]>0 and not (a=='Void' and focus!=a) and not (focus==b=='Void')]
    for i,j,v in sorted(edges,key=lambda p:(focus in (names[p[0]],names[p[1]]),p[2])):
        on=focus in (names[i],names[j])
        c=(mint if names[i]==focus else red) if on else ('#263953' if focus else gold) if v==major else ('#172740' if focus else '#6498ac')
        width=(6 if v==major else 3) if on else (3 if v==major else 1)
        x,y=pos(i);u,vv=pos(j)
        l=hypot(u-x,vv-y);dx,dy=(u-x)/l,(vv-y)/l
        def p(t,w=0):return xy(x+t*dx-dy*w,y+t*dy+dx*w)
        if on:d.line([p(38),p(l-41)],'#0a1020',(width+5)*S)
        d.line([p(35),p(l-52)],c,width*S)
        for t in [l-40,l*.70] if l>350 else [l-40]:
            d.polygon([p(t),p(t-19,9),p(t-14),p(t-19,-9)],c)
    for i,e in enumerate(names):
        x,y=pos(i); val=matrix[focus][e] if focus else 0
        c=gold if e==focus else mint if val>0 else red if val<0 else '#597090'
        if e=='Divine':c=gold
        d.rectangle([xy(x-37,y-37),xy(x+37,y+37)],fill='#24182e',outline=c,width=3*S)
        d.rectangle([xy(x-31,y-31),xy(x+31,y+31)],outline='#70517e',width=2*S)
        img=icon(e).resize(xy(53,53),Image.Resampling.NEAREST)
        im.paste(img,xy(x-26.5,y-26.5),img)
        label=('Divine · Neutral' if e=='Divine' else e)+(f' {val:+}%' if val else '')
        tw=d.textlength(label,font=font(19,True))/S
        d.rounded_rectangle([xy(x-tw/2-7,y+36),xy(x+tw/2+7,y+65)],0,'#1e152a')
        txt(x,y+50,label,19,white if c=='#597090' else c,True,'mm')
    d.rounded_rectangle([xy(1013,52),xy(1397,968)],0,'#382740',outline='#ba8652',width=S)
    txt(1042,100,'ANCESTRY    /    WANDCRAFT',16,gold)
    txt(1042,161,focus or 'Affinity wheel',39)
    if focus:
        if focus=='Divine':
            txt(1042,270,'NEUTRAL',24,gold)
            for k,s in enumerate(['No strengths or weaknesses.','Use Divine on its own.']):
                txt(1042,325+40*k,s,21,white,False)
        if focus=='Void':
            txt(1042,270,'+30% DAMAGE DEALT',22,mint)
            txt(1042,321,'+30% DAMAGE TAKEN',22,red)
            for k,s in enumerate(['Against every other element','except Divine. Void against','Void stays neutral.']):
                txt(1042,392+35*k,s,21,white,False)
        for k,val in enumerate([] if focus in ('Divine','Void') else [major,minor,-minor,-major]):
            y=235+k*115;c=mint if val>0 else red
            txt(1042,y,('STRONG AGAINST' if val>0 else 'WEAK AGAINST')+f'    {val:+}%',16,c)
            txt(1042,y+41,'  ·  '.join(e for e in names if matrix[focus][e]==val) or '—',25)
        r=next(r[-1] for r in rows if r[0]==focus)
        txt(1042,705,f'SIGNATURE    +{bonus}%',17,gold)
        txt(1042,749,labels.get(r,r),26)
        txt(1042,786,details[r].capitalize(),20,dim,False)
        lines=['Divine always deals and receives','neutral elemental damage.'] if focus=='Divine' else ['Void bonuses work both ways.','Each socket pair counts equally.']
    else:
        for k,(s,c,w) in enumerate([(f'Major advantage   +{major}%',gold,4),(f'Minor advantage   +{minor}%','#80bdcf',2)]):
            y=255+77*k
            d.line([xy(1042,y),xy(1098,y)],c,w*S)
            d.polygon([xy(1102,y),xy(1085,y-9),xy(1085,y+9)],c)
            txt(1115,y,s,19)
        for i,s in enumerate(['Arrows show bonus damage.','Reverse for a penalty, except','against Void. Its +30% bonus','applies in both directions.','Divine stays neutral.']):
            txt(1042,416+31*i,s,20,white,False)
        txt(1042,642,'EXAMPLE    /    FIRE',17,gold)
        for i,s in enumerate(['+30%   Nature, Void','+15%   Dark, Ice','−15%   Earth, Air','−30%   Water']):txt(1042,689+35*i,s,22,mint if i<2 else red)
        lines=['Mixed wands average the scores','of every attacking and defending','socket pair.']
    for i,s in enumerate(lines):txt(1042,852+i*29,s,19,dim,False)
    return im.resize((W,H),Image.Resampling.LANCZOS)
views=[]
for e in [None]+names:
    im=render(e)
    if e is None:im.save(root/'clips/affinity-wheel.png')
    b=io.BytesIO();im.save(b,format='WEBP',quality=92)
    views.append('data:image/webp;base64,'+base64.b64encode(b.getvalue()).decode())
html="""<!doctype html><html lang=en><meta charset=utf-8><meta name=viewport content="width=device-width,initial-scale=1"><title>Elemental affinity wheel</title><style>body{background:#1e152a;color:white;font:16px system-ui;margin:0 auto;max-width:1420px}nav{display:flex;flex-wrap:wrap;justify-content:center;gap:5px;padding:12px}button{font:inherit;cursor:pointer;border-radius:0;background:#382740;border:1px solid #425878;padding:7px;color:white}button:hover,button[aria-pressed=true]{color:#0b1120;background:#ffce78}main{position:relative}img{width:100%;display:block}main button{position:absolute;background:transparent!important;border:0;width:6%;height:9%;transform:translate(-50%,-50%)}p{text-align:center;color:#c4d3ed;margin:6px}</style><nav></nav><p>Choose a rune to highlight its matchups. Select All to see the complete star.</p><main><img alt="Elemental strengths and weaknesses"></main><script>const names=NAMES,views=VIEWS,points=POINTS;const nav=document.querySelector('nav'),main=document.querySelector('main');function show(i){main.firstElementChild.src=views[i];Array.from(nav.children).forEach((b,j)=>b.setAttribute('aria-pressed',i===j))}names.forEach((s,i)=>{let b=document.createElement('button');b.textContent=s;b.onclick=()=>show(i);nav.append(b);if(i){let n=document.createElement('button');n.setAttribute('aria-label',s);n.style.left=points[i-1][0]/14.2+'%';n.style.top=points[i-1][1]/10.2+'%';n.onclick=b.onclick;main.append(n)}});show(0)</script></html>"""
(root/'clips/affinity-wheel.html').write_text(html.replace('NAMES',json.dumps(['All']+names)).replace('POINTS',json.dumps([pos(i) for i in range(13)])).replace('VIEWS',json.dumps(views)))
