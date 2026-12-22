package io.github.rustyfiles.android;
import android.graphics.*;
import android.os.CancellationSignal;
import android.os.SystemClock;
import android.util.*;
import android.view.View;
import android.widget.*;
import java.io.*;
import java.util.*;
import java.util.concurrent.*;
class Miniaturas {
  final Cola<CancellationSignal, Bitmap> cola =
      new Cola<>(4, CancellationSignal::new, CancellationSignal::cancel);
  final Cola<CancellationSignal, String> conteos =
      new Cola<>(2, CancellationSignal::new, CancellationSignal::cancel);
  final ExecutorService escritor = Executors.newSingleThreadExecutor();
  final Main m;
  final Fuentes fuentes;
  final Disco disco;
  final LruCache<String, Bitmap> cache;
  final LruCache<String, Bitmap> grandes;
  static LruCache<String, Bitmap> memoria(int bytes) {
    return new LruCache<String, Bitmap>(bytes) {
      protected int sizeOf(String key, Bitmap b) {
        return b.getAllocationByteCount();
      }
    };
  }
  Miniaturas(Main m) {
    this.m = m;
    fuentes = new Fuentes(m);
    disco = new Disco(new File(m.getCacheDir(), "miniaturas"), 150L << 20);
    int mb =
        Math.min(64, m.getSystemService(android.app.ActivityManager.class).getMemoryClass() / 6);
    cache = memoria((mb * 2 / 3) << 20);
    grandes = memoria((mb - mb * 2 / 3) << 20);
    escritor.execute(disco::limpiar);
  }
  void trim(int level) {
    grandes.evictAll();
    if (level >= 40 || level == 15)
      cache.evictAll();
    else
      cache.trimToSize(cache.maxSize() / 2);
  }

  void guardar(File file, Bitmap b) {
    disco.dir.mkdirs();
    File temp = new File(disco.dir, "pendiente");
    try {
      try (FileOutputStream stream = new FileOutputStream(temp)) {
        if (!b.compress(Bitmap.CompressFormat.PNG, 100, stream))
          return;
      }
      if (temp.renameTo(file)) {
        disco.registrar(file);
      }
    } catch (IOException ignored) {
    } finally {
      temp.delete();
    }
  }
  String clave(Entrada a) {
    return "v2|" + m.wide + "|" + Disco.clave(a);
  }
  void pedir(Entrada a, Object owner, ImageView icon) {
    String key = clave(a);
    boolean wide = m.wide;
    long inicio = SystemClock.elapsedRealtime();
    Bitmap hit = cache.get(key);
    if (hit != null) {
      if (icon != null) {
        icon.setImageBitmap(hit);
        Fuentes.tiempo("memoria", inicio);
      }
      return;
    }
    cola.pedir(key, owner, icon == null,
        signal
        -> {
          Bitmap b = cache.get(key);
          if (b != null)
            return b;
          File f = disco.archivo(key);
          if (f.isFile()) {
            b = BitmapFactory.decodeFile(f.getPath());
            if (b != null) {
              f.setLastModified(System.currentTimeMillis());
              cache.put(key, b);
              Fuentes.tiempo("disco", inicio);
              return b;
            }
          }
          signal.throwIfCanceled();
          Bitmap nuevo = fuentes.obtener(this, a, wide, signal, inicio);
          cache.put(key, nuevo);
          if (!escritor.isShutdown()) {
            java.lang.ref.WeakReference<Bitmap> ref = new java.lang.ref.WeakReference<>(nuevo);
            escritor.execute(() -> {
              Bitmap pendiente = ref.get();
              if (pendiente != null)
                guardar(f, pendiente);
            });
          }
          return nuevo;
        },
        b -> {
          if (icon == null)
            return;
          m.runOnUiThread(() -> {
            if (icon.getTag() != a || !icon.isAttachedToWindow())
              return;
            if (b == null) {
              icon.setImageResource(android.R.drawable.ic_dialog_alert);
              icon.setContentDescription("Vista no disponible");
            } else {
              icon.setImageBitmap(b);
              icon.setAlpha(.45f);
              icon.animate().alpha(1).setDuration(100).start();
            }
          });
        });
  }
  boolean admite(Entrada a) {
    String mime = Lectura.tipo(a.file);
    return !a.folder
        && (a.type.equals("PDF") || a.type.equals("APK") || mime.startsWith("video/")
            || mime.startsWith("image/"));
  }
  class Gris extends android.graphics.drawable.ColorDrawable {
    final int width;
    Gris(Entrada a) {
      super(m.tema.placeholder);
      width = a.type.equals("APK") ? 200 : a.type.equals("PDF") ? 238 : m.wide ? 360 : 312;
    }
    public int getIntrinsicWidth() {
      return width;
    }
    public int getIntrinsicHeight() {
      return 200;
    }
  }
  final Set<GridView> rapidas = Collections.newSetFromMap(new WeakHashMap<>());
  void observar(GridView grid, List<Entrada> rows) {
    class Scroll implements AbsListView.OnScrollListener, Runnable {
      final Object avance = new Object();
      int estado, ultimo;
      long antes;
      boolean atras;
      public void onScrollStateChanged(AbsListView v, int s) {
        estado = s;
        if (s == 0) {
          grid.removeCallbacks(this);
          run();
        } else {
          if (s == 2)
            rapidas.add(grid);
          grid.removeCallbacks(this);
          cola.quitar(avance);
        }
      }
      public void onScroll(AbsListView v, int first, int count, int total) {
        if (count == 0)
          return;
        long now = SystemClock.uptimeMillis();
        if (first != ultimo) {
          atras = first < ultimo;
          if (estado == 0)
            cola.quitar(avance);
          if (estado != 0) {
            if (now - antes < 90 || Math.abs(first - ultimo) > grid.getNumColumns())
              rapidas.add(grid);
            else
              rapidas.remove(grid);
          }
          antes = now;
          ultimo = first;
        }
        grid.removeCallbacks(this);
        grid.postDelayed(this, 100);
      }
      public void run() {
        if (!grid.isAttachedToWindow())
          return;
        rapidas.remove(grid);
        int first = grid.getFirstVisiblePosition(), count = grid.getChildCount();
        for (int i = 0; i < count; i++) {
          Main.Cells c = (Main.Cells) grid.getChildAt(i).getTag();
          if (c.icon.getTag() instanceof Entrada && c.icon.getDrawable() instanceof Gris)
            pedir((Entrada) c.icon.getTag(), c.icon, c.icon);
        }
        if (estado != 0)
          return;
        for (int i = count - 1; i >= 0; i--) {
          int n = atras ? first - 1 - i : first + count + i;
          if (n >= 0 && n < rows.size() && admite(rows.get(n)))
            pedir(rows.get(n), avance, null);
        }
      }
    }
    Scroll scroll = new Scroll();
    grid.setOnScrollListener(scroll);
    grid.setRecyclerListener(v -> {
      Main.Cells celda = (Main.Cells) v.getTag();
      cola.quitar(celda.icon);
      conteos.quitar(celda.end);
    });
    grid.addOnAttachStateChangeListener(new View.OnAttachStateChangeListener() {
      public void onViewAttachedToWindow(View v) {
        grid.post(scroll);
      }
      public void onViewDetachedFromWindow(View v) {
        grid.removeCallbacks(scroll);
        cola.quitar(scroll.avance);
      }
    });
  }
  final View.OnAttachStateChangeListener ciclo = new View.OnAttachStateChangeListener() {
    public void onViewDetachedFromWindow(View v) {
      cola.quitar(v);
    }
    public void onViewAttachedToWindow(View v) {
      if (v.getTag() instanceof Entrada && v.getParent() != null) {
        Entrada a = (Entrada) v.getTag();
        if (admite(a) && ((ImageView) v).getDrawable() instanceof Gris
            && !rapidas.contains(v.getParent().getParent()))
          pedir(a, v, (ImageView) v);
      }
    }
  };
  final LruCache<String, String> counts = new LruCache<>(1024);
  void count(Main m, android.widget.TextView label, Entrada a, boolean hidden) {
    conteos.quitar(label);
    String key = a.file + "|" + a.time + "|" + hidden;
    String cached = counts.get(key);
    if (cached != null) {
      label.setText(cached);
      return;
    }
    conteos.pedir(key, label, false, signal -> {
      String[] children = a.file.list();
      String text =
          children == null ? "No disponible" : Diseno.cantidad(Diseno.contar(children, hidden));
      if (children != null)
        counts.put(key, text);
      return text;
    }, text -> m.runOnUiThread(() -> {
      if (label.getTag() == a)
        label.setText(text == null ? "No disponible" : text);
    }));
  }
  Bitmap media(Bitmap source, boolean video, boolean wide, long seconds) {
    int w = wide ? 360 : 312, h = 200;
    Bitmap result = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888);
    Canvas c = new Canvas(result);
    Paint p = new Paint(3);
    BitmapShader shader = new BitmapShader(source, Shader.TileMode.CLAMP, Shader.TileMode.CLAMP);
    float scale = Math.max((float) w / source.getWidth(), (float) h / source.getHeight());
    Matrix matrix = new Matrix();
    matrix.setScale(scale, scale);
    matrix.postTranslate((w - source.getWidth() * scale) / 2,
        (h - source.getHeight() * scale) * (source.getHeight() > source.getWidth() ? .3f : .5f));
    shader.setLocalMatrix(matrix);
    p.setAlpha(255);
    p.setShader(shader);
    c.drawRoundRect(0, 0, w, h, 22, 22, p);
    p.setShader(null);
    p.setStyle(Paint.Style.STROKE);
    p.setStrokeWidth(2f);
    p.setColor(0x28101828);
    c.drawRoundRect(1, 1, w - 1, h - 1, 21, 21, p);
    p.setStyle(Paint.Style.FILL);
    if (video) {
      p.setShader(null);
      if (seconds > 0) {
        p.setColor(0xbb000000);
        c.drawRoundRect(w - 108, h - 43, w - 6, h - 6, 9, 9, p);
        p.setColor(Color.WHITE);
        p.setTextSize(26);
        p.setTextAlign(Paint.Align.RIGHT);
        c.drawText(
            String.format(Locale.ROOT, "%d:%02d", seconds / 60, seconds % 60), w - 14, h - 15, p);
      }
      c.translate(w / 2, h / 2);
      p.setColor(0xbb000000);
      c.drawCircle(0, 0, 40, p);
      p.setColor(Color.WHITE);
      Path play = new Path();
      play.moveTo(-10, -17);
      play.lineTo(17, 0);
      play.lineTo(-10, 17);
      play.close();
      c.drawPath(play, p);
    }
    return result;
  }
  Bitmap page(Entrada a) throws Exception {
    try (android.os.ParcelFileDescriptor fd = android.os.ParcelFileDescriptor.open(
             a.file, android.os.ParcelFileDescriptor.MODE_READ_ONLY);
        android.graphics.pdf.PdfRenderer pdf = new android.graphics.pdf.PdfRenderer(fd);
        android.graphics.pdf.PdfRenderer.Page page = pdf.openPage(0)) {
      Bitmap b = Bitmap.createBitmap(250, 210, Bitmap.Config.ARGB_8888);
      Canvas c = new Canvas(b);
      Paint p = new Paint(3);
      for (int i = 3; i > 0; i--) {
        p.setColor(0x0c112840);
        c.drawRoundRect(4 - i, 6, 246 + i, 206 + i, 16, 16, p);
      }
      p.setColor(0xffc5cbd4);
      c.drawRoundRect(4, 4, 246, 206, 16, 16, p);
      p.setColor(Color.WHITE);
      c.drawRoundRect(6, 6, 244, 204, 14, 14, p);
      Matrix scale = new Matrix();
      scale.setRectToRect(new RectF(0, 0, page.getWidth(), page.getHeight()),
          new RectF(12, 12, 238, 198), Matrix.ScaleToFit.CENTER);
      page.render(b, new Rect(12, 12, 238, 198), scale,
          android.graphics.pdf.PdfRenderer.Page.RENDER_MODE_FOR_DISPLAY);
      Path fold = new Path();
      fold.moveTo(204, 0);
      fold.lineTo(250, 46);
      fold.lineTo(250, 0);
      fold.close();
      p.setXfermode(new PorterDuffXfermode(PorterDuff.Mode.CLEAR));
      c.drawPath(fold, p);
      p.setXfermode(null);
      fold.reset();
      fold.moveTo(204, 4);
      fold.lineTo(204, 46);
      fold.lineTo(246, 46);
      fold.close();
      p.setColor(0xffdfe4eb);
      c.drawPath(fold, p);
      p.setStyle(Paint.Style.STROKE);
      p.setStrokeWidth(2f);
      p.setColor(0xffc5cbd4);
      c.drawPath(fold, p);
      p.setStyle(Paint.Style.FILL);
      p.setColor(0xffed1919);
      c.drawRoundRect(169, 158, 238, 198, 9, 9, p);
      p.setColor(Color.WHITE);
      p.setTextSize(27);
      p.setTypeface(Typeface.DEFAULT_BOLD);
      c.drawText("PDF", 176, 188, p);
      return b;
    }
  }
  void shutdown() {
    conteos.cerrar();
    cola.cerrar();
    escritor.shutdown();
  }
  void bind(Main m, ImageView icon, Entrada a) {
    bind(m, icon, a, null);
  }
  void bind(Main m, ImageView icon, Entrada a, GridView grid) {
    cola.quitar(icon);
    icon.animate().cancel();
    icon.setAlpha(1f);
    icon.removeOnAttachStateChangeListener(ciclo);
    icon.setTag(a);
    icon.setContentDescription(null);
    String kind = a.folder ? "Carpeta" : Reglas.tipo(a.type);
    int color = new int[] {0xffc44d55, 0xff367ac0, 0xff14866c, 0xff9750b8,
        0xffbc661d}[Math.floorMod(kind.hashCode(), 5)];
    if (a.folder) {
      icon.setImageDrawable(new Carpeta(a.name, m.wide));
      return;
    }
    if (admite(a)) {
      icon.addOnAttachStateChangeListener(ciclo);
      icon.setImageDrawable(new Gris(a));
      if (!rapidas.contains(grid)) {
        if (grid == null || icon.isAttachedToWindow())
          pedir(a, icon, icon);
        else
          icon.post(() -> {
            if (icon.getTag() == a && icon.isAttachedToWindow() && !rapidas.contains(grid)
                && icon.getDrawable() instanceof Gris)
              pedir(a, icon, icon);
          });
      }
      return;
    }
    String code = "icon:" + kind;
    Bitmap tile = cache.get(code);
    if (tile == null) {
      tile = Bitmap.createBitmap(120, 120, Bitmap.Config.ARGB_8888);
      Canvas c = new Canvas(tile);
      Paint p = new Paint(3);
      p.setColor(color);
      c.drawRoundRect(11, 4, 109, 116, 14, 14, p);
      p.setColor(Color.WHITE);
      p.setTextAlign(Paint.Align.CENTER);
      p.setTypeface(Typeface.DEFAULT_BOLD);
      p.setTextSize(35);
      c.drawText(kind, 60, 85, p);
      c.drawRoundRect(30, 24, 90, 31, 3, 3, p);
      cache.put(code, tile);
    }
    icon.setImageBitmap(tile);
  }
}