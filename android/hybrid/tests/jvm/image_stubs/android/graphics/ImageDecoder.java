package android.graphics;

import android.content.res.AssetManager;
import android.util.Size;
import java.io.ByteArrayInputStream;
import java.io.File;
import java.io.IOException;
import java.nio.ByteBuffer;
import javax.imageio.ImageIO;

// Keep the source dimensions separate from the requested thumbnail.
public class ImageDecoder {
    public record Source(File file, byte[] bytes) {}
    public record ImageInfo(Size getSize) {}
    private int width, height;

    public void setAllocator(int allocator) {}
    public void setMemorySizePolicy(int policy) {}
    public void setTargetSize(int width, int height) {
        this.width = width;
        this.height = height;
    }
    public interface OnHeaderDecodedListener {
        void onHeaderDecoded(ImageDecoder decoder, ImageInfo info, Source source);
    }

    public static Source createSource(AssetManager assets, String path) {
        return new Source(new File(assets.root(), path), null);
    }

    public static Source createSource(ByteBuffer buffer) {
        byte[] bytes = new byte[buffer.remaining()];
        buffer.get(bytes);
        return new Source(null, bytes);
    }

    public static Bitmap decodeBitmap(Source source, OnHeaderDecodedListener listener) throws IOException {
        var image = source.file() != null
            ? ImageIO.read(source.file())
            : ImageIO.read(new ByteArrayInputStream(source.bytes()));
        if (image == null) throw new IOException("invalid image");
        var decoder = new ImageDecoder();
        decoder.setTargetSize(image.getWidth(), image.getHeight());
        listener.onHeaderDecoded(decoder, new ImageInfo(new Size(image.getWidth(), image.getHeight())), source);
        var bitmap = Bitmap.createBitmap(decoder.width, decoder.height, Bitmap.Config.ARGB_8888);
        bitmap.setPixel(0, 0, image.getRGB(0, 0));
        return bitmap;
    }
}
