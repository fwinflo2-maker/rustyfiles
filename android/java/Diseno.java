package io.github.rustyfiles.android;
import java.util.*;
class Diseno {
  static boolean abierto(int ancho) {
    return ancho >= 650;
  }
  static int lateral(int ancho) {
    return Math.round(ancho * .312f);
  }
  static int columnas(int ancho) {
    return Math.max(3, ancho / 164);
  }
  static int anchoColumna(boolean wide, int col) {
    if (wide)
      return 100;
    return col == 2 ? 66 : col == 3 ? 54 : 60;
  }
  static String nombre(String n) {
    switch (n) {
      case "Download":
      case "Downloads":
        return "Descargas";
      case "Documents":
        return "Documentos";
      case "Pictures":
        return "Imágenes";
      case "Camera":
        return "Cámara";
      case "Movies":
      case "Videos":
        return "Videos";
      case "Music":
        return "Música";
      case "Screenshots":
        return "Capturas";
      case "Recordings":
        return "Grabaciones";
      case "Ringtones":
        return "Tonos";
      case "Projects":
        return "Proyectos";
      case "Work":
        return "Trabajo";
      default:
        return n;
    }
  }
  static String simbolo(String n) {
    String s = nombre(n);
    switch (s) {
      case "DCIM":
        return "Cámara";
      case "Capturas":
        return "Imágenes";
      case "Tonos":
      case "Grabaciones":
      case "Podcasts":
        return "Música";
      case "Cámara":
      case "Descargas":
      case "Documentos":
      case "Imágenes":
      case "Música":
      case "Proyectos":
      case "Trabajo":
      case "Videos":
      case "WhatsApp":
        return s;
      default:
        return "";
    }
  }
  static int contar(String[] children, boolean hidden) {
    int total = 0;
    for (String child : children)
      if (Reglas.visible(child, hidden))
        total++;
    return total;
  }
  static String cantidad(int n) {
    return String.format(Locale.US, "%,d", n) + (n == 1 ? " elemento" : " elementos");
  }
}
