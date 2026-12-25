package io.github.rustyfiles.android;
import android.app.*;
import android.content.*;
import android.view.*;
import android.widget.*;
import java.io.*;
import java.util.*;
class Arrastre {
  Main m;
  View source;
  Dialog menu;
  List<File> files;
  Runnable pending;
  View over;
  Arrastre(Main m) {
    this.m = m;
  }
  void touch(MotionEvent e) {
    if (e.getActionMasked() == 0 || e.getActionMasked() == 1 || e.getActionMasked() == 3)
      source = null;
    if (source != null && e.getActionMasked() == 2
        && Math.hypot(e.getRawX() - m.touchX, e.getRawY() - m.touchY) > m.dp(9)) {
      menu.dismiss();
      files = new ArrayList<>(m.selected);
      View v = source;
      source = null;
      v.startDragAndDrop(
          ClipData.newPlainText("Carpetas", "Archivos"), new View.DragShadowBuilder(v), this, 0);
    }
  }
  void scroll(View v, DragEvent event) {
    int[] origin = new int[2];
    v.getLocationOnScreen(origin);
    int x = origin[0] + (int) event.getX(), y = origin[1] + (int) event.getY(), edge = m.dp(35);
    for (View parent = v; parent != null;
        parent = parent.getParent() instanceof View ? (View) parent.getParent() : null) {
      parent.getLocationOnScreen(origin);
      if (parent instanceof GridView)
        ((GridView) parent)
            .scrollListBy(y - origin[1] < edge                  ? -18
                    : y - origin[1] > parent.getHeight() - edge ? 18
                                                                : 0);
      if (parent instanceof HorizontalScrollView)
        parent.scrollBy(x - origin[0] < edge               ? -18
                : x - origin[0] > parent.getWidth() - edge ? 18
                                                           : 0,
            0);
    }
  }
  void target(View v, File f, Runnable open) {
    v.setOnDragListener((view, e) -> {
      if (e.getLocalState() != this)
        return false;
      if (e.getAction() == DragEvent.ACTION_DRAG_LOCATION)
        scroll(v, e);
      // Consume the drag event so parent views do not accept a drop onto an invalid folder.
      if (m.virtual(f) || !Estado.destino(files, f))
        return true;
      boolean trash = f.equals(m.trash);

      switch (e.getAction()) {
        case DragEvent.ACTION_DRAG_ENTERED:
          long moves = files.stream().filter(a -> Estado.mover(a, f, m.home)).count();
          over = v;
          v.setAlpha(.55f);
          m.status.setText((trash                          ? "Enviar a "
                                   : moves == files.size() ? "Mover a "
                                   : moves == 0            ? "Copiar a "
                                                           : "Mover " + moves + " y copiar "
                                       + (files.size() - moves) + " a ")
              + m.name(f));
          if (open != null && !trash) {
            pending = () -> {
              if (over == v && v.isAttachedToWindow()) {
                over = null;
                open.run();
              }
            };
            v.postDelayed(pending, 850);
          }
          break;
        case DragEvent.ACTION_DRAG_LOCATION:
          break;
        case DragEvent.ACTION_DROP:
          m.ops.batch(trash ? "trash" : "drop", files, trash ? null : f);
        case DragEvent.ACTION_DRAG_EXITED:
        case DragEvent.ACTION_DRAG_ENDED:
          if (over == v) {
            over = null;
            if (pending != null)
              v.removeCallbacks(pending);
            m.update();
          }
          v.setAlpha(1);
          break;
      }
      return true;
    });
  }
}
