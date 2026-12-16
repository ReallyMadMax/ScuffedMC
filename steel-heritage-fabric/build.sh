#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"
source /mnt/Fast/dev/steel-env.sh
audit="$HOME/Documents/curseforge/minecraft/Instances/${INSTANCE:-LSS TERRATONIC}/logs/instance_audit.txt"
api=/mnt/Fast/dev/vk-port/libs/fabric-api-0.166.2-26.3.jar
cp_game=$(tail -1 "$audit" | grep -o ' -cp [^ ]*' | sed 's/^ -cp //')
rm -rf build/classes build/libs
mkdir -p build/classes build/libs
unzip -oqj "$api" 'META-INF/jars/fabric-creative-tab-api-v1-*.jar' 'META-INF/jars/fabric-networking-api-v1-*.jar' 'META-INF/jars/fabric-api-base-*.jar' 'META-INF/jars/fabric-key-mapping-api-v1-*.jar' 'META-INF/jars/fabric-lifecycle-events-v1-*.jar' 'META-INF/jars/fabric-rendering-v1-*.jar' -d build/libs
# Fabric makes CreativeModeTab.Output public at runtime. Apply its class tweaker for javac too.
game_jar=$(tr ':' '\n' <<<"$cp_game" | grep '/versions/fabric-loader-[^/]*-26\.3/[^/]*\.jar$' | head -1)
loader=$(tr ':' '\n' <<<"$cp_game" | grep '/net/fabricmc/fabric-loader/' | head -1)
unzip -oqj "$loader" 'META-INF/jars/mixinextras-fabric-*.jar' -d build/libs
tab=$(echo build/libs/fabric-creative-tab-api-v1-*.jar)
tweaker=$(unzip -p "$tab" fabric.mod.json | jq -r .accessWidener)
unzip -p "$tab" "$tweaker" | grep '^transitive-accessible' >build/creative.tweaks
java ../steel-mod-tabs/tools/WidenForCompile.java build/creative.tweaks "$game_jar" build/creative-widened.jar
jei=${JEI_JAR:-"$HOME/Documents/curseforge/minecraft/Instances/LSS TERRATONIC/mods/jei-26.3-fabric-31.17.0.108.jar"}
javac --release 25 -proc:none -cp "build/creative-widened.jar:$jei:$cp_game:build/libs/*:/mnt/Fast/dev/vk-port/libs/voxy-lss.jar" -d build/classes $(find src/main/java -name '*.java')
gui=assets/steel_heritage/textures/gui
mkdir -p "build/classes/$gui"
javac --release 25 -proc:none -cp "$cp_game:build/classes" -d build/tools tools/JointFill.java tools/RuneRig.java tools/AnimateRunes.java tools/BakeRarity.java tools/BakeFamiliars.java tools/BakeWands.java tools/BakeSocketFlares.java tools/BakeGemCuts.java
java -cp "build/tools:build/classes:src/main/resources:$cp_game" AnimateRunes "src/main/resources/$gui/element_runes.png" "build/classes/$gui/element_runes_motion.png"
java -cp build/tools BakeRarity "build/classes/$gui/rarity_layers.png"
java -cp "build/tools:build/classes:src/main/resources:$cp_game" BakeWands build/classes/assets/steel_heritage
java tools/BakeBench.java concepts/wand-bench.jpeg build/classes/assets/steel_heritage
jar --create --file build/ancestry-0.1.10+26.3.jar -C build/classes . -C src/main/resources .
