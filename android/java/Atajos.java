package io.github.rustyfiles.android;
import static android.view.KeyEvent.*;

import android.view.*;
import android.widget.*;
import java.io.*;
import java.util.*;
class Atajos {
  Main m;
  int column = -1, anchor;
  boolean ctrl, shift;
  Atajos(Main m) {
    this.m = m;
  }
  boolean key(KeyEvent e) {
    if (e.getAction() != ACTION_DOWN || m.getCurrentFocus() instanceof EditText
        || m.content == null)
      return false;
    int k = e.getKeyCode();
    boolean real = m.local != null && !m.bin() && !m.inside();
    if (e.isCtrlPressed()) {
      switch (k) {
        case KEYCODE_C:
        case KEYCODE_X:
          if (real && !m.selected.isEmpty())
            m.ops.clipboard(k == KEYCODE_X);
          break;
        case KEYCODE_V:
          if (real && !m.virtual(m.dir) && !m.clip.isEmpty())
            m.ops.paste();
          break;
        case KEYCODE_A:
          m.clear();
          m.multi = true;
          for (Entrada a : m.visibleRows)
            if (!Reglas.bloqueado(a.file.getPath()))
              m.selected.add(a.file);
          m.update();
          break;
        case KEYCODE_Z:
          m.historyOps.run(e.isShiftPressed());
          break;
        case KEYCODE_F:
          if (m.find != null && m.find.isEnabled())
            m.find.performClick();
          break;
        case KEYCODE_T:
          m.tabs.add(m.dir);
          break;
        case KEYCODE_W:
          m.tabs.close();
          break;
        case KEYCODE_N:
          if (real && !m.virtual(m.dir))
            m.ops.folder();
          break;
        default:
          return false;
      }
      return true;
    }
    switch (k) {
      case KEYCODE_ESCAPE:
        m.enter(m.dir);
        break;
      case KEYCODE_F5:
        m.refresh();
        break;
      case KEYCODE_FORWARD_DEL:
      case KEYCODE_DEL:
        if (real && !m.selected.isEmpty())
          m.ops.batch("trash", m.selected, null);
        break;
      case KEYCODE_ENTER:
        if (real && !m.selected.isEmpty())
          m.ops.rename();
        break;
      case KEYCODE_SPACE:
        if (real && m.focus != null)
          m.quick.show(m.focus);
        break;
      case KEYCODE_DPAD_LEFT:
      case KEYCODE_DPAD_RIGHT:
      case KEYCODE_DPAD_UP:
      case KEYCODE_DPAD_DOWN:
        if (m.grids.isEmpty()) {
          if (m.gallery == null)
            return false;
          int step = k == KEYCODE_DPAD_LEFT || k == KEYCODE_DPAD_UP ? -1 : 1;
          m.gallery.setSelection(Math.max(
              0, Math.min(m.gallery.getCount() - 1, m.gallery.getSelectedItemPosition() + step)));
          break;
        }
        boolean side = k == KEYCODE_DPAD_LEFT || k == KEYCODE_DPAD_RIGHT;
        int d = k == KEYCODE_DPAD_UP || k == KEYCODE_DPAD_LEFT ? -1 : 1;
        if (column < 0 || column >= m.grids.size())
          column = m.grids.size() - 1;
        if (side && m.mode == 0 && m.wide && !m.bin() && !m.virtual(m.dir)) {
          if (d > 0 && column == m.grids.size() - 1 && m.focus != null && m.focus.folder) {
            m.go(m.focus.file);
            break;
          }
          column = Math.max(0, Math.min(m.grids.size() - 1, column + d));
        }
        GridView g = m.grids.get(column);
        if (g.getCount() == 0)
          break;
        int i = 0;
        while (i < g.getCount() && g.getItemAtPosition(i) != m.focus) i++;
        i = i == g.getCount()
            ? 0
            : Math.min(g.getCount() - 1,
                  Math.max(0, i + d * (side ? 1 : Math.max(1, g.getNumColumns()))));
        Entrada a = (Entrada) g.getItemAtPosition(i);
        if (Reglas.bloqueado(a.file.getPath()))
          break;
        m.clear();
        m.focus = a;
        m.selected.add(a.file);
        g.setSelection(i);
        g.requestRectangleOnScreen(new android.graphics.Rect(0, 0, g.getWidth(), g.getHeight()));
        m.update();
        break;
      default:
        return false;
    }
    return true;
  }
}
