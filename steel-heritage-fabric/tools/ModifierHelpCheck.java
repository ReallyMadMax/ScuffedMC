package steel.heritage;

import java.util.ArrayList;
import java.util.HashSet;
import net.minecraft.network.chat.Component;

public final class ModifierHelpCheck {
    public static void main(String[] args) {
        for (int rank=0; rank<8; rank++) {
            var stats=new HashSet<String>();
            for (var rune:WandSocket.values()) {
                var help=new ModifierHelp(rune,rank,true);
                var lines=new ArrayList<Component>();
                lines.add(Component.literal(rune.name()));
                lines.add(Component.literal("Modifier slot · +"+rank*3+"% spell power"));
                help.describe(lines,false);
                if(lines.size()!=3 || !stats.add(lines.get(2).getString()) ||
                    lines.get(2).getString().contains("Modifier slot"))throw new AssertionError(lines);
                var advanced=new ArrayList<Component>();
                advanced.add(lines.getFirst());
                help.describe(advanced,true);
                boolean shared=rank>0 && switch(rune){
                    case Size,Reach,Power,Lasting -> false;
                    default -> true;
                };
                if(advanced.size()!=(shared?4:3) || (shared &&
                        !advanced.getLast().getString().contains("+"+rank*3+"% spell power")))
                    throw new AssertionError(advanced);
            }
        }
        System.out.println("Checked normal and advanced stats at all ranks.");
    }
}
