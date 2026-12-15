package steel.heritage;

import com.google.gson.Gson;
import com.google.gson.reflect.TypeToken;
import java.io.IOException;
import java.io.InputStreamReader;
import java.io.UncheckedIOException;
import java.nio.charset.StandardCharsets;
import java.util.List;
import java.util.Map;

record ClassTree(String practice, List<Talent> nodes) {
    private static final Map<String, ClassTree> TREES = load("class_trees");
    private static final Map<String, ClassTree> SHARED = load("shared_trees");

    record Talent(int id, double x, double y, String title, String icon, String detail,
                  List<String> tasks, List<Integer> parents, boolean any, int xp, String color) {
        int centerX() { return 3 + (int)Math.round(x * 3.4); }
        int centerY() { return 32 + (int)Math.round(y * 3.32); }
        int tint() { return 0xff000000 | Integer.parseInt(color.substring(1), 16); }
        boolean crown() { return id == 25 || id == 26; }
        boolean major() { return id == 23 || id == 24 || crown(); }
        boolean fork() { return id == 13 || id == 14; }
    }

    static ClassTree forJob(String name) { return TREES.getOrDefault(name,SHARED.get(name)); }

    Talent node(int id) {
        // Layouts omit different talents, so IDs are not list positions.
        return nodes.stream().filter(n -> n.id == id).findFirst().orElseThrow();
    }

    private static Map<String, ClassTree> load(String file) {
        var type = new TypeToken<Map<String, ClassTree>>() {};
        try (var reader = new InputStreamReader(ClassTree.class.getResourceAsStream(
                "/assets/steel_heritage/" + file + ".json"), StandardCharsets.UTF_8)) {
            return new Gson().fromJson(reader, type.getType());
        } catch (IOException e) {
            throw new UncheckedIOException(e);
        }
    }
}
