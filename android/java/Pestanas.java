package io.github.rustyfiles.android;
import android.util.Base64;
import android.widget.*;
import java.io.*;
import java.util.*;
class Pestanas {
  Main m;
  List<Estado> list = new ArrayList<>();
  int i;
  Estado actual() {
    return list.get(i);
  }
  Pestanas(Main m) {
    this.m = m;
    try (ObjectInputStream in = new ObjectInputStream(new ByteArrayInputStream(
             Base64.decode(m.getSharedPreferences("sesion", 0).getString("tabs", ""), 0)))) {
      i = in.readInt();
      list = (List<Estado>) in.readObject();
      apply();
    } catch (Exception e) {
      i = 0;
      list.clear();
      list.add(new Estado(m.dir, m.mode));
    }
  }
  void capture() {
    Estado t = actual();
    if (m.horizontal != null) {
      File key = m.grids.isEmpty() ? t.dir : (File) m.grids.get(m.grids.size() - 1).getTag();
      t.horizontal.put(key, m.horizontal.getScrollX());
      m.horizontal = null;
    }
    t.dir = m.dir;
    t.mode = m.mode;
    t.sort = m.sort;
    t.desc = m.desc;
    t.group = m.group;
    t.selected = m.selected;
    t.back = m.back;
    t.forward = m.forward;
    for (GridView grid : m.grids)
      if (grid.getChildCount() > 0)
        t.scroll.put((File) grid.getTag(), grid.getFirstVisiblePosition());
    m.grids.clear();
  }
  void save() {
    capture();
    try {
      ByteArrayOutputStream bytes = new ByteArrayOutputStream();
      ObjectOutputStream out = new ObjectOutputStream(bytes);
      out.writeInt(i);
      out.writeObject(list);
      out.close();
      m.getSharedPreferences("sesion", 0)
          .edit()
          .putString("tabs", Base64.encodeToString(bytes.toByteArray(), 2))
          .apply();
    } catch (Exception e) {
      m.msg("No se pudieron guardar las pestañas");
    }
  }
  void apply() {
    Estado t = actual();
    m.dir = t.dir;
    m.mode = t.mode;
    m.sort = t.sort;
    m.desc = t.desc;
    m.group = t.group;
    m.selected = t.selected;
    m.back = t.back;
    m.forward = t.forward;
    m.focus = null;
    m.last = null;
    m.multi = t.selected.size() > 1;
    m.expanded.clear();
  }
  void change(int n) {
    capture();
    i = n;
    apply();
    m.refresh();
  }
  void add(File f) {
    list.add(new Estado(f, m.mode));
    change(list.size() - 1);
  }
  void close() {
    if (list.size() == 1) {
      m.finish();
      return;
    }
    m.horizontal = null;
    m.grids.clear();
    list.remove(i);
    i = Math.min(i, list.size() - 1);
    apply();
    m.refresh();
  }
  void bar(LinearLayout main) {
    if (list.size() < 2)
      return;
    LinearLayout row = m.box(true);
    for (int j = 0; j < list.size(); j++) {
      int n = j;
      File f = list.get(j).dir;
      TextView v = m.button(m.name(f), () -> change(n));
      if (n == i) {
        v.setBackground(m.round(m.tint));
        v.setTextColor(m.tema.blueOnTint);
      } else {
        v.setTextColor(m.tema.sub);
      }
      m.drag.target(v, f, () -> change(n));
      row.addView(v);
      if (n == i) {
        TextView x = m.button("×", this::close);
        x.setContentDescription("Cerrar pestaña");
        row.addView(x);
      }
    }
    main.addView(m.strip(row));
  }
}
