"""Move large items by each quadrant using actual mouse events in the wand bench."""
from verify import clients, ready, send, cmd


def exercise(index):
    player = clients[index].name

    def act(line, pause=.22):
        send(index, line, pause)

    def report():
        act("report")
        cursor, *items = (clients[index] / "report").read_text().splitlines()
        return cursor, {int(row.split()[0]):row for row in items}

    cmd("tp "+player+" -95.5 200 300.5")
    act("look 0 20")
    for rank in ("Unique", "Legendary", "Mythic", "Divine"):
        cmd("gamemode creative "+player)
        cmd("clear "+player)
        act('stock stick;stick;"Fire" "' + rank + '"')
        cmd("gamemode survival "+player)
        act("select 5")
        act("use true")
        act("use false", .45)
        assert (clients[index]/"state").read_text().startswith("WandScreen")
        origin=0
        for dy in range(2 if rank=="Unique" else 1):
            for dx in range(2):
                def point(col):
                    return f"tap {-72+18*(col+dx)} {43+18*dy}"
                act(point(origin))
                cursor,items=report()
                assert "paper" in cursor and 10+origin not in items,(player,rank,dx,dy,cursor,items)
                origin=5-origin
                act(point(origin),.33)
                cursor,items=report()
                assert cursor=="cursor=0 minecraft:air" and set(items)=={28,29,10+origin} and rank in items[10+origin],(player,rank,dx,dy,cursor,items)
                print(player,rank,dx,dy,"passed",flush=True)
        act("close")
    cmd("gamemode creative "+player)
    cmd("clear "+player)
    act("stock stick;gold_ingot;gold_ingot")
    cmd("gamemode survival "+player)
    act("use true")
    act("use false",.45)
    for point in ("-72 79","-54 79","-72 43"):
        act("shiftclick "+point)
    cursor,items=report()
    assert set(items)=={0,1,5,10} and 'gold_ingot' in items[10] and '"elements":["Divine"]' in items[0],items
    print(player,"Divine solo passed",flush=True)
    act("close")
    cmd("gamemode creative "+player)
    cmd("clear "+player)
    act('stock "Fire" "Common";"Water" "Common"')
    cmd("give "+player+" dark_oak_planks")
    cmd("gamemode survival "+player)
    act("use true")
    act("use false",.45)
    for point in ("-72 79","-54 79","-72 102","0 -16"):
        act("shiftclick "+point,.4)
    assert "ancestry_staff_v1" in report()[1][44]
    act("hover 0 19",3.3)  # Let the binding animation finish before the next click.
    # Pick up the right half at the hotbar boundary, then drop it by that half.
    for src,dest,slot in [("72 102","0 43",13),("-18 43","-72 102",37)]:
        act("tap "+src)
        assert "stick" in report()[0]
        act("tap "+dest,.33)
        cursor,items=report()
        assert cursor=="cursor=0 minecraft:air" and set(items)=={slot} and "ancestry_staff_v1" in items[slot],(cursor,items)
    print(player,"staff both halves passed",flush=True)
    act("close")
    act("select 0")
    for i in range(4):
        act("shot staff-gem-"+str(i),.41)
    cmd("tp "+player+" -90.5 200 302.5")


if __name__=="__main__":
    ready()
    cmd("gamemode creative @a")
    cmd("fill -101 199 296 -86 199 306 stone")
    cmd("setblock -96 200 303 steel_heritage:wand_crafting_bench[facing=north]")
    for index in range(2):
        exercise(index)
    cmd("setblock -96 200 303 air")
