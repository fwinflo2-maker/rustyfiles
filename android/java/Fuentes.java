package io.github.rustyfiles.android;
import android.content.*;
import android.database.Cursor;
import android.graphics.*;
import android.graphics.drawable.Drawable;
import android.media.*;
import android.net.Uri;
import android.os.CancellationSignal;
import android.provider.MediaStore;
import android.util.*;
import java.io.*;
import java.util.*;

class Fuentes {
  final Main m;
  Fuentes(Main m) {
    this.m = m;
  }
  static class Medio {
    Uri uri;
    long duracion;
  }
  final LruCache<String, Map<String, Medio>> carpetas = new LruCache<>(16);
  synchronized Medio buscar(Entrada a, CancellationSignal signal) {
    signal.throwIfCanceled();
    String dir = a.file.getParent();
    Map<String, Medio> ids = carpetas.get(dir);
    if (ids == null) {
      ids = new HashMap<>();
      Uri files = MediaStore.Files.getContentUri("external");
      try (Cursor c = m.getContentResolver().query(files,
               new String[] {"_id", "_data", "duration", "media_type", "volume_name"},
               "_data LIKE ? AND media_type IN (1,3)", new String[] {dir + "/%"}, null, signal)) {
        while (c != null && c.moveToNext()) {
          signal.throwIfCanceled();
          String path = c.getString(1);
          if (path == null || !dir.equals(new File(path).getParent()))
            continue;
          Medio item = new Medio();
          String volume = c.getString(4);
          item.uri = ContentUris.withAppendedId(c.getInt(3) == 3
                  ? MediaStore.Video.Media.getContentUri(volume)
                  : MediaStore.Images.Media.getContentUri(volume),
              c.getLong(0));
          item.duracion = c.getLong(2) / 1000;
          ids.put(path, item);
        }
      } catch (Exception ignored) {
        signal.throwIfCanceled();
      }
      carpetas.put(dir, ids);
    }
    return ids.get(a.file.getPath());
  }
  static void tiempo(String origen, long inicio) {
    Log.d("ArchivosTiempo",
        origen + " " + (android.os.SystemClock.elapsedRealtime() - inicio) + " ms");
  }
  Bitmap obtener(Miniaturas mini, Entrada a, boolean wide, CancellationSignal signal, long inicio)
      throws Exception {
    if (a.type.equals("APK")) {
      android.content.pm.PackageManager pm = m.getPackageManager();
      android.content.pm.PackageInfo pkg = pm.getPackageArchiveInfo(a.file.getPath(), 0);
      pkg.applicationInfo.sourceDir = pkg.applicationInfo.publicSourceDir = a.file.getPath();
      Drawable icon = pkg.applicationInfo.loadIcon(pm);
      Bitmap b = Bitmap.createBitmap(200, 200, Bitmap.Config.ARGB_8888);
      icon.setBounds(0, 0, 200, 200);
      icon.draw(new Canvas(b));
      tiempo("apk", inicio);
      return b;
    }
    if (a.type.equals("PDF")) {
      Bitmap b = mini.page(a);
      tiempo("pdf", inicio);
      return b;
    }
    boolean video = Lectura.tipo(a.file).startsWith("video/");
    Medio item = buscar(a, signal);
    Size size = new Size(380, 300);
    Bitmap source = null;
    String origen = "sistema";
    if (item != null)
      try {
        source = m.getContentResolver().loadThumbnail(item.uri, size, signal);
      } catch (Exception ignored) {
        signal.throwIfCanceled();
      }
    if (source == null && !video) {
      try {
        ExifInterface exif = new ExifInterface(a.file);
        byte[] data = exif.getThumbnailBytes();
        if (data != null) {
          Bitmap small = BitmapFactory.decodeByteArray(data, 0, data.length);
          if (small != null && Math.min(small.getWidth(), small.getHeight()) >= 200
              && Math.max(small.getWidth(), small.getHeight()) >= 360) {
            Matrix matrix = new Matrix();
            switch (exif.getAttributeInt(ExifInterface.TAG_ORIENTATION, 1)) {
              case 2:
                matrix.setScale(-1, 1);
                break;
              case 3:
                matrix.setRotate(180);
                break;
              case 4:
                matrix.setScale(1, -1);
                break;
              case 5:
                matrix.setScale(-1, 1);
                matrix.postRotate(-90);
                break;
              case 6:
                matrix.setRotate(90);
                break;
              case 7:
                matrix.setScale(-1, 1);
                matrix.postRotate(90);
                break;
              case 8:
                matrix.setRotate(-90);
                break;
            }
            source =
                Bitmap.createBitmap(small, 0, 0, small.getWidth(), small.getHeight(), matrix, true);
            origen = "exif";
          }
        }
      } catch (Exception ignored) {
      }
    }
    signal.throwIfCanceled();
    if (source == null) {
      origen = video ? "video" : "submuestreo";
      source = video ? ThumbnailUtils.createVideoThumbnail(a.file, size, signal)
                     : imagen(a, 540, 540, signal);
    }
    signal.throwIfCanceled();
    Bitmap result = mini.media(source, video, wide, item == null ? 0 : item.duracion);
    tiempo(origen, inicio);
    return result;
  }
  // ImageDecoder applies EXIF orientation automatically when decoding.
  static Bitmap imagen(Entrada a, int w, int h, CancellationSignal signal) throws IOException {
    signal.throwIfCanceled();
    Bitmap result =
        ImageDecoder.decodeBitmap(ImageDecoder.createSource(a.file), (decoder, info, src) -> {
          signal.throwIfCanceled();
          Size s = info.getSize();
          double factor =
              Math.min(1, Math.min((double) w / s.getWidth(), (double) h / s.getHeight()));
          decoder.setAllocator(ImageDecoder.ALLOCATOR_SOFTWARE);
          decoder.setTargetSize(Math.max(1, (int) (s.getWidth() * factor)),
              Math.max(1, (int) (s.getHeight() * factor)));
        });
    signal.throwIfCanceled();
    return result;
  }
}
