package io.github.rustyfiles.android;
import android.app.*;
import android.graphics.*;
import android.graphics.pdf.*;
import android.os.*;
import android.view.*;
import android.widget.*;
import java.io.*;
import java.util.*;
import org.json.*;
class Rapida {
  Main m;
  Dialog dialog;
  LinearLayout body;
  List<Entrada> rows;
  int index, version, page, pageCount;
  VideoView player;
  Controles controles;
  Bitmap bitmap;
  ImageView image;
  TextView pageLabel, prevPage, nextPage;
  float downX, downY, scale = 1;
  boolean pinch;
  Rapida(Main m) {
    this.m = m;
  }
  void release() {
    version++;
    if (player != null) {
      controles.cerrar();
      controles = null;
      player.stopPlayback();
      player = null;
    }
    if (image != null) {
      image.setImageDrawable(null);
      image = null;
    }
    if (bitmap != null) {
      bitmap.recycle();
      bitmap = null;
    }
    pageLabel = null;
    prevPage = null;
    nextPage = null;
    pageCount = 0;
  }
  void close() {
    if (dialog != null) {
      release();
      dialog.dismiss();
      dialog = null;
    }
  }
  void show(Entrada a) {
    close();
    rows = new ArrayList<>();
    for (Entrada item : m.visibleRows)
      if (!Reglas.bloqueado(item.file.getPath()))
        rows.add(item);
    index = rows.indexOf(a);
    if (index < 0) {
      rows = Collections.singletonList(a);
      index = 0;
    }
    dialog = new Dialog(m.ui) {
      public boolean dispatchTouchEvent(MotionEvent e) {
        if (e.getActionMasked() == 0) {
          downX = e.getRawX();
          downY = e.getRawY();
          pinch = false;
        }
        if (e.getPointerCount() > 1)
          pinch = true;
        float dx = e.getRawX() - downX;
        if (e.getActionMasked() == 1 && (controles == null || !controles.buscando())
            && !pinch && scale <= 1
            && Math.abs(dx) > Math.max(m.dp(90), Math.abs(e.getRawY() - downY) * 2)) {
          next(dx < 0 ? 1 : -1);
          return true;
        }
        return super.dispatchTouchEvent(e);
      }
    };
    dialog.requestWindowFeature(Window.FEATURE_NO_TITLE);
    body = m.box(false);
    body.setBackground(m.bordered(m.tema.surface, m.tema.line, 14));
    body.setElevation(m.dp(10));
    body.setClipToOutline(true);
    FrameLayout wrap = new FrameLayout(m.ui);
    int pad = m.dp(8);
    wrap.setPadding(pad, pad, pad, pad);
    wrap.setClipToPadding(false);
    wrap.setClipChildren(false);
    wrap.addView(body, Marco.F, Marco.F);
    dialog.setContentView(wrap);
    dialog.getWindow().setBackgroundDrawable(
        new android.graphics.drawable.ColorDrawable(Color.TRANSPARENT));
    dialog.getWindow().setDimAmount(m.dark ? .40f : .20f);
    m.barrasDialogo(dialog.getWindow());
    dialog.setOnDismissListener(d -> {
      if (dialog == d) {
        release();
        dialog = null;
      }
    });
    dialog.setOnKeyListener((d, k, e) -> {
      if (e.getAction() != 0)
        return false;
      if (k == 111) {
        close();
        return true;
      }
      if (k == 21 || k == 22) {
        if (controles != null && controles.buscando())
          return false;
        next(k == 21 ? -1 : 1);
        return true;
      }
      return false;
    });
    dialog.show();
    m.barrasDialogo(dialog.getWindow());
    dialog.getWindow().setLayout(
        -1, (int) (m.getResources().getDisplayMetrics().heightPixels * .86));
    render();
  }
  void next(int step) {
    index = Math.floorMod(index + step, rows.size());
    render();
  }
  void render() {
    release();
    body.removeAllViews();
    scale = 1;
    page = 0;
    Entrada a = rows.get(index);
    LinearLayout head = m.box(true);
    TextView nombre = m.title(a.name);
    nombre.setSingleLine();
    nombre.setEllipsize(android.text.TextUtils.TruncateAt.MIDDLE);
    m.flex(head, nombre);
    TextView cerrar = m.button("Cerrar", this::close);
    cerrar.setSingleLine();
    head.addView(cerrar);
    body.addView(head, Marco.F, Marco.W);
    LinearLayout bar = m.box(true);
    String mime = Lectura.tipo(a.file);
    if (a.folder)
      m.flex(body, m.label(a.type + " · " + a.date));
    else if (mime.startsWith("video/") || mime.startsWith("audio/")) {
      player = new VideoView(m.ui);
      FrameLayout frame = new FrameLayout(m.ui);
      frame.addView(player, new FrameLayout.LayoutParams(-1, -1, 17));
      m.flex(body, frame);
      Controles controls = controles = new Controles(m, body, player);
      VideoView actual = player;
      long inicio = SystemClock.elapsedRealtime();
      ImageView cartel = new ImageView(m.ui);
      ProgressBar espera = new ProgressBar(m.ui);
      espera.setIndeterminateTintList(android.content.res.ColorStateList.valueOf(m.blue));
      if (mime.startsWith("video/")) {
        frame.addView(cartel, -1, -1);
        m.thumbs.bind(m, cartel, a);
        ImageView vecinos = new ImageView(m.ui);
        frame.addView(vecinos, 0, 0);
        vecinos.addOnAttachStateChangeListener(m.pantalla);
        m.pantalla.adelantar(vecinos, rows, index);
        frame.addView(espera, new FrameLayout.LayoutParams(m.dp(40), m.dp(40), Gravity.CENTER));
        espera.setVisibility(View.GONE);
        frame.postDelayed(() -> {
          if (player == actual && cartel.getParent() != null)
            espera.setVisibility(View.VISIBLE);
        }, 300);
        player.setOnInfoListener((v, what, extra) -> {
          if (what == android.media.MediaPlayer.MEDIA_INFO_VIDEO_RENDERING_START) {
            frame.removeView(cartel);
            frame.removeView(espera);
            Fuentes.tiempo("primer cuadro", inicio);
          }
          return false;
        });
      }
      player.setVideoPath(a.file.getPath());
      player.setOnErrorListener((v, w, x) -> {
        controls.cerrar();
        frame.removeView(cartel);
        frame.removeView(espera);
        frame.addView(m.label("No se puede reproducir"));
        return true;
      });
      player.start();
    } else if (mime.startsWith("image/") || a.type.equals("PDF")) {
      image = new ImageView(m.ui);
      m.flex(body, image);
      ScaleGestureDetector detector =
          new ScaleGestureDetector(m.ui, new ScaleGestureDetector.SimpleOnScaleGestureListener() {
            boolean ampliada;
            public boolean onScale(ScaleGestureDetector d) {
              scale = Math.max(1, Math.min(8, scale * d.getScaleFactor()));
              if (!ampliada && scale > 1.05f && !a.type.equals("PDF")) {
                ampliada = true;
                m.pantalla.cargar(image, a, false, true);
              }
              image.setScaleX(scale);
              image.setScaleY(scale);
              if (scale == 1) {
                image.setTranslationX(0);
                image.setTranslationY(0);
              }
              return true;
            }
          });
      image.setOnTouchListener(new View.OnTouchListener() {
        float x, y;
        public boolean onTouch(View v, MotionEvent e) {
          detector.onTouchEvent(e);
          if (e.getActionMasked() == 2 && scale > 1 && e.getPointerCount() == 1) {
            v.setTranslationX(v.getTranslationX() + e.getRawX() - x);
            v.setTranslationY(v.getTranslationY() + e.getRawY() - y);
          }
          x = e.getRawX();
          y = e.getRawY();
          return true;
        }
      });
      if (a.type.equals("PDF")) {
        LinearLayout pages = m.box(true);
        pages.setGravity(Gravity.CENTER_VERTICAL);
        prevPage = m.button("Página anterior", () -> {
          if (page > 0)
            load(a, page - 1);
        });
        prevPage.setSingleLine();
        prevPage.setPadding(m.dp(8), m.dp(8), m.dp(8), m.dp(8));
        prevPage.setEnabled(false);
        prevPage.setAlpha(.34f);
        pageLabel = m.label("…");
        pageLabel.setSingleLine();
        pageLabel.setGravity(Gravity.CENTER);
        pageLabel.setTextColor(m.tema.sub);
        pageLabel.setPadding(m.dp(6), m.dp(8), m.dp(6), m.dp(8));
        nextPage = m.button("Página siguiente", () -> {
          if (page + 1 < pageCount)
            load(a, page + 1);
        });
        nextPage.setSingleLine();
        nextPage.setPadding(m.dp(8), m.dp(8), m.dp(8), m.dp(8));
        nextPage.setEnabled(false);
        nextPage.setAlpha(.34f);
        pages.addView(prevPage);
        pages.addView(pageLabel, new LinearLayout.LayoutParams(Marco.W, Marco.W, 1));
        pages.addView(nextPage);
        HorizontalScrollView pageStrip = m.strip(pages);
        pageStrip.setFillViewport(true);
        body.addView(pageStrip, Marco.F, Marco.W);
        m.rule(body);
        load(a, 0);
      } else
        m.pantalla.mostrar(image, rows, index);
    } else if (Reglas.comprimido(a.name)) {
      TextView t = m.label("Leyendo…");
      m.flex(body, m.scroll(t));
      int id = version;
      m.previewPool.execute(() -> {
        try {
          JSONArray list = (JSONArray) Motor.call("list", a.file, "", "");
          StringBuilder s = new StringBuilder();
          for (int i = 0; i < list.length(); i++) s.append(list.getString(i)).append("\n");
          m.runOnUiThread(() -> {
            if (id == version)
              t.setText(s);
          });
        } catch (Exception e) {
          m.runOnUiThread(() -> t.setText("Contenido no disponible"));
        }
      });
    } else
      m.flex(body, m.ops.preview(a));
    bar.setGravity(Gravity.CENTER);
    bar.addView(m.button("Anterior", () -> next(-1)));
    bar.addView(m.button("Siguiente", () -> next(1)));
    if (!a.folder) {
      bar.addView(m.button("Abrir", () -> m.ops.open(a, false)));
      bar.addView(m.button("Compartir", () -> m.ops.open(a, true)));
    }
    HorizontalScrollView nav = m.strip(bar);
    nav.setFillViewport(true);
    body.addView(nav, Marco.F, Marco.W);
  }
  void load(Entrada a, int n) {
    int id = ++version;
    m.previewPool.execute(() -> {
      try {
        Bitmap b;
        int count;
        try (ParcelFileDescriptor fd =
                 ParcelFileDescriptor.open(a.file, ParcelFileDescriptor.MODE_READ_ONLY);
            PdfRenderer pdf = new PdfRenderer(fd)) {
          count = pdf.getPageCount();
          if (n < 0 || n >= count)
            throw new IOException();
          try (PdfRenderer.Page p = pdf.openPage(n)) {
            float k = 2048f / Math.max(p.getWidth(), p.getHeight());
            b = Bitmap.createBitmap(
                (int) (p.getWidth() * k), (int) (p.getHeight() * k), Bitmap.Config.ARGB_8888);
            b.eraseColor(Color.WHITE);
            p.render(b, null, null, 1);
            Canvas border = new Canvas(b);
            Paint bp = new Paint(Paint.ANTI_ALIAS_FLAG);
            bp.setStyle(Paint.Style.STROKE);
            bp.setStrokeWidth(2f);
            bp.setColor(0x28101828);
            border.drawRect(1, 1, b.getWidth() - 1, b.getHeight() - 1, bp);
          }
        }
        m.runOnUiThread(() -> {
          if (id != version) {
            b.recycle();
            return;
          }
          image.setImageBitmap(b);
          if (bitmap != null)
            bitmap.recycle();
          bitmap = b;
          page = n;
          pageCount = count;
          if (pageLabel != null && count > 0)
            pageLabel.setText((n + 1) + " / " + count);
          if (prevPage != null) {
            boolean hasPrev = n > 0;
            prevPage.setEnabled(hasPrev);
            prevPage.setAlpha(hasPrev ? 1f : .34f);
          }
          if (nextPage != null) {
            boolean hasNext = n + 1 < count;
            nextPage.setEnabled(hasNext);
            nextPage.setAlpha(hasNext ? 1f : .34f);
          }
        });
      } catch (Exception e) {
        m.runOnUiThread(() -> {
          if (id == version)
            m.msg("Página o imagen no disponible");
        });
      }
    });
  }
}
