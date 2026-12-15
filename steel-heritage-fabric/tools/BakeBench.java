import java.awt.image.BufferedImage;
import java.io.File;
import javax.imageio.ImageIO;

/** Extract the five orthographic tiles, excluding the reference sheet's frames. */
public class BakeBench {
    public static void main(String[] args) throws Exception {
        BufferedImage sheet = ImageIO.read(new File(args[0]));
        File dir = new File(args[1], "textures/block");
        dir.mkdirs();
        tile(sheet, dir, "top", 76, 192);
        tile(sheet, dir, "front", 324, 192);
        tile(sheet, dir, "side", 571, 192);
        tile(sheet, dir, "back", 76, 465);
        tile(sheet, dir, "bottom", 324, 465);
    }

    private static void tile(BufferedImage sheet, File dir, String face, int x, int y) throws Exception {
        BufferedImage tile = new BufferedImage(128, 128, BufferedImage.TYPE_INT_RGB);
        var g = tile.createGraphics();
        g.setRenderingHint(java.awt.RenderingHints.KEY_INTERPOLATION,
                           java.awt.RenderingHints.VALUE_INTERPOLATION_BICUBIC);
        g.drawImage(sheet, 0, 0, 128, 128, x, y, x + 196, y + 196, null);
        g.dispose();
        ImageIO.write(tile, "png", new File(dir, "wand_bench_" + face + ".png"));
    }
}
