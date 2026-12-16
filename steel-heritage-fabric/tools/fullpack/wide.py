"""Craft a staff and shift-pull stacks via Tom's on both isolated clients."""
import time
from verify import clients, ready, send, cmd


def exercise(index):
    player = clients[index].name

    def act(line, wait=.19):
        send(index, line, wait)

    def report():
        file = clients[index] / 'report'
        file.unlink(missing_ok=True)
        act('report')
        cursor, *items = file.read_text().splitlines()
        assert cursor == 'cursor=0 minecraft:air', cursor
        return {int(row.split()[0]): row for row in items}

    def open_menu(screen):
        act('use true')
        act('use false', .45)
        # The driver rewrites this file every frame. A read can catch the truncate.
        for _ in range(40):
            state = (clients[index] / 'state').read_text()
            if state.startswith(screen + ' '):
                return
            time.sleep(.05)
        raise AssertionError((player, screen, state))

    def pull(chest_source, label):
        cmd('setblock -96 200 303 air')
        act('look 0 14')
        open_menu('ContainerScreen')
        act('quick ' + str(chest_source), .35)
        assert 0 in report()
        act('close')
        cmd('setblock -96 200 303 toms_storage:storage_terminal[facing=south,pos=center]')
        act('look 0 20')
        open_menu('StorageTerminalScreen')
        act('hover -81 -75', 1.0)
        act('shiftclick -81 -75', .8)
        act('hover 0 0')
        act('close')
        open_menu('StorageTerminalScreen')
        act('shot ' + label)
        items = report()
        act('close')
        return items

    cmd('gamemode creative ' + player)
    cmd('clear ' + player)
    cmd('tp ' + player + ' -95.5 200 300.5')
    cmd('setblock -96 200 303 steel_heritage:wand_crafting_bench[facing=north]')
    cmd('setblock -96 200 304 chest')
    act('look 0 20')
    act('stock "Fire" "Common"')
    cmd('give ' + player + ' dark_oak_planks')
    cmd('gamemode survival ' + player)
    act('select 5')
    open_menu('WandScreen')
    for target in ('-72 79', '-72 102', '0 -16'):
        act('shiftclick ' + target, .35)
    assert 'ancestry_staff_v1' in report()[44]
    act('close')
    cmd('give ' + player + ' dirt 32')
    items = pull(54, 'staff-reservation')
    assert set(items) == {33, 34} and '32 minecraft:dirt' in items[33] and 'ancestry_staff_v1' in items[34], items
    # Chest slots 61 and 62 correspond to hotbar cells 8 and 9.
    items = pull(61, 'staff-return')
    assert set(items) == {33, 34} and 'ancestry_staff_v1' in items[34], items
    print(player, 'staff transfers passed', flush=True)
    for rank in ('Unique', 'Legendary', 'Mythic', 'Divine'):
        cmd('gamemode creative ' + player)
        cmd('clear ' + player)
        act('stock stick;stick;"Fire" "' + rank + '"')
        cmd('gamemode survival ' + player)
        items = pull(27, 'rune-' + rank)
        # A 2x2 rune needs two main inventory rows. The two spare sticks
        # occupy 18 and 19 in the terminal. The hotbar starts at 27.
        target = 16 if rank == 'Unique' else 34
        assert set(items) == {18, 19, target} and rank in items[target], items
        print(player, rank, 'passed', flush=True)
    cmd('tp ' + player + ' -90.5 200 302.5')
    cmd('setblock -96 200 303 air')
    cmd('setblock -96 200 304 air')


if __name__ == '__main__':
    ready()
    cmd('gamemode creative @a')
    cmd('fill -101 199 296 -86 199 306 stone')
    cmd('fill -101 200 296 -86 204 306 air')
    for client in range(2):
        exercise(client)
