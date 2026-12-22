package io.github.rustyfiles.android;
import static io.github.rustyfiles.android.Marco.*;

import android.view.*;
import android.widget.*;
import java.io.*;
import java.util.*;
class Vistas {
  static void render(Main m, List<File> cols, List<List<Entrada>> all, int view, long free) {
    m.gallery = null;
    m.visibleRows = all.get(all.size() - 1);
    if (!m.selected.isEmpty()) {
      Set<File> present = new HashSet<>();
      for (List<Entrada> column : all)
        for (Entrada a : column)
          if (m.selected.contains(a.file)) {
            present.add(a.file);
            m.focus = a;
          }
      m.selected.retainAll(present);
    }
    m.grids.clear();
    if (view == 3) {
      Galeria.show(m, m.visibleRows);
      m.summary = Diseno.cantidad(m.visibleRows.size()) + " · " + m.bytes(free) + " disponibles";
      m.update();
      return;
    }
    m.preview = null;
    LinearLayout line = m.box(true);
    if (view == 0)
      m.content.addView(m.horizontal = m.strip(line), F, F);
    else
      m.content.addView(line, F, F);
    for (int i = 0; i < cols.size(); i++) {
      List<Entrada> rows = all.get(i);
      File child = i + 1 < cols.size() ? cols.get(i + 1) : null;
      LinearLayout col = m.box(false);
      col.setBackgroundColor(i % 2 == 0 ? m.bg : m.tema.zebra);
      if (view == 0)
        col.addView(m.title(m.name(cols.get(i))));
      if (view == 1) {
        LinearLayout head = m.box(true);
        head.setPadding(m.dp(5), 0, m.dp(4), 0);
        int j = 0;
        for (String s : new String[] {"Nombre", "Fecha", "Tamaño", "Tipo"}) {
          int k = j++;
          TextView v = m.button(s + (m.sort == k ? (m.desc ? " ↓" : " ↑") : ""), () -> {
            m.desc = m.sort == k && !m.desc;
            m.sort = k;
            m.refresh();
          });
          v.setTextSize(12);
          v.setSingleLine();
          v.setEllipsize(android.text.TextUtils.TruncateAt.END);
          v.setMinWidth(0);
          v.setPadding(m.dp(2), m.dp(8), m.dp(2), m.dp(8));
          if (k == 0)
            m.flex(head, v);
          else
            head.addView(v, m.dp(Diseno.anchoColumna(m.wide, k)), W);
        }
        col.addView(head);
      }
      GridView grid = new GridView(m.ui);
      grid.setTag(cols.get(i));
      m.grids.add(grid);
      if (!m.bin() && !m.virtual(cols.get(i)))
        m.drag.target(grid, cols.get(i), null);
      grid.setNumColumns(view == 2 ? Diseno.columnas(m.pane()) : 1);
      grid.setColumnWidth(m.dp(108));
      grid.setStretchMode(GridView.STRETCH_COLUMN_WIDTH);
      m.thumbs.observar(grid, rows);
      grid.setAdapter(new BaseAdapter() {
        public int getCount() {
          return rows.size();
        }
        public Object getItem(int n) {
          return rows.get(n);
        }
        public long getItemId(int n) {
          return n;
        }
        public View getView(int n, View old, ViewGroup parent) {
          return m.row(rows.get(n), view, child, grid, old, n, line);
        }
      });
      if (rows.isEmpty())
        col.addView(m.label("Sin elementos"));
      m.flex(col, grid);
      line.addView(col, view == 0 ? m.dp(m.widths.getOrDefault(cols.get(i), 242)) : F, F);
      if (view == 0) {
        File key = cols.get(i);
        LinearLayout grip = m.box(true);
        grip.setGravity(Gravity.CENTER);
        View rule = new View(m.ui);
        rule.setBackgroundColor(m.tema.line);
        grip.addView(rule, m.dp(1), F);
        grip.setOnTouchListener(new View.OnTouchListener() {
          float start;
          int width;
          public boolean onTouch(View v, MotionEvent e) {
            if (e.getActionMasked() == MotionEvent.ACTION_DOWN) {
              start = e.getRawX();
              width = col.getWidth();
              v.getParent().requestDisallowInterceptTouchEvent(true);
            } else if (e.getActionMasked() == MotionEvent.ACTION_MOVE) {
              int w = Reglas.ancho(Math.round(
                  (width + e.getRawX() - start) / m.getResources().getDisplayMetrics().density));
              m.widths.put(key, w);
              col.getLayoutParams().width = m.dp(w);
              col.requestLayout();
            }
            return true;
          }
        });
        line.addView(grip, m.dp(12), F);
        if (child == null)
          m.appear(col);
      }
      Integer saved = m.tabs.actual().scroll.get(cols.get(i));
      if (saved != null)
        grid.setSelection(saved);
      else
        for (int n = 0; n < rows.size(); n++)
          if (rows.get(n).file.equals(child) || rows.get(n).file.equals(m.last)) {
            grid.setSelection(n);
            break;
          }
    }
    if (view == 0 && m.focus != null && !m.bin())
      line.addView(m.preview = m.ops.preview(m.focus), m.dp(270), F);
    if (view == 0) {
      HorizontalScrollView h = (HorizontalScrollView) line.getParent();
      Integer x = m.tabs.actual().horizontal.get(m.dir);
      h.post(() -> {
        if (x == null)
          h.fullScroll(View.FOCUS_RIGHT);
        else
          h.scrollTo(x, 0);
      });
    }
    m.summary = Diseno.cantidad(m.visibleRows.size()) + " · " + m.bytes(free) + " disponibles";
    m.update();
  }
}
