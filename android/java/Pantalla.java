package io.github.rustyfiles.android;
import android.graphics.Bitmap;
import android.os.*;
import android.view.View;
import android.widget.ImageView;
import java.util.List;

class Pantalla implements View.OnAttachStateChangeListener {
  final Main m;
  final Miniaturas mini;
  final Cola<CancellationSignal, Bitmap> cola =
      new Cola<>(2, CancellationSignal::new, CancellationSignal::cancel);
  Pantalla(Main m) {
    this.m = m;
    mini = m.thumbs;
  }
  void mostrar(ImageView v, List<Entrada> rows, int i) {
    Entrada a = rows.get(i);
    mini.bind(m, v, a);
    v.addOnAttachStateChangeListener(this);
    cargar(v, a, false, false);
    adelantar(v, rows, i);
  }
  void adelantar(ImageView v, List<Entrada> rows, int i) {
    Entrada a = rows.get(i);
    for (int paso : new int[] {-1, 1}) {
      Entrada vecino = rows.get(Math.floorMod(i + paso, rows.size()));
      if (vecino == a || vecino.folder || Reglas.bloqueado(vecino.file.getPath()))
        continue;
      String tipo = Lectura.tipo(vecino.file);
      if (tipo.startsWith("image/"))
        cargar(v, vecino, true, false);
      else if (tipo.startsWith("video/"))
        mini.pedir(vecino, v, null);
    }
  }
  void cargar(ImageView v, Entrada a, boolean previa, boolean zoom) {
    android.util.DisplayMetrics d = m.getResources().getDisplayMetrics();
    int w = d.widthPixels, h = d.heightPixels;
    String key = Disco.clave(a) + "|" + w + "x" + h + "|" + zoom;
    Bitmap hit = mini.grandes.get(key);
    if (hit != null) {
      if (!previa)
        poner(v, hit);
      return;
    }
    long inicio = SystemClock.elapsedRealtime();
    cola.pedir(key, v, previa,
        signal
        -> {
          Bitmap b = mini.grandes.get(key);
          if (b == null) {
            int factor = zoom ? 2 : 1;
            b = Fuentes.imagen(a, Math.min(4096, w * factor), Math.min(4096, h * factor), signal);
            if (!zoom)
              mini.grandes.put(key, b);
            Fuentes.tiempo(zoom ? "zoom" : "pantalla", inicio);
          }
          return b;
        },
        b -> {
          if (!previa)
            m.runOnUiThread(() -> {
              if (!v.isAttachedToWindow() || v.getTag() != a && !(zoom && v.getTag() == null))
                return;
              poner(v, b);
            });
        });
  }
  void poner(ImageView v, Bitmap b) {
    v.setTag(null);
    v.animate().cancel();
    v.setAlpha(1f);
    if (b == null) {
      v.setImageResource(android.R.drawable.ic_dialog_alert);
      v.setContentDescription("Imagen no disponible");
    } else
      v.setImageBitmap(b);
  }
  public void onViewAttachedToWindow(View v) {}
  public void onViewDetachedFromWindow(View v) {
    cola.quitar(v);
    mini.cola.quitar(v);
  }
}
