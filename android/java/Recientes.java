package io.github.rustyfiles.android;
import android.database.Cursor;
import android.provider.MediaStore;
import java.io.File;
import java.util.*;
class Recientes {
  static void load(Main m, List<Entrada> rows, boolean hidden) throws Exception {
    List<File> roots = m.volumes();
    try (Cursor c = m.getContentResolver().query(MediaStore.Files.getContentUri("external"),
             new String[] {"_data"}, "date_modified >= ? AND is_pending=0",
             new String[] {Long.toString(System.currentTimeMillis() / 1000 - 30L * 86400)},
             "date_modified DESC")) {
      if (c == null)
        throw new java.io.IOException("Índice de medios no disponible");
      while (rows.size() < 200 && c.moveToNext()) {
        String path = c.getString(0);
        if (path == null || Reglas.bloqueado(path) || path.contains("/" + Papelera.NOMBRE + "/")
            || (!hidden && path.contains("/.")))
          continue;
        File f = new File(path);
        if (roots.stream().noneMatch(r -> f.toPath().startsWith(r.toPath())))
          continue;
        try {
          if (f.isFile() && f.equals(f.getCanonicalFile()))
            rows.add(new Entrada(f, 0));
        } catch (java.io.IOException ignored) {
        }
      }
    }
  }
}
