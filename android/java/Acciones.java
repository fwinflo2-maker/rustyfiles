package io.github.rustyfiles.android;
import static io.github.rustyfiles.android.Marco.*;

import android.app.*;
import android.content.*;
import android.graphics.*;
import android.net.Uri;
import android.view.*;
import android.widget.*;
import java.io.*;
import java.nio.file.Files;
import java.util.*;
import java.util.concurrent.*;
import org.json.JSONArray;

class Acciones {
  final Main m;
  Acciones(Main main) {
    m = main;
  }
  void menu(Entrada a) {
    Marco.Sheet s = m.new Sheet(a == null ? m.name(m.dir) : a.name);
    m.drag.menu = s.dialog;
    if (!m.wide && !m.back.isEmpty())
      s.item("Atrás", () -> m.history(true));
    if (!m.wide && !m.forward.isEmpty())
      s.item("Adelante", () -> m.history(false));
    if (!m.inside()) {
      if (m.wide && !m.virtual(m.dir))
        s.item("Columnas", () -> {
          m.mode = 0;
          m.refresh();
        });
      s.item("Galería", () -> {
        m.mode = 3;
        m.refresh();
      });
      s.item("Agrupar…", () -> {
        Marco.Sheet groups = m.new Sheet("Agrupar");
        for (int i = 0; i < 4; i++) {
          int g = i;
          groups.item((g == m.group ? "✓ " : "")
                  + new String[] {"Sin agrupar", "Tipo", "Fecha", "Tamaño"}[g],
              () -> {
                m.group = g;
                m.expanded.clear();
                if (m.mode == 0 || m.mode == 3)
                  m.mode = 2;
                m.refresh();
              });
        }
        groups.open();
      });
    }
    s.item("Nueva pestaña", () -> m.tabs.add(m.dir));
    if (m.tabs.list.size() > 1)
      s.item("Cerrar pestaña", m.tabs::close);
    if (!m.historyOps.undo.isEmpty())
      s.item("Deshacer", () -> m.historyOps.run(false));
    if (!m.historyOps.redo.isEmpty())
      s.item("Rehacer", () -> m.historyOps.run(true));
    if (m.local == null) {
      s.popup();
      return;
    }
    s.item(m.multi ? "Terminar selección" : "Seleccionar varios", () -> {
      if (m.multi)
        m.clear();
      else
        m.multi = true;
      m.refresh();
    });
    s.separator();
    if (m.inside()) {
      if (!m.selected.isEmpty())
        s.item("Extraer selección", () -> Comprimido.extract(m));
      if (a != null && a.folder)
        s.item("Abrir en pestaña nueva", () -> m.tabs.add(a.file));
      s.item("Apariencia…", this::appearance);
      s.popup();
      return;
    }
    if (m.bin()) {
      if (!m.selected.isEmpty()) {
        s.item("Restaurar", () -> batch("restore", m.selected, null));
        s.item("Eliminar definitivamente…", () -> confirm(new ArrayList<>(m.selected)));
      }
      s.item("Vaciar Papelera…", () -> confirm(null));
    } else {
      if (!m.selected.isEmpty()) {
        s.item("Etiquetas…", m.tags::edit);
        if (m.selected.size() > 1) {
          s.item("Renombrar varios…", this::rename);
          s.item("Compartir…", this::share);
        }
        s.item("Copiar", () -> clipboard(false));
        s.item("Cortar", () -> clipboard(true));
        s.item("Duplicar", () -> batch("duplicate", m.selected, null));
        s.item("Enviar a la Papelera", () -> batch("trash", m.selected, null));
      }
      if (a != null && m.selected.size() == 1) {
        s.separator();
        s.item("Renombrar…",
            ()
                -> m.input("Renombrar", a.name,
                    n -> one("move", a.file, new File(a.file.getParentFile(), n))));
        if (a.folder)
          s.item("Abrir en pestaña nueva", () -> m.tabs.add(a.file));
        if (!a.folder) {
          s.item("Vista rápida", () -> m.quick.show(a));
          s.item("Abrir con…", () -> open(a, false));
          s.item("Compartir…", () -> open(a, true));
          if (Reglas.comprimido(a.name)) {
            s.item("Explorar contenido", () -> m.go(a.file));
            s.item("Extraer en carpeta",
                ()
                    -> one(
                        "extract", a.file, new File(a.file.getParentFile(), a.name + " extraído")));
          }
        }
        for (String ext : new String[] {"zip", "7z"})
          s.item("Comprimir en " + ext.toUpperCase(Locale.ROOT),
              () -> one(ext, a.file, new File(a.file.getParentFile(), a.name + "." + ext)));
        s.item("Información", () -> info(a));
      }
      s.separator();
      if (!m.virtual(m.dir)) {
        if (!m.clip.isEmpty())
          s.item("Pegar aquí", this::paste);
        s.item("Nueva carpeta…",
            ()
                -> m.input("Nueva carpeta", "Carpeta sin título",
                    n -> one("mkdir", m.dir, new File(m.dir, n))));
        String key = m.dir.getPath();
        boolean exists = m.prefs.contains(key);
        s.item(exists ? "Quitar de Favoritos" : "Añadir a Favoritos", () -> {
          SharedPreferences.Editor ed = m.prefs.edit();
          if (exists)
            ed.remove(key);
          else
            ed.putBoolean(key, true);
          ed.apply();
          m.refresh();
        });
      }
    }
    if (!m.bin())
      s.item(m.hidden ? "Ocultar archivos ocultos" : "Mostrar archivos ocultos", () -> {
        m.hidden = !m.hidden;
        m.refresh();
      });
    s.item("Apariencia…", this::appearance);
    s.item("Acerca de", m::about);
    s.popup();
  }
  void appearance() {
    Marco.Sheet s = m.new Sheet("Apariencia");
    for (String modo : new String[] {Tema.CLARO, Tema.OSCURO, Tema.AUTO}) {
      s.item((modo.equals(m.modoTema) ? "✓ " : "") + Tema.etiqueta(modo), () -> {
        m.guardarTema(modo);
        m.refresh();
      });
    }
    s.open();
  }
  void clipboard(boolean move) {
    m.clip = new ArrayList<>(m.selected);
    m.cut = move;
    m.clear();
    m.refresh();
    m.msg("Elige el destino y pulsa Pegar");
  }
  void paste() {
    batch(m.cut ? "move" : "copy", m.clip, m.dir);
  }
  void one(String op, File src, File dst) {
    batch(op, Collections.singleton(src), dst);
  }
  void open(Entrada a, boolean share) {
    Uri uri = Lectura.uri(a.file);
    String type = Lectura.tipo(a.file);
    Intent i = new Intent(share ? Intent.ACTION_SEND : Intent.ACTION_VIEW);
    if (share) {
      i.setType(type);
      i.putExtra(Intent.EXTRA_STREAM, uri);
      i.setClipData(ClipData.newRawUri(a.name, uri));
    } else
      i.setDataAndType(uri, type);
    i.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
    try {
      m.startActivity(Intent.createChooser(i, share ? "Compartir" : "Abrir con"));
    } catch (Exception e) {
      m.msg("No hay una aplicación compatible");
    }
  }
  View preview(Entrada a) {
    LinearLayout l = m.box(false);
    ImageView image = new ImageView(m.ui);
    image.setAdjustViewBounds(true);
    image.setMaxHeight(m.dp(230));
    l.addView(image, F, W);
    l.addView(m.title(a.name));
    l.addView(m.label(a.type + " · " + m.bytes(a.size) + " · " + a.date));
    TextView text = m.label("");
    l.addView(text);
    m.previewPool.execute(() -> {
      try {
        if (Lectura.tipo(a.file).startsWith("image/")) {
          BitmapFactory.Options o = new BitmapFactory.Options();
          o.inJustDecodeBounds = true;
          BitmapFactory.decodeFile(a.file.getPath(), o);
          o.inJustDecodeBounds = false;
          o.inSampleSize = 1;
          while (Math.max(o.outWidth, o.outHeight) / o.inSampleSize > 1200) o.inSampleSize *= 2;
          Bitmap bitmap = BitmapFactory.decodeFile(a.file.getPath(), o);
          m.runOnUiThread(() -> image.setImageBitmap(bitmap));
        } else if (!a.folder)
          try (InputStream in = new FileInputStream(a.file)) {
            byte[] b = new byte[32768];
            int n = in.read(b);
            String t = n < 0 ? "" : new String(b, 0, n, "UTF-8");
            m.runOnUiThread(
                ()
                    -> text.setText(
                        t.contains("\0") || t.contains("�") ? "Sin vista previa de texto" : t));
          }
      } catch (Exception e) {
        m.runOnUiThread(() -> text.setText("Vista previa no disponible"));
      }
    });
    return m.scroll(l);
  }
  interface Task {
    Runnable execute() throws Exception;
  }
  volatile boolean canceled;
  String all = "";
  void job(String name, Task task) {
    if (!Trabajo.estado.iniciar()) {
      m.msg("Ya hay una operación en curso");
      return;
    }

    canceled = false;
    all = "";
    Motor.control(0);
    android.os.Handler handler = new android.os.Handler(m.getMainLooper());
    Runnable tick = new Runnable() {
      public void run() {
        if (Trabajo.estado.solicitar()) {
          try {
            m.startForegroundService(new Intent(m, Trabajo.class));
          } catch (IllegalStateException | SecurityException e) {
            m.msg("No se pudo iniciar el servicio");
          }
        }
        long n = Motor.control(2);
        m.progress.setText(canceled ? "Cancelando…" : name + " · " + m.bytes(n) + " · Cancelar");
        m.progress.setVisibility(View.VISIBLE);
        handler.postDelayed(this, 300);
      }
    };
    handler.postDelayed(tick, Reglas.DEMORA);
    Runnable end = () -> {
      handler.removeCallbacks(tick);
      Trabajo.terminar();
      Motor.control(0);
      m.progress.setVisibility(View.GONE);
    };
    m.operations.execute(() -> {
      try {
        Runnable finish = task.execute();
        m.runOnUiThread(() -> {
          end.run();
          if (!m.isDestroyed())
            finish.run();
        });
      } catch (Exception e) {
        m.runOnUiThread(() -> {
          end.run();
          if (m.isDestroyed())
            return;
          m.enter(m.dir);
          Marco.Sheet error =
              m.new Sheet(canceled ? "Operación cancelada" : "No se pudo completar");
          error.body.addView(m.label(String.valueOf(e.getMessage())));
          error.action("Cerrar", () -> {});
          error.open();
        });
      }
    });
  }
  String resolve(File f) throws Exception {
    if (!all.isEmpty())
      return all;
    BlockingQueue<String> answer = new ArrayBlockingQueue<>(1);
    m.runOnUiThread(() -> {
      Marco.Sheet s = m.new Sheet("Ya existe " + f.getName());
      s.body.addView(m.label(f.getPath()
          + "\nReemplazar sustituye todo el contenido del destino. No se puede deshacer."));
      CheckBox apply = new CheckBox(m.ui);
      apply.setText("Aplicar a todos");
      apply.setContentDescription("Aplicar a todos");
      apply.setTextColor(m.ink);
      m.estiloCheck(apply, m.blue);
      s.body.addView(apply);
      String[] labels = {"Reemplazar", "Conservar ambos", "Omitir"};
      int i = 0;
      for (String key : new String[] {"replace", "both", "skip"})
        s.action(labels[i++], () -> {
          if (apply.isChecked())
            all = key;
          answer.offer(key);
        });
      s.dialog.setOnCancelListener(d -> {
        canceled = true;
        answer.offer("skip");
      });
      s.open();
    });
    while (!m.isDestroyed()) {
      String a = answer.poll(1, TimeUnit.SECONDS);
      if (a != null)
        return a;
    }
    throw new IOException("Ventana cerrada");
  }
  void batch(String action, Collection<File> files, File destination) {
    List<File> items = new ArrayList<>(files);
    boolean paste = files == m.clip || action.equals("drop");
    job("Procesando " + items.size() + " elementos", () -> {
      if (paste
          && (!destination.isDirectory() || !destination.equals(destination.getCanonicalFile())))
        throw new IOException("Destino no disponible");
      List<File> completed = new ArrayList<>();
      Map<String, Map<File, File>> changes = new LinkedHashMap<>();
      for (File src : items) {
        if (canceled)
          throw new IOException("Se conservan las operaciones terminadas.");
        String kind = action.equals("drop")
            ? (Estado.mover(src, destination, m.home) ? "move" : "copy")
            : action;
        String op = kind, policy = "";
        File dst = destination;
        if (paste)
          dst = new File(destination, src.getName());
        if (action.equals("duplicate")) {
          dst = src;
          op = "copy";
          policy = "both";
        }
        if (action.equals("trash")) {
          dst = Papelera.preparar(Papelera.raiz(m.volumes(), src), src);
          op = "move";
        }
        if (action.equals("restore")) {
          dst = Papelera.original(src);
          op = "move";
        }
        try {
          if (Reglas.bloqueado(src.getPath()) || Reglas.bloqueado(dst.getPath()))
            throw new IOException("Android restringe esta ubicación");
          Object r = Motor.call(op, src, dst.getPath(), policy);
          if ("conflict".equals(r)) {
            policy = resolve(dst);
            if (canceled)
              throw new IOException("Se conservan los cambios anteriores.");
            if (policy.equals("skip"))
              continue;
            r = Motor.call(op, src, dst.getPath(), policy);
          }
          File actual = new File(r.toString());
          if (policy.equals("replace")) {
            m.tags.remove(actual);
            for (Map<File, File> group : changes.values()) group.values().remove(actual);
          }
          if (op.equals("move"))
            m.tags.move(Collections.singletonMap(src, actual));
          if (!policy.equals("replace")
              && Arrays.asList("copy", "duplicate", "move", "trash", "mkdir").contains(kind))
            changes.computeIfAbsent(kind, k -> new LinkedHashMap<>()).put(src, actual);
          if (action.equals("restore"))
            Papelera.limpiar(src);
          completed.add(src);
        } finally {
          if (action.equals("trash") && !dst.exists())
            Papelera.limpiar(dst);
        }
      }
      List<Cambios> history = new ArrayList<>();
      for (String kind : changes.keySet())
        if (!changes.get(kind).isEmpty())
          history.add(new Cambios(kind, changes.get(kind)));
      return () -> {
        if (paste && action.equals("move") && files == m.clip)
          m.clip.removeAll(completed);
        m.enter(m.dir);
        m.historyOps.redo.clear();
        m.historyOps.ocultar();
        for (Cambios change : history) m.historyOps.registrar(change);
        m.msg(Reglas.procesados(completed.size()));
      };
    });
  }
  long size(File f) throws Exception {
    return ((Number) Motor.call("size", f, "", "")).longValue();
  }
  void confirm(List<File> initial) {
    job("Calculando tamaño", () -> {
      List<File> files = new ArrayList<>();
      if (initial == null) {
        List<Entrada> entries = new ArrayList<>();
        m.load(m.trash, entries, Collections.emptySet(), 0, true, 0, false);
        for (Entrada a : entries) files.add(a.file);
      } else
        files.addAll(initial);
      long total = 0;
      for (File f : files) total += size(f);
      long bytes = total;
      return () -> {
        if (files.isEmpty()) {
          m.msg("Papelera vacía");
          return;
        }
        Marco.Sheet s = m.new Sheet("¿Eliminar definitivamente? No se puede deshacer.");
        s.body.addView(m.label(files.size() + " elementos · " + m.bytes(bytes)));
        s.action("Eliminar", () -> job("Eliminando", () -> {
          for (File f : files) {
            Motor.call("delete", f, "", "");
            m.tags.remove(f);
            Papelera.limpiar(f);
          }
          return () -> m.enter(m.dir);
        }));
        s.action("Cancelar", () -> {});
        s.open();
      };
    });
  }
  void info(Entrada a) {
    job("Información", () -> {
      long size = size(a.file);
      return () -> {
        Marco.Sheet s = m.new Sheet(a.name);
        s.body.addView(m.label(a.file.getPath() + "\n" + a.date + " · " + m.bytes(size)));
        s.open();
      };
    });
  }
  void folder() {
    File parent = m.dir;
    m.input("Nueva carpeta", "Carpeta sin título", n -> one("mkdir", parent, new File(parent, n)));
  }
  void rename() {
    Entrada a = m.focus;
    if (m.selected.size() > 1)
      m.historyOps.rename();
    else if (a != null)
      m.input("Renombrar", a.name, n -> one("move", a.file, new File(a.file.getParentFile(), n)));
  }
  void share() {
    List<File> files = new ArrayList<>(m.selected);
    if (files.size() == 1 && m.focus != null) {
      open(m.focus, true);
      return;
    }
    m.disk.execute(() -> {
      ArrayList<Uri> uris = new ArrayList<>();
      for (File f : files)
        if (f.isFile())
          uris.add(Lectura.uri(f));
      m.runOnUiThread(() -> {
        if (uris.isEmpty() || uris.size() != files.size()) {
          m.msg("Selecciona solo archivos");
          return;
        }
        Intent intent = new Intent(Intent.ACTION_SEND_MULTIPLE)
                            .setType("*/*")
                            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
        ClipData data = ClipData.newRawUri("Archivos", uris.get(0));
        for (int i = 1; i < uris.size(); i++) data.addItem(new ClipData.Item(uris.get(i)));
        intent.setClipData(data);
        intent.putParcelableArrayListExtra(Intent.EXTRA_STREAM, uris);
        try {
          m.startActivity(Intent.createChooser(intent, "Compartir"));
        } catch (Exception e) {
          m.msg("No se pudo compartir");
        }
      });
    });
  }
}
