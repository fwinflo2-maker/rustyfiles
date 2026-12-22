package io.github.rustyfiles.android;
import java.io.*;
import java.text.*;
import java.util.*;
class Entrada {
  static final ThreadLocal<DateFormat> dates =
      ThreadLocal.withInitial(() -> DateFormat.getDateInstance(DateFormat.SHORT));
  String group = "";
  final File file;
  final boolean folder;
  final String name, date, type;
  final long size, time;
  final int level;
  Entrada(File f, boolean directory) {
    file = f;
    folder = directory;
    level = 0;
    size = time = 0;
    date = "";
    name = f.getName();
    type = folder ? "Carpeta" : "Archivo";
  }
  Entrada(File f, int depth) {
    file = f;
    folder = f.isDirectory();
    name = f.getName();
    level = depth;
    size = f.length();
    time = f.lastModified();
    date = dates.get().format(new Date(time));
    type = folder            ? "Carpeta"
        : name.contains(".") ? name.substring(name.lastIndexOf('.') + 1).toUpperCase(Locale.ROOT)
                             : "Archivo";
  }
}
