package io.github.rustyfiles.android;
import java.io.*;
import java.util.*;
class Estado implements Serializable {
  private static final long serialVersionUID = 1L;
  Map<File, Integer> horizontal = new HashMap<>();
  File dir;
  int mode, sort, group;
  boolean desc;
  ArrayDeque<File> back = new ArrayDeque<>(), forward = new ArrayDeque<>();
  Set<File> selected = new LinkedHashSet<>();
  Map<File, Integer> scroll = new HashMap<>();
  Estado(File f, int v) {
    dir = f;
    mode = v;
  }
  static File volume(File f, File home) {
    while (f.getParentFile() != null && !f.equals(home) && !"/storage".equals(f.getParent()))
      f = f.getParentFile();
    return f;
  }
  static boolean mover(File a, File b, File home) {
    return volume(a, home).equals(volume(b, home));
  }
  static boolean destino(Collection<File> files, File dst) {
    if (files.isEmpty() || Reglas.bloqueado(dst.getPath()))
      return false;
    for (File f : files)
      if (dst.equals(f.getParentFile()) || dst.toPath().startsWith(f.toPath())
          || Reglas.bloqueado(f.getPath()))
        return false;
    return true;
  }
  static final ThreadLocal<java.text.SimpleDateFormat> months =
      ThreadLocal.withInitial(() -> new java.text.SimpleDateFormat("yyyy-MM", Locale.ROOT));
  static String grupo(int g, String type, long time, long size) {
    if (g == 1)
      return type;
    if (g == 2)
      return months.get().format(new Date(time));
    if (g == 3)
      return size < 1048576 ? "Menos de 1 MiB" : size < 104857600 ? "1 a 100 MiB" : "100 MiB o más";
    return "";
  }
}
