"""Build the wand reference directly from the server's directed element graph."""
import base64
import json
import re
from pathlib import Path
from PIL import Image, ImageDraw, ImageFont

root = Path(__file__).resolve().parents[1]
source = (root.parent / 'steel-parallel/towns-towers/steel-core/src/heritage/powers/wand/affinity.rs').read_text()
major, minor, bonus = [int(re.search(rf'const {key}: \w+ = (\d+);',source)[1]) for key in ('MAJOR','MINOR','SIGNATURE')]
rows = re.findall(r'(\w+) => \((\w+), \[(\w+), (\w+)\], Rune::(\w+)\)',source)
names = [row[0] for row in rows]
assert len(set(names)) == 13 and names[1:]+names[:1] == [row[1] for row in rows]
wins = {e:{a:major,b:minor,c:minor} for e,a,b,c,_ in rows}
matrix = {e:{f:0 if "Divine" in (e,f) or e==f else major if "Void" in (e,f) else wins[e].get(f,0)-wins[f].get(e,0) for f in names} for e in names}
assert not any(matrix['Divine'].values())
assert all(matrix[a][b]==-matrix[b][a] for a in names for b in names if "Void" not in (a,b))

gui=root/'src/main/resources/assets/steel_heritage/textures/gui'
(gui/'affinities.json').write_text(json.dumps(matrix,indent=2)+'\n')
atlas=Image.open(gui/'element_runes.png').convert('RGBA')
sprites=json.loads((gui/'element_runes.json').read_text())['sprites']
labels={'Split':'Starburst (Split)','Echo':'Aftershock (Echo)','Stasis':'Slow time (Stasis)'}
details={'Barrier':'shield capacity','Split':'spark damage','Cultivation':'growth radius','Mend':'healing','Relay':'jump range','Swift':'speed bonus','Thorns':'return damage','Echo':'repeat damage','Sanctuary':'duration','Blink':'distance','Reflection':'return damage','Homing':'turn strength','Stasis':'duration bonus'}
def icon(name):
    if name=='Divine':
        im=Image.new('RGBA',(52,52))
        brush=ImageDraw.Draw(im)
        for angle,shade in [(0,'#e39a32'),(45,'#ffcd56')]:
            star=Image.new('RGBA',(52,52))
            ImageDraw.Draw(star).polygon([(26,0),(31,20),(51,26),(31,32),(26,51),(21,32),(0,26),(21,20)],shade)
            im.alpha_composite(star.rotate(angle))
        brush.polygon([(26,10),(35,26),(26,42),(17,26)],'#fff8ce')
        return im
    r=sprites['common/'+name.lower()]
    x,y=r['x'],r['y']
    return atlas.crop((x,y,x+r['w'],y+r['h']))
W,H=1832,1392
im=Image.new('RGB',(W,H),'#0b1120')
draw=ImageDraw.Draw(im)
def text(x,y,s,color='#f1f5ff',size=27,weight='Regular',anchor='lm'):
    f=ImageFont.truetype(f'/usr/share/fonts/truetype/lato/Lato-{weight}.ttf',size)
    draw.text((x,y),s,font=f,fill=color,anchor=anchor)
gold='#ffd78b'
teal='#70f1ce'
rose='#ff9b9b'
muted='#adbed5'
text(55,47,'ANCESTRY    /    WANDCRAFT                                         COMBAT REFERENCE     •     13 ELEMENTS',gold,19,'Heavy')
text(53,111,'Elemental affinities',size=61,weight='Heavy')
text(54,176,'Void deals and takes 30% extra against every other element except Divine. Void mirrors are neutral.',muted,28)
x=[48,303,536,844,1152,1385,1784]
cols=[('ATTACKER','Element'),('MAJOR WIN',f'+{major}%'),('MINOR WINS',f'+{minor}%'),('MINOR LOSSES',f'−{minor}%'),('MAJOR LOSS',f'−{major}%'),('SIGNATURE MODIFIER',f'+{bonus}% to its effect')]
for i,(a,b) in enumerate(cols):
    c=['#d9e7ff',teal,teal,rose,rose,gold][i]
    draw.rectangle((x[i],219,x[i+1]-3,311),['#233149','#11463f','#163833','#412634','#512936','#403426'][i])
    text(x[i]+21,244,a,c,18,'Heavy')
    text(x[i]+20,282,b,c,32 if i!=5 else 28,'Heavy')
for j,(e,a,b,c,r) in enumerate(rows):
    y=315+73*j
    lose=[o for o in names if matrix[e][o]==-minor]
    worst=next((o for o in names if matrix[e][o]==-major),'—')
    best='See above' if e=='Void' else next((o for o in names if o!='Void' and matrix[e][o]==major),'—')
    beats=[o for o in names if matrix[e][o]==minor]
    for i,txt in enumerate([e,best,'  ·  '.join(beats) or '—','  ·  '.join(lose) or '—',worst,labels.get(r,r)]):
        fill=['#19253b','#10332f','#132b2e','#2b202e','#36212d','#242432'][i]
        if j%2:fill=tuple(ch+5 for ch in bytes.fromhex(fill[1:]))
        draw.rectangle((x[i],y,x[i+1]-3,y+70),fill)
        if i==0:
            im.paste(icon(e),(x[i]+11,y+9),icon(e))
            text(x[i]+75,y+35,txt,size=30,weight='Heavy')
        elif i==5:
            text(x[i]+20,y+23,txt,gold,26,'Bold')
            text(x[i]+20,y+51,details[r],muted,20)
        else:
            text(x[i]+20,y+35,txt,[None,teal,'#d1edea','#f5d5d9',rose][i],27,'Bold' if i in (1,4) else 'Regular')
text(53,1303,'Divine stands alone',gold,26,'Bold')
text(356,1303,'Divine is neutral against every element, both attacking and defending.',size=26)
text(53,1351,'Mixed elements average their matchups. Two identical gems double the result once per duel. Signature bonuses stay the same.',muted,24)
out=root/'clips/elemental-affinities.png'
im.save(out)

html = """<!doctype html><html lang="en"><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>Wandcraft • Affinity calculator</title>
<style>
*{box-sizing:border-box}body{margin:auto;max-width:1280px;padding:3vw;color:#ebf3ff;background:#0b1120;font:16px/1.5 system-ui}
h1,h2,p{margin:.45em 0}h1{font-size:clamp(26px,4vw,44px);letter-spacing:-.04em}h2{font-size:20px}
small,legend{color:#ffd78b;letter-spacing:.09em;font-weight:bold}p{color:#bccde5}
form{display:grid;grid-template-columns:1fr 50px 1fr;gap:10px;margin:24px 0;align-items:center}
fieldset{min-width:0;border:1px solid #374660;border-radius:12px;padding:16px}
select,button{font:inherit;border:1px solid #455571;border-radius:7px;padding:10px 6px;background:#17263f;color:white;cursor:pointer}
select{width:32%;margin-right:1%}button:hover,select:hover{background:#2a4263}button{font-size:24px}
aside{padding:18px;background:#172238;border-radius:10px;display:flex;gap:26px;align-items:center;flex-wrap:wrap}
strong{font-size:31px}output{display:block;font-weight:600;font-variant-numeric:tabular-nums}
#pieces{font-size:14px;margin-top:10px;display:flex;flex-wrap:wrap;gap:7px}
span{padding:4px 10px;background:#202c41;border-radius:6px}
.pos{color:#70f1ce}.neg{color:#ff9b9b}img{display:block;width:100%;margin-top:25px}a{color:#93d8ff}footer{margin-top:24px}
@media(max-width:810px){form{grid-template-columns:1fr}button{justify-self:center;line-height:1;transform:rotate(90deg)}aside{gap:12px}fieldset{padding:9px}select{font-size:14px}#chart{overflow:auto}img{min-width:880px}}
</style>
<small>ANCESTRY &nbsp; / &nbsp; WANDCRAFT</small>
<h1>Test an elemental matchup</h1>
<p>Choose up to two gems per wand. Divine must stand alone. If either wand has two identical gems, double the average once, even if both wands have doubles. The results assume an active elemental defense.</p>
<form><fieldset id="atk"><legend>ATTACK</legend></fieldset><button type="button" id="swap" aria-label="Swap wands">⇄</button><fieldset id="def"><legend>DEFENSE</legend></fieldset></form>
<aside aria-live="polite"><div><small>DAMAGE CHANGE</small><output id="net"></output></div>
<div><small>10 HP BASE HIT</small><output id="hit"></output></div>
<div><small>INTERCEPTION</small><output id="zone"></output></div>
<div><small>REFLECTION OUTPUT</small><output id="back"></output></div></aside>
<div id="pieces"></div><p>Damage is shown before armor, Fortification and absorption. Reflection scales from the original hit. Its multiplier applies to the usual return amount.</p>
<h2>Available signature bonuses</h2><p id="signs"></p>
<div id="chart"><img alt="Elemental strengths, weaknesses and modifier bonuses" src="data:image/png;base64,IMAGE64"></div>
<footer><a href="data:text/csv;charset=utf-8,CSV_DATA" download="affinities.csv">Download the full 13 × 13 matrix as CSV</a></footer>
<script>
const matrix=MATRIX_DATA,bonus=SIGN_DATA, get=id=>document.getElementById(id);
const names=Object.keys(matrix),sides=['atk','def'];
function build(side,start){
 const box=get(side);
 for(let i=0;i<2;i++){
  const sel=document.createElement('select');
  sel.setAttribute('aria-label',(side==='atk'?'Attack':'Defense')+' socket '+(i+1));
  if(i)sel.add(new Option('Empty',''));
  for(const e of names)if(!i||e!=="Divine")sel.add(new Option(e,e));
  sel.value=i?'':start;sel.onchange=render;box.append(sel);
 }
}
function sign(p){return p>0?'pos':p<0?'neg':''}
function fmt(n){return (n>0?'+':'')+Number(n.toFixed(2))+'%'}
const slots=id=>Array.from(get(id).querySelectorAll('select'));
function render(){
 for(const side of sides){
  const [first,second]=slots(side);
  second.disabled=first.value==='Divine';
  if(second.disabled)second.value='';
 }
 const [a,b]=sides.map(id=>slots(id).map(s=>s.value).filter(Boolean));
 const parts=get('pieces');parts.replaceChildren();
 let total=0;
 for(const x of a)for(const y of b){
  const score=matrix[x][y];total+=score;
  const chip=document.createElement('span');chip.className=sign(score);
  chip.textContent=x+' → '+y+'  '+fmt(score);parts.append(chip);
 }
 const doubled=[a,b].some(g=>g.length===2 && g[0]===g[1]);
 if(doubled){
  const chip=document.createElement('span');
  chip.textContent='Double element ×2';parts.append(chip);
 }
 const p=total*(doubled?2:1)/(a.length*b.length);
 get('net').innerHTML='<strong class="'+sign(p)+'">'+fmt(p)+'</strong>';
 get('hit').textContent=(10*(1+p/100)).toFixed(2)+' HP';
 get('zone').textContent=(3*(1-p/100)).toFixed(2)+' blocks';
 get('back').textContent=(1-p/100).toFixed(3)+'×';
 get('signs').textContent=[a,b].map((g,i)=>(i?'Defense • ':'Attack • ')+Array.from(new Set(g)).map(e=>e+' +BONUS% '+bonus[e]).join(', ')).join('    /    ');
}
build('atk','Fire');build('def','Ice');
get('swap').onclick=()=>{let [a,b]=sides.map(slots);a.forEach((s,i)=>{const v=s.value;s.value=b[i].value;b[i].value=v});render()};
render();
</script></html>"""
from urllib.parse import quote
csv = 'Attacker / defender,'+','.join(names)+',Signature modifier\n'
for e,_,_,_,r in rows:
    csv+=e+','+','.join(str(n)+'%' for n in matrix[e].values())+','+r+'\n'
out.with_suffix('.csv').write_text(csv)
html=html.replace('IMAGE64',base64.b64encode(out.read_bytes()).decode()).replace('MATRIX_DATA',json.dumps(matrix))
html=html.replace('SIGN_DATA',json.dumps({e:labels.get(r,r) for e,_,_,_,r in rows})).replace('BONUS%',str(bonus)+'%')
out.with_suffix('.html').write_text(html.replace('CSV_DATA',quote(csv)))
