"""Run from the launcher's sandbox working directory while both clients are connected."""
from pathlib import Path
import json,time,re
clients=[Path('clients',n) for n in ['Headless','Rowan']]
def send(who,line,delay=.21):
    p=clients[who]
    (p/'pending').write_text(line)
    (p/'pending').rename(p/'action')
    for _ in range(150):
        if not (p/'action').exists():break
        time.sleep(.035)
    else:raise RuntimeError((who,line))
    time.sleep(delay)
def cmd(line):send(0,'cmd '+line,.28)
def wand(pair,*mods):return json.dumps(dict(wood='Birch',elements=pair.split(','),runes=mods,exponential=True,directed=True),separators=(',',':'))
def vit(i):
    send(i,'vitals')
    return float(next(x.split()[1] for x in (clients[i]/'vitals').read_text().splitlines() if x.startswith(clients[i].name+' ')))
def trace():return (clients[1]/'run.log').read_text(errors='replace')
def ready():
    for _ in range(220):
        if all((p/'state').exists() and (p/'state').read_text().startswith('world ') and all(n.name in (p/'state').read_text() for n in clients) for p in clients):return
        time.sleep(.5)
    raise RuntimeError('Not in world')
def setup():
    for c in ['gamemode creative @a','time set 1000','weather clear','clear @a','fill -104 199 296 -86 199 315 stone','fill -104 200 296 -86 211 315 air','fill -104 200 313 -86 209 313 stone','tp Headless -95.5 200 300.5','tp Rowan -90.5 200 302.5']:cmd(c)
    send(0,'look 0 10');send(1,'look 40 3')
    send(0,'loadout '+';'.join([wand('Dark'),wand('Void'),wand('Ice'),wand('Water','Channel'),wand('Fire,Water','Lasting','Lingering'),wand('Air','Excavation'),wand('Ice','Homing')]))
    send(1,'loadout '+';'.join([wand('Ice',r) for r in ['Barrier','Reflection','Interception','Fortification','Thorns']]))
def shoot(i,d=1):
    send(0,'select '+str(i))
    if i==3:
        send(0,'beamkey true',.64);send(0,'beamkey false',d)
    else:send(0,'key v',d)
def guard(i):
    send(1,'select '+str(i));send(1,'shift true');send(1,'key v',.28);send(1,'shift false',.42)
def record(label,start):
    hits=[x.split(']]>')[0] for x in trace()[start:].splitlines() if ' wand ' in x and 'CUE ' in x and ' wand aura ' not in x]
    print(label,' '.join(l.split(' wand ')[-1].split(' 2.50')[0][:39] for l in hits)[:420],flush=True)
    return hits
if __name__=='__main__':
    ready()
    setup()
    for slot in [0,1,4]:
        start=len(trace());shoot(slot,.92)
        for i in [0,1]:send(i,'shot active'+str(slot))
        time.sleep(5.8 if slot==4 else 1.8)
        for i in [0,1]:send(i,'shot ended'+str(slot))
        record('render '+str(slot),start)
    cmd('tp Rowan -95.5 200 309.5');send(1,'look 180 0');send(0,'look 0 1')
    for mode in ['creative','survival']:
        if mode=="survival":time.sleep(10.5)
        cmd('gamemode '+mode+' @a')
        cmd('effect give @a instant_health 1 5')
        for label,defense,attack in [('direct',None,2),('homing',None,6),('barrier',0,2),('mirror',1,2),('intercept',2,2),('armor',3,2),('thorns',4,2),('beam',0,3)]:
            cmd('effect give @a instant_health 1 5')
            if defense is not None:guard(defense)
            before=vit(1),vit(0)
            start=len(trace());shoot(attack)
            after=vit(1),vit(0)
            record(f'{mode} {label} {before}->{after}',start)
