package io.github.rustyfiles.android;
import android.view.*;
import android.widget.*;
import java.util.*;
class Galeria {
  static void show(Main m, List<Entrada> rows) {
    LinearLayout l = m.box(false);
    m.content.addView(l, -1, -1);
    if (rows.isEmpty()) {
      l.addView(m.label("Sin elementos"));
      return;
    }
    FrameLayout frame = new FrameLayout(m.ui);
    m.flex(l, frame);
    TextView info = m.label("");
    l.addView(info);
    Gallery strip = new Gallery(m.ui);
    m.gallery = strip;
    strip.setSpacing(m.dp(6));
    l.addView(strip, -1, m.dp(100));
    strip.setAdapter(new BaseAdapter() {
      public int getCount() {
        return rows.size();
      }
      public Object getItem(int i) {
        return rows.get(i);
      }
      public long getItemId(int i) {
        return i;
      }
      public View getView(int i, View old, ViewGroup parent) {
        Entrada a = rows.get(i);
        ImageView v = old == null ? new ImageView(m.ui) : (ImageView) old;
        v.setLayoutParams(new Gallery.LayoutParams(m.dp(90), m.dp(90)));
        m.thumbs.bind(m, v, a);
        v.setContentDescription(a.name);
        return v;
      }
    });
    strip.setOnItemSelectedListener(new AdapterView.OnItemSelectedListener() {
      public void onNothingSelected(AdapterView<?> p) {}
      public void onItemSelected(AdapterView<?> p, View v, int i, long id) {
        if (m.visibleRows != rows)
          return;
        Entrada a = rows.get(i);
        if (Reglas.bloqueado(a.file.getPath())) {
          m.clear();
          m.update();
          frame.removeAllViews();
          info.setText("Android restringe el acceso a esta carpeta");
          return;
        }
        m.clear();
        m.focus = a;
        m.selected.add(a.file);
        m.update();
        frame.removeAllViews();
        info.setText((a.folder ? Diseno.nombre(a.name) : a.name) + " · " + a.type + " · "
            + m.bytes(a.size) + " · " + a.date);
        ImageView img = new ImageView(m.ui);
        frame.addView(img, -1, -1);
        if (!a.folder && Lectura.tipo(a.file).startsWith("image/"))
          m.pantalla.mostrar(img, rows, i);
        else
          m.thumbs.bind(m, img, a);
        if (a.folder && !m.bin())
          m.drag.target(img, a.file, () -> m.go(a.file));
        img.setOnClickListener(x -> {
          if (m.bin())
            m.ops.menu(a);
          else if (a.folder)
            m.go(a.file);
          else
            m.quick.show(a);
        });
        img.setOnLongClickListener(x -> {
          if (!m.bin())
            m.drag.source = x;
          m.ops.menu(a);
          return true;
        });
      }
    });
    strip.setSelection(Math.max(0, rows.indexOf(m.focus)));
  }
}
