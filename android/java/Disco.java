package io.github.rustyfiles.android;
import java.io.*;
import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.util.*;
class Disco {
  final File dir;
  final long limite;
  Disco(File dir, long limite) {
    this.dir = dir;
    this.limite = limite;
  }
  static String clave(Entrada a) {
    return a.file.getAbsolutePath() + "|" + a.time + "|" + a.size;
  }
  File archivo(String key) throws Exception {
    byte[] bytes =
        MessageDigest.getInstance("SHA-256").digest(key.getBytes(StandardCharsets.UTF_8));
    return new File(dir, Base64.getUrlEncoder().withoutPadding().encodeToString(bytes));
  }
  long total;
  void registrar(File file) {
    total += file.length();
    if (total > limite)
      limpiar();
  }
  void limpiar() {
    total = 0;
    File[] files = dir.listFiles();
    if (files == null)
      return;
    Map<File, Long> fechas = new HashMap<>();

    for (File f : files) {
      total += f.length();
      fechas.put(f, f.lastModified());
    }
    if (total <= limite)
      return;
    Arrays.sort(files, Comparator.comparingLong(fechas::get));
    for (File f : files) {
      long n = f.length();
      if (f.delete())
        total -= n;
      if (total <= limite * 9 / 10)
        break;
    }
  }
}
