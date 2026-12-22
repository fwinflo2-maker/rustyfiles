package io.github.rustyfiles.android;
import android.content.*;
import android.text.*;
import android.text.style.*;
import android.widget.*;
import java.io.*;
import java.util.*;
class Etiquetas {
  Main m;
  SharedPreferences p;
  String[] names = {"Rojo", "Naranja", "Amarillo", "Verde", "Azul", "Morado", "Gris"};
  int[] colors = {
      0xffed4848, 0xffff9030, 0xffdeb500, 0xff3ab975, 0xff429af0, 0xffa565de, 0xff93989a};
  volatile Map<File, Integer> data = new HashMap<>();
  Etiquetas(Main m) {
    this.m = m;
    p = m.getSharedPreferences("etiquetas", 0);
    for (String k : p.getAll().keySet())
      if (k.startsWith("/"))
        data.put(new File(k), p.getInt(k, 0));
    for (int i = 0; i < 7; i++) names[i] = p.getString("" + i, names[i]);
  }
  File path(int i) {
    return new File(m.trash.getParentFile(), "color" + i);
  }
  int index(File f) {
    for (int i = 0; i < 7; i++)
      if (f.equals(path(i)))
        return i;
    return -1;
  }
  SpannableStringBuilder dots(File f, String name) {
    SpannableStringBuilder s = new SpannableStringBuilder();
    for (int i = 0; i < 7; i++)
      if ((data.getOrDefault(f, 0) & 1 << i) != 0) {
        s.append("● ", new ForegroundColorSpan(colors[i]), 33);
      }
    return s.append(name);
  }
  synchronized void save(Map<File, Integer> next) {
    SharedPreferences.Editor e = p.edit();
    for (File f : data.keySet())
      if (!next.containsKey(f))
        e.remove(f.getPath());
    for (File f : next.keySet()) e.putInt(f.getPath(), next.get(f));
    e.apply();
    data = next;
  }
  synchronized void move(Map<File, File> map) {
    save(Cambios.remap(data, map));
  }
  void edit() {
    Marco.Sheet s = m.new Sheet("Etiquetas");
    for (int i = 0; i < 7; i++) {
      int n = i, bit = 1 << i;
      LinearLayout row = m.box(true);
      CheckBox c = new CheckBox(m.ui);
      c.setText(names[i]);
      c.setTextColor(colors[i]);
      m.estiloCheck(c, colors[i]);
      c.setChecked(m.selected.stream().allMatch(f -> (data.getOrDefault(f, 0) & bit) != 0));
      c.setContentDescription(names[i]);
      c.setOnCheckedChangeListener((v, on) -> toggle(bit, on));
      m.flex(row, c);
      row.addView(m.button("Editar nombre", () -> {
        s.dialog.dismiss();
        m.input("Etiqueta", names[n], x -> {
          names[n] = x;
          p.edit().putString("" + n, x).apply();
          m.refresh();
        });
      }));
      s.body.addView(row);
    }
    s.dialog.setOnDismissListener(d -> m.refresh());
    s.action("Cerrar", () -> {});
    s.open();
  }
  synchronized void toggle(int bit, boolean on) {
    Map<File, Integer> next = new HashMap<>(data);
    for (File f : m.selected) {
      int mask = data.getOrDefault(f, 0);
      mask = on ? mask | bit : mask & ~bit;
      if (mask == 0)
        next.remove(f);
      else
        next.put(f, mask);
    }
    save(next);
  }
  synchronized void remove(File root) {
    Map<File, Integer> next = new HashMap<>(data);
    next.keySet().removeIf(f -> f.toPath().startsWith(root.toPath()));
    save(next);
  }
}
