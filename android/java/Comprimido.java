package io.github.rustyfiles.android;
import java.io.*;
import java.util.*;
import org.json.*;
class Comprimido {
  static File base(File dir) {
    for (File p = dir; p != null; p = p.getParentFile())
      if (Reglas.comprimido(p.getName()) && p.isFile())
        return p;
    return null;
  }
  static List<Entrada> list(File file, File dir) throws Exception {
    JSONArray names = (JSONArray) Motor.call("list", file, "", "");
    String prefix = file.toPath().relativize(dir.toPath()).toString();
    if (!prefix.isEmpty())
      prefix += "/";
    Map<String, Entrada> items = new TreeMap<>();
    for (int i = 0; i < names.length(); i++) {
      String name = names.getString(i).replace('\\', '/');
      if (!name.startsWith(prefix))
        continue;
      String tail = name.substring(prefix.length());
      String part = tail.split("/", -1)[0];
      if (Reglas.nombre(part))
        items.put(part, new Entrada(new File(dir, part), tail.contains("/")));
    }
    return new ArrayList<>(items.values());
  }
  static void extract(Main m) {
    JSONArray paths = new JSONArray();
    for (File f : m.selected) paths.put(m.archive.toPath().relativize(f.toPath()).toString());
    m.ops.one("partial:" + paths, m.archive,
        new File(m.archive.getParentFile(), m.archive.getName() + " extraído"));
  }
}
