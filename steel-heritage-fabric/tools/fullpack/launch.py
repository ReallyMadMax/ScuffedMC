"""Launch a private two-client rehearsal. Run after sourcing steel-env.sh."""
import json, hashlib, os, shlex, shutil, subprocess as sp, sys
from pathlib import Path

here=Path(__file__).resolve().parent
dev=here.parents[2]
sys.path.insert(0,str(dev/'steel-mod-requests'))
from headless import assemble,display,sandbox,steel
from headless.config import HeadlessConfig
cfg=HeadlessConfig(launch_prefix=[],heap='5G',file_cap=1024**3)
jdk=Path(os.environ['JAVA_HOME'])
base=Path.cwd()
assert base.is_relative_to(dev/'steel-heritage-fabric/build')
binary,jar=map(lambda s:Path(s).resolve(strict=True),sys.argv[1:])
clients=base/'clients'
server=base/'server'
port=25991
def sha(p):
    with p.open('rb') as f:return hashlib.file_digest(f,'sha256').hexdigest()
if not server.exists():
    steel.write_server_dir(server,binary,cfg.live_config,'ancestry',port)
    shutil.copytree(cfg.live_config,server/'config',dirs_exist_ok=True,ignore=shutil.ignore_patterns('config.toml','groups.toml'))
    assert steel._save_dir(server)==server/'saves'
else:
    shutil.copy2(binary,server/'steel')
profiles=steel._save_dir(server)/'global/ancestry.json'
profiles.write_text(json.dumps({str(steel.offline_uuid(n)):dict(ancestry="Human",**{"class":"Mage"}) for n in ("Headless","Rowan")}))
features=cfg.live_features.read_text().split()
assert 'ancestry' in features
print('Server',sha(binary),features,flush=True)
cp=sandbox.launch_info(cfg.instances['gl'],cfg.install).classpath
mixins=cfg.home/'headless/driver/src/main/java'
sp.run([jdk/'bin/javac','-proc:none','-cp',cp+':'+str(jar),'-d','driver',here/'HeadlessDriver.java',here/'ProbeMixin.java',*mixins.glob('*/mixin/MinecraftMixin.java')],check=True)
sp.run([jdk/'bin/jar','cf','driver.jar','-C','driver','.','-C',here/'resources','.'],check=True)
commands=[]
with display.HeadlessShell(cfg,base/'display',(1344,900)) as shell:
    for name,backend in [('Headless','gl'),('Rowan','vk')]:
        game=clients/name
        instance=cfg.instances[backend]
        if game.exists():shutil.rmtree(game)
        game.mkdir(parents=True)
        assemble.assemble_game(instance,game,[jar],base/'driver.jar',backend,None)
        # The isolated renderer and two clients share the host inotify quota.
        watcher=game/"config/forgeconfigapiport.toml"
        config=watcher.read_text() if watcher.exists() else 'disableConfigWatcher = false\n'
        watcher.write_text(config.replace("disableConfigWatcher = false","disableConfigWatcher = true"))
        mods=game/'mods'
        for f in (instance/'mods').glob('*.jar'):
            if assemble.mod_id(f)!='steel_heritage':assert sha(f)==sha(mods/f.name)
        print(backend,len(list(mods.glob('*.jar')))-1,'plus driver',sha(mods/jar.name),flush=True)
        cmd=sandbox.game_command(cfg,backend,game,join=f'127.0.0.1:{port}',script=game/'unused',out=game/'unused')
        cmd[0]=str(jdk/'bin/java')
        cmd[cmd.index('--username')+1]=name
        env=display.GL_ENV if backend=='gl' else shell.env()
        args=['env',*[f'{k}={v}' for k,v in env.items()],*cmd]
        commands.append(f'(cd {game} && exec '+shlex.join(args)+f') >{game}/run.log 2>&1 &')
    args=sandbox.bwrap_argv(cfg,clients,['/bin/bash','-c','\n'.join(commands+['wait'])],env={'SDL_AUDIO_DRIVER':'dummy','RUST_LOG':'info'},wayland_socket=shell.socket,steel_dir=server)
    args[1:1]=['--ro-bind',str(jdk),str(jdk)]
    sp.run(args,check=True,timeout=420)
