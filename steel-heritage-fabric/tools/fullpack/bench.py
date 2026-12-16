"""Exercise real bench mouse events in the isolated two-client rehearsal."""
from verify import clients, ready, send, cmd


def check(player, mode):
    name = clients[player].name

    def act(action, delay=.15):
        send(player, action, delay)

    def report():
        path = clients[player] / 'report'
        path.unlink(missing_ok=True)
        act('report')
        cursor, *rows = path.read_text().splitlines()
        assert cursor == 'cursor=0 minecraft:air', (name, mode, cursor, rows)
        return {int(row.split()[0]): row for row in rows}

    act('close')
    cmd('gamemode creative ' + name)
    cmd('clear ' + name)
    cmd('tp ' + name + ' -95.5 200 300.5')
    act('look 0 20')
    second = 'Water' if mode == 'survival' else 'Air'
    act(f'stock stick;"Fire" "Common";"{second}" "Common"')
    cmd('give ' + name + ' gunpowder')
    act('select 1')
    cmd('gamemode ' + mode + ' ' + name)
    act('use true')
    act('use false', .4)
    assert (clients[player] / 'state').read_text().startswith('WandScreen')
    for point in ('-72 79', '-54 79', '-72 43', '-72 102'):
        act('shiftclick ' + point, .07)
    act('hover 0 20', .45)
    inputs = report()
    assert set(inputs) == {0, 1, 2, 3, 5}
    act('tap 0 8')  # Open the matchup wheel without leaving the container.
    act('hover 80 20', .65)
    assert '"elements":["Fire","' + second + '"]' in inputs[0], inputs
    act('shot fire-' + second.lower() + '-' + mode)
    act('hover -59 -1', .65)  # Divine should read 0% while both runes stay gold.
    act('shot divine-' + mode)
    act('tap -32 8')  # Combine must not receive clicks through the chart.
    act('tap 124 -104')  # Back
    assert report() == inputs
    act('tap -32 8')
    act('tap -54 102', .4)
    bag = report()
    assert set(bag) == {38} and 'ancestry_wand_v1' in bag[38], bag
    act('shiftclick -54 102', 1.1)
    act('shot edit-' + mode)
    assert set(report()) == {0, 1, 2, 3, 5}
    act('tap -18 79', .35)
    assert set(report()) == {0, 1, 2, 3, 5}
    act('close', .55)
    bag = report()
    assert len(bag) == 1 and 'ancestry_wand_v1' in next(iter(bag.values())), bag
    cmd('tp ' + name + ' -90.5 200 302.5')
    print(name, mode, 'passed', flush=True)


if __name__ == '__main__':
    ready()
    cmd('gamemode creative @a')
    cmd('fill -101 199 296 -86 199 306 stone')
    cmd('setblock -96 200 303 steel_heritage:wand_crafting_bench[facing=north]')
    for index in range(2):
        for game_mode in ('creative', 'survival'):
            check(index, game_mode)
    cmd('setblock -96 200 303 air')
