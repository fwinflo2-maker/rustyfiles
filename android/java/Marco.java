package io.github.rustyfiles.android;
import android.app.*;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.content.res.ColorStateList;
import android.content.res.Configuration;
import android.graphics.*;
import android.graphics.drawable.*;
import android.net.Uri;
import android.os.*;
import android.view.*;
import android.widget.*;
import java.io.File;
import java.util.function.Consumer;

abstract class Marco extends Activity {
  Tema tema = Tema.paleta(false);
  String modoTema = Tema.CLARO;
  Context ui = this;
  boolean dark;
  int bg, ink, blue, tint, panel;
  boolean wide;
  static final int F = -1, W = -2;
  int dp(int n) {
    return Math.round(n * getResources().getDisplayMetrics().density);
  }
  private Tema.Almacen almacenTema() {
    SharedPreferences sp = getSharedPreferences(Tema.PREF, 0);
    return new Tema.Almacen() {
      public String leer(String clave) {
        return sp.getString(clave, null);
      }
      public void escribir(String clave, String valor) {
        sp.edit().putString(clave, valor).apply();
      }
    };
  }
  void cargarTema() {
    modoTema = Tema.leer(almacenTema());
  }
  void guardarTema(String modo) {
    Tema.guardar(almacenTema(), modo);
    modoTema = Tema.normalizar(modo);
  }
  void palette() {
    Configuration c = getResources().getConfiguration();
    wide = Diseno.abierto(c.screenWidthDp);
    boolean sistemaOscuro =
        (c.uiMode & Configuration.UI_MODE_NIGHT_MASK) == Configuration.UI_MODE_NIGHT_YES;
    dark = Tema.oscuro(modoTema, sistemaOscuro);
    tema = Tema.paleta(dark);
    bg = tema.bg;
    ink = tema.ink;
    panel = tema.panel;
    blue = tema.blue;
    tint = tema.tint;
    int estilo = dark ? android.R.style.Theme_DeviceDefault_NoActionBar
                      : android.R.style.Theme_DeviceDefault_Light_NoActionBar;
    Configuration forced = new Configuration();
    forced.uiMode = (c.uiMode & ~Configuration.UI_MODE_NIGHT_MASK)
        | (dark ? Configuration.UI_MODE_NIGHT_YES : Configuration.UI_MODE_NIGHT_NO);
    ContextThemeWrapper ctw = new ContextThemeWrapper(this, estilo);
    ctw.applyOverrideConfiguration(forced);
    ui = ctw;
    getTheme().applyStyle(estilo, true);
    getWindow().setBackgroundDrawable(new ColorDrawable(bg));
    barras(getWindow());
  }
  void barras(Window w) {
    if (w == null)
      return;
    w.setStatusBarColor(Color.TRANSPARENT);
    w.setNavigationBarColor(Color.TRANSPARENT);
    w.setNavigationBarContrastEnforced(false);
    View decor = w.getDecorView();
    decor.setForceDarkAllowed(false);
    decor.setSystemUiVisibility(1792 | (dark ? 0 : 8208));
    if (Build.VERSION.SDK_INT >= 30) {
      WindowInsetsController ic = w.getInsetsController();
      if (ic != null) {
        int mask = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS
            | WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS;
        ic.setSystemBarsAppearance(dark ? 0 : mask, mask);
      }
    }
  }
  void barrasDialogo(Window w) {
    if (w == null)
      return;
    View decor = w.getDecorView();
    decor.setForceDarkAllowed(false);
    int vis = decor.getSystemUiVisibility();
    decor.setSystemUiVisibility(dark ? (vis & ~8208) : (vis | 8208));
    if (Build.VERSION.SDK_INT >= 30) {
      WindowInsetsController ic = w.getInsetsController();
      if (ic != null) {
        int mask = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS
            | WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS;
        ic.setSystemBarsAppearance(dark ? 0 : mask, mask);
      }
    }
  }
  GradientDrawable round(int color) {
    GradientDrawable g = new GradientDrawable();
    g.setColor(color);
    g.setCornerRadius(dp(11));
    return g;
  }
  GradientDrawable bordered(int color, int stroke, int radiusDp) {
    GradientDrawable g = new GradientDrawable();
    g.setColor(color);
    g.setCornerRadius(dp(radiusDp));
    g.setStroke(Math.max(1, dp(1)), stroke);
    return g;
  }
  void estiloCampo(EditText t, String hint) {
    if (hint != null) {
      t.setHint(hint);
      t.setContentDescription(hint);
    }
    t.setTextColor(ink);
    t.setHintTextColor(tema.sub);
    t.setHighlightColor(tint);
    t.setBackground(round(tema.search));
    t.setPadding(dp(12), dp(8), dp(12), dp(8));
    GradientDrawable cursor = new GradientDrawable();
    cursor.setSize(dp(2), dp(20));
    cursor.setColor(blue);
    t.setTextCursorDrawable(cursor);
  }
  void estiloCheck(CheckBox c, int checkedColor) {
    c.setButtonTintList(new ColorStateList(
        new int[][] {new int[] {android.R.attr.state_checked}, new int[] {}},
        new int[] {checkedColor, tema.sub}));
  }
  LinearLayout box(boolean row) {
    LinearLayout l = new LinearLayout(ui);
    l.setOrientation(row ? 0 : 1);
    l.setGravity(row ? Gravity.CENTER_VERTICAL : Gravity.START);
    return l;
  }
  void flex(LinearLayout l, View v) {
    l.addView(v,
        new LinearLayout.LayoutParams(
            l.getOrientation() == 0 ? 0 : F, l.getOrientation() == 0 ? W : 0, 1));
  }
  TextView label(String s) {
    TextView v = new TextView(ui);
    v.setText(s);
    v.setTextColor(ink);
    v.setTextSize(14);
    v.setPadding(dp(10), dp(8), dp(10), dp(8));
    v.setGravity(Gravity.CENTER_VERTICAL);
    return v;
  }
  TextView button(String s, Runnable r) {
    TextView v = label(s);
    v.setContentDescription(s);
    v.setTextColor(blue);
    v.setMinHeight(dp(44));
    v.setMinWidth(dp(42));
    v.setGravity(Gravity.CENTER);
    v.setBackground(
        new RippleDrawable(ColorStateList.valueOf(tint), null, round(ink)));
    v.setOnClickListener(x -> r.run());
    return v;
  }
  TextView title(String s) {
    TextView v = label(s);
    v.setContentDescription(s);
    v.setTypeface(Typeface.DEFAULT_BOLD);
    v.setTextSize(17);
    return v;
  }
  ScrollView scroll(View v) {
    ScrollView s = new ScrollView(ui);
    s.addView(v);
    return s;
  }
  HorizontalScrollView strip(View v) {
    HorizontalScrollView s = new HorizontalScrollView(ui);
    s.addView(v);
    return s;
  }
  void show(View v) {
    v.setBackgroundColor(bg);
    v.setForceDarkAllowed(false);
    v.setOnApplyWindowInsetsListener((x, i) -> {
      x.setPadding(i.getSystemWindowInsetLeft(), i.getSystemWindowInsetTop(),
          i.getSystemWindowInsetRight(), i.getSystemWindowInsetBottom());
      return i;
    });
    setContentView(v);
    barras(getWindow());
  }
  void msg(String s) {
    Toast.makeText(ui, s, Toast.LENGTH_LONG).show();
  }
  class Sheet {
    Dialog dialog = new Dialog(ui);
    LinearLayout body = box(false);
    ScrollView card;
    private final java.util.Set<View> actions = new java.util.HashSet<>();
    Sheet(String s) {
      dialog.requestWindowFeature(Window.FEATURE_NO_TITLE);
      body.setPadding(dp(12), dp(12), dp(12), dp(12));
      body.addView(title(s));
      card = scroll(body);
      card.setBackground(bordered(tema.surface, tema.line, 14));
      card.setElevation(dp(10));
      card.setClipToOutline(true);
      FrameLayout wrap = new FrameLayout(ui);
      int pad = dp(10);
      wrap.setPadding(pad, pad, pad, pad);
      wrap.setClipToPadding(false);
      wrap.setClipChildren(false);
      wrap.addView(card, F, W);
      dialog.setContentView(wrap);
      dialog.getWindow().setBackgroundDrawable(new ColorDrawable(Color.TRANSPARENT));
      barrasDialogo(dialog.getWindow());
    }
    void item(String name, Runnable r) {
      TextView v = button(name, () -> {
        dialog.dismiss();
        r.run();
      });
      v.setGravity(Gravity.START | Gravity.CENTER_VERTICAL);
      body.addView(v, F, W);
    }
    void action(String name, Runnable r) {
      TextView v = button(name, () -> {
        dialog.dismiss();
        r.run();
      });
      v.setGravity(Gravity.END | Gravity.CENTER_VERTICAL);
      actions.add(v);
      body.addView(v, F, W);
    }
    void separator() {
      View v = new View(ui);
      v.setBackgroundColor(tema.line);
      body.addView(v, F, Math.max(1, dp(1)));
    }
    void popup() {
      Window w = dialog.getWindow();
      w.setGravity(Gravity.TOP | Gravity.START);
      WindowManager.LayoutParams a = w.getAttributes();
      android.util.DisplayMetrics d = getResources().getDisplayMetrics();
      int width = Math.min(dp(295), d.widthPixels - dp(8));
      int height = Math.min(d.heightPixels - dp(100), body.getChildCount() * dp(44) + dp(52));
      a.x = Math.max(0, Math.min(touchX, d.widthPixels - width - dp(4)));
      a.y = Math.max(0, Math.min(touchY, d.heightPixels - height - dp(70)));
      w.setAttributes(a);
      w.setDimAmount(dark ? .22f : .08f);
      dialog.show();
      barrasDialogo(w);
      w.setLayout(width, height);
      appear(card);
    }
    void open() {
      for (int i = 1; i < body.getChildCount(); i++) {
        View v = body.getChildAt(i);
        if (v instanceof TextView && actions.contains(v)) {
          TextView t = (TextView) v;
          t.setGravity(Gravity.END | Gravity.CENTER_VERTICAL);
          if (java.util.Arrays.asList("Aceptar", "Eliminar", "Reemplazar", "Cerrar")
                  .contains(t.getText().toString())) {
            t.setBackground(round(tema.select));
            t.setTextColor(tema.onSelect);
          }
        }
      }
      Window w = dialog.getWindow();
      w.setDimAmount(dark ? .40f : .20f);
      appear(card);
      dialog.show();
      barrasDialogo(w);
      w.setLayout(
          Math.min(dp(450), getResources().getDisplayMetrics().widthPixels - dp(8)), W);
    }
  }
  void input(String caption, String initial, Consumer<String> action) {
    Sheet s = new Sheet(caption);
    EditText t = new EditText(ui);
    t.setSingleLine();
    estiloCampo(t, null);
    t.setText(initial);
    t.selectAll();
    LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(F, W);
    lp.setMargins(0, dp(6), 0, dp(8));
    s.body.addView(t, lp);
    s.action("Aceptar", () -> {
      String n = t.getText().toString();
      if (Reglas.nombre(n))
        action.accept(n);
      else
        msg("Nombre no válido");
    });
    s.action("Cancelar", () -> {});
    s.open();
    t.requestFocus();
    s.dialog.getWindow().setSoftInputMode(5);
  }
  boolean allowed() {
    return Build.VERSION.SDK_INT >= 30
        ? Environment.isExternalStorageManager()
        : checkSelfPermission("android.permission.WRITE_EXTERNAL_STORAGE") == 0;
  }
  void permission() {
    LinearLayout l = box(false);
    l.setGravity(Gravity.CENTER);
    l.setPadding(dp(32), 0, dp(32), 0);
    l.addView(title("Archivos"));
    l.addView(label(
        "Para explorar, copiar y mover tus archivos necesitamos acceso al almacenamiento. Todo se "
        + "procesa en el dispositivo. Android restringe las carpetas Android/data y Android/obb."));
    l.addView(button("Permitir acceso a archivos", () -> {
      if (Build.VERSION.SDK_INT >= 30) {
        try {
          startActivity(new Intent("android.settings.MANAGE_APP_ALL_FILES_ACCESS_PERMISSION",
              Uri.parse("package:" + getPackageName())));
        } catch (Exception e) {
          startActivity(new Intent("android.settings.MANAGE_ALL_FILES_ACCESS_PERMISSION"));
        }
      } else
        requestPermissions(new String[] {"android.permission.READ_EXTERNAL_STORAGE",
                               "android.permission.WRITE_EXTERNAL_STORAGE"},
            1);
    }));
    show(l);
  }
  TextView tool(String name, boolean enabled, Runnable action) {
    TextView v = button("", action);
    v.setPadding(0, 0, 0, 0);
    v.setMinWidth(0);
    v.setContentDescription(name);
    v.setCompoundDrawables(null,
        new Simbolo(
            name, name.equals("Nueva carpeta") || name.endsWith("lateral") ? blue : ink, dp(22)),
        null, null);
    v.setPadding(0, dp(11), 0, 0);
    v.setLayoutParams(new LinearLayout.LayoutParams(dp(wide ? 34 : 40), dp(44)));
    v.setEnabled(enabled);
    v.setAlpha(enabled ? 1f : .34f);
    return v;
  }
  void badge(TextView v, String kind, int color) {
    v.setCompoundDrawables(new Simbolo(kind, color, dp(18)), null, null, null);
    v.setCompoundDrawablePadding(dp(7));
  }
  TextView section(String name) {
    TextView t = title(name);
    t.setTextSize(15);
    t.setTextColor(tema.section);
    return t;
  }
  void appear(View v) {
    v.setAlpha(0);
    v.setTranslationY(dp(5));
    v.animate().alpha(1).translationY(0).setDuration(140).start();
  }
  int touchX, touchY;
  public boolean dispatchTouchEvent(MotionEvent e) {
    if (e.getActionMasked() == MotionEvent.ACTION_DOWN) {
      touchX = (int) e.getRawX();
      touchY = (int) e.getRawY();
    }
    return super.dispatchTouchEvent(e);
  }
}