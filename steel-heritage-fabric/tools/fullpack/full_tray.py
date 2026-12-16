"""Rehearse a completely full wand with zero or one element in the isolated pack."""
import json
from verify import clients, ready, send, cmd, trace


def check(idx,mode,mixed=False):
    name=clients[idx].name
    def act(line,t=.22):send(idx,line,t)
    def report():
        path=clients[idx]/'report'
        path.unlink(missing_ok=True)
        act('report')
        cursor,*rows=path.read_text().splitlines()
        assert cursor=='cursor=0 minecraft:air',cursor
        return {int(r.split()[0]):r for r in rows}
    def settle(wanted):
        for _ in range(10):
            rows=report()
            if set(rows)==wanted:return rows
        raise AssertionError({i:s[:112] for i,s in rows.items()})
    act('close')
    cmd('gamemode creative '+name)
    cmd('clear '+name)
    cmd('tp '+name+' -95.5 200 300.5')
    act('look 0 20')
    runes=['Channel','Power','Bounce','Reach','Swift','Size','Echo','Lasting']
    ingredients=["ancestry_sigil_v1:'"+json.dumps([{'Rune':r},'Common'],separators=(',',':'))+"'" for r in runes]
    if mixed:
        ingredients[-1]='"Fire" "Common"'
    # Stock positions are set by the headless driver's stock action.
    act('stock stick;'+';'.join(ingredients),.6)
    act('select 1')
    cmd('gamemode '+mode+' '+name)
    act('use true', .55)
    act('use false', .85)
    assert (clients[idx]/'state').read_text().startswith('WandScreen')
    for point in ['-72 79','-54 79','-72 43','-18 43','36 43','-36 79','-18 79','0 79','18 79']:
        act('shiftclick '+point,.23)
    act('hover 85 30',.6)
    rows=settle(set(range(10)))
    expected='"elements":["Fire"]' if mixed else '"elements":[]'
    assert expected in rows[0] and all('"'+r+'"' in rows[0] for r in (runes[:-1] if mixed else runes)),rows[0]
    act('hover 0 -15',.65)
    act('shot '+('mixed-' if mixed else 'eight-')+mode)
    act('hover 0 32')
    act('tap -32 8')
    act('tap -54 102',.6)
    bag=settle({38})
    assert 'ancestry_wand_v1' in bag[38]
    act('shiftclick -54 102',1.1)
    restored=settle(set(range(10)))
    assert rows==restored,restored
    act('close',.95)
    bag=report()
    assert len(bag)==1 and 'ancestry_wand_v1' in next(iter(bag.values())),bag
    sl=next(iter(bag))
    assert 36<=sl<45,sl
    act('select '+str(sl-36))
    # Aim clear of the bench so use tests the wand instead of reopening the menu.
    act("look 0 -40",.45)
    if mixed:
        print(name,'seven modifiers and Fire crafted and reopened')
        cmd('tp '+name+' -90.5 200 302.5')
        return
    start=len(trace())
    act('key v',.55)
    act('use true',.65)
    act('use false',.3)
    assert not any('CUE ' in l and ' wand ' in l for l in trace()[start:].splitlines())
    assert report()==bag
    print(name,mode,'all 8 modifiers preserved, no shot, beam or mana spent')
    cmd('tp '+name+' -90.5 200 302.5')

if __name__ == "__main__":
    ready()
    cmd('gamemode creative @a')
    cmd('fill -101 199 296 -86 199 306 stone')
    cmd('setblock -96 200 303 steel_heritage:wand_crafting_bench[facing=north]')
    for i,m in enumerate(('creative','survival')):
        check(i,m)
    check(0,'survival',True)
    cmd('setblock -96 200 303 air')
