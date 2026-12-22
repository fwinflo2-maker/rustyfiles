package io.github.rustyfiles.android;
import java.util.Locale;
class Reglas {
  static String tiempo(int ms) {
    int s = Math.max(0, ms) / 1000;
    if (s < 3600)
      return String.format(Locale.ROOT, "%02d:%02d", s / 60, s % 60);
    return String.format(Locale.ROOT, "%d:%02d:%02d", s / 3600, s / 60 % 60, s % 60);
  }

  static int avance(int posicion, int salto, int duracion) {
    return (int) Math.max(0, Math.min(duracion, (long) posicion + salto));
  }

  static String seleccionados(int n) {
    return n == 1 ? "1 seleccionado" : n + " seleccionados";
  }

  static String procesados(int n) {
    return n == 1 ? "1 elemento procesado" : n + " elementos procesados";
  }

  static final int DEMORA = 1000;
  static class Operacion {
    boolean activa, solicitado;
    boolean iniciar() {
      if (activa)
        return false;
      activa = true;
      return true;
    }
    boolean solicitar() {
      if (!activa || solicitado)
        return false;
      solicitado = true;
      return true;
    }
    void terminar() {
      activa = false;
      solicitado = false;
    }
  }
  static boolean compartir(boolean bin, boolean archivo, int n) {
    return !bin && archivo && n == 1;
  }
  static int alto(boolean wide, int mode) {
    return mode == 2 ? 108 : wide ? 32 : 44;
  }
  static int ancho(int dp) {
    return Math.min(520, Math.max(156, dp));
  }
  static boolean visible(String name, boolean hidden) {
    return !name.equalsIgnoreCase(Papelera.NOMBRE) && (hidden || !name.startsWith("."));
  }
  static int vista(boolean wide, int mode) {
    return !wide && mode == 0 ? 1 : mode;
  }
  static String tipo(String ext) {
    if (ext.matches("JPE?G|PNG|WEBP|GIF|HEIC|AVIF|BMP"))
      return "IMG";
    if (ext.matches("MP4|AVI|MKV|MOV|WEBM"))
      return "VID";
    if (ext.matches("MP3|OGG|M4A|FLAC|WAV"))
      return "♫";
    if (ext.matches("DOCX?|ODT|RTF"))
      return "DOC";
    if (ext.matches("XLSX?|CSV|ODS"))
      return "XLS";
    if (ext.matches("PPTX?|ODP"))
      return "PPT";
    if (ext.matches("ZIP|7Z|RAR|TAR|GZ"))
      return "ZIP";
    if (ext.matches("JS|TS|JAVA|KT|C|CPP|RS|PY|HTML|CSS|XML|JSON|SH"))
      return "</>";
    if (ext.matches("TXT|MD|LOG"))
      return "TXT";
    if (ext.equals("APK") || ext.equals("PDF"))
      return ext;
    return "···";
  }
  static boolean nombre(String s) {
    return !s.trim().isEmpty() && !s.equals(".") && !s.equals("..") && !s.contains("/")
        && !s.contains("\\") && s.indexOf(0) < 0;
  }
  static boolean comprimido(String s) {
    return s.toLowerCase(Locale.ROOT).matches(".*\\.(zip|7z|rar|tar)$");
  }
  static boolean bloqueado(String s) {
    return s.toLowerCase(Locale.ROOT).matches(".*/android/(data|obb)(/.*)?");
  }
}
