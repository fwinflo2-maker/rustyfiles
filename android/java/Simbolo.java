package io.github.rustyfiles.android;
import android.graphics.*;
import android.graphics.drawable.Drawable;

final class Simbolo extends Drawable {
  final Paint p = new Paint(Paint.ANTI_ALIAS_FLAG);
  final String kind;
  Simbolo(String kind, int color, int size) {
    this.kind = kind;
    p.setColor(color);
    p.setStrokeWidth(1.8f);
    p.setStyle(Paint.Style.STROKE);
    p.setStrokeCap(Paint.Cap.ROUND);
    p.setStrokeJoin(Paint.Join.ROUND);
    setBounds(0, 0, size, size);
  }
  void line(Canvas c, float... a) {
    Path path = new Path();
    path.moveTo(a[0], a[1]);
    for (int i = 2; i < a.length; i += 2) path.lineTo(a[i], a[i + 1]);
    c.drawPath(path, p);
  }
  public void draw(Canvas c) {
    c.save();
    c.translate(getBounds().left, getBounds().top);
    c.scale(getBounds().width() / 24f, getBounds().height() / 24f);
    switch (kind) {
      case "Punto":
        p.setStyle(Paint.Style.FILL);
        c.drawCircle(12, 12, 7, p);
        break;
      case "Menú":
        for (int y = 6; y <= 18; y += 6) line(c, 3, y, 21, y);
        break;
      case "Ocultar lateral":
      case "Mostrar lateral":
        c.drawRoundRect(2, 4, 22, 20, 3, 3, p);
        line(c, 9, 7, 9, 17);
        break;
      case "Teléfono":
        c.drawRoundRect(6, 2, 18, 22, 2, 2, p);
        line(c, 11, 19, 13, 19);
        break;
      case "Recientes":
        c.drawCircle(12, 12, 10, p);
        line(c, 12, 6, 12, 12, 17, 15);
        break;
      case "Favoritos":
        line(c, 12, 2, 15, 9, 22, 9, 17, 14, 19, 22, 12, 18, 5, 22, 7, 14, 2, 9, 9, 9, 12, 2);
        break;
      case "Etiquetas":
        line(c, 2, 14, 14, 2, 22, 2, 22, 10, 10, 22, 2, 14);
        c.drawCircle(17, 7, 1, p);
        break;
      case "Proyectos":
        line(c, 12, 2, 12, 4);
        c.drawCircle(12, 7, 3, p);
        line(c, 10, 10, 4, 22);
        line(c, 14, 10, 20, 22);
        line(c, 8, 15, 16, 15);
        break;
      case "Trabajo":
        c.drawRoundRect(2, 7, 22, 20, 3, 3, p);
        line(c, 8, 7, 8, 4, 16, 4, 16, 7);
        line(c, 2, 13, 22, 13);
        line(c, 12, 12, 12, 15);
        break;
      case "WhatsApp":
        c.drawOval(2, 3, 22, 19, p);
        line(c, 5, 16, 3, 22, 10, 19);
        for (int x = 7; x <= 17; x += 5) c.drawPoint(x, 11, p);
        break;
      case "Videos":
        c.drawRoundRect(2, 5, 22, 19, 4, 4, p);
        line(c, 10, 9, 15, 12, 10, 15, 10, 9);
        break;
      case "Nueva carpeta":
      case "Explorar":
        if (kind.equals("Explorar"))
          p.setStyle(Paint.Style.FILL);
        line(c, 2, 6, 2, 19, 3, 21, 21, 21, 23, 19, 23, 8, 21, 6, 12, 6, 9, 4, 4, 4, 2, 6);
        if (kind.equals("Nueva carpeta")) {
          line(c, 10, 14, 16, 14);
          line(c, 13, 11, 13, 17);
        }
        break;
      case "Atrás":
        line(c, 15, 4, 7, 12, 15, 20);
        break;
      case "Adelante":
        line(c, 9, 4, 17, 12, 9, 20);
        break;
      case "Columnas":
        c.drawRoundRect(2, 4, 22, 20, 2, 2, p);
        line(c, 9, 4, 9, 20);
        line(c, 15, 4, 15, 20);
        break;
      case "Lista":
        for (int y = 6; y <= 18; y += 6) {
          line(c, 3, y, 5, y);
          line(c, 9, y, 21, y);
        }
        break;
      case "Iconos":
        for (int x : new int[] {3, 14})
          for (int y : new int[] {3, 14}) c.drawRoundRect(x, y, x + 7, y + 7, 1, 1, p);
        break;
      case "Ordenar":
        line(c, 3, 6, 15, 6);
        line(c, 3, 12, 12, 12);
        line(c, 3, 18, 8, 18);
        line(c, 18, 9, 18, 20);
        line(c, 14, 16, 18, 20, 22, 16);
        break;
      case "Compartir":
        line(c, 5, 10, 5, 21, 19, 21, 19, 10);
        line(c, 12, 14, 12, 2);
        line(c, 7, 7, 12, 2, 17, 7);
        break;
      case "Más":
        for (int y = 5; y <= 19; y += 7) c.drawCircle(12, y, 1, p);
        break;
      case "Buscar":
        c.drawCircle(10, 10, 7, p);
        line(c, 15, 15, 21, 21);
        break;
      case "Cerrar":
        line(c, 5, 5, 19, 19);
        line(c, 19, 5, 5, 19);
        break;
      case "Descargas":
        line(c, 12, 3, 12, 16);
        line(c, 6, 10, 12, 16, 18, 10);
        line(c, 4, 20, 20, 20);
        break;
      case "Cámara":
        line(c, 2, 7, 7, 7, 9, 4, 15, 4, 17, 7, 22, 7, 22, 20, 2, 20, 2, 7);
        c.drawCircle(12, 13, 4, p);
        break;
      case "Galería":
      case "Imágenes":
        c.drawRoundRect(2, 4, 22, 20, 2, 2, p);
        line(c, 3, 17, 9, 11, 13, 15, 16, 12, 21, 17);
        c.drawCircle(16, 8, 1, p);
        break;
      case "Películas":
        c.drawRoundRect(2, 6, 16, 18, 2, 2, p);
        line(c, 16, 10, 22, 6, 22, 18, 16, 14);
        break;
      case "Música":
        line(c, 8, 17, 8, 6, 20, 3, 20, 14);
        c.drawCircle(5, 17, 3, p);
        c.drawCircle(17, 14, 3, p);
        break;
      case "Documentos":
        line(c, 5, 2, 14, 2, 19, 7, 19, 22, 5, 22, 5, 2);
        line(c, 9, 11, 15, 11);
        line(c, 9, 15, 15, 15);
        break;
      case "Papelera":
        line(c, 5, 6, 7, 21, 17, 21, 19, 6);
        line(c, 3, 6, 21, 6);
        line(c, 9, 3, 15, 3);
        break;
      case "Disco":
        c.drawRoundRect(2, 5, 22, 19, 3, 3, p);
        line(c, 3, 13, 21, 13);
        line(c, 16, 16, 18, 16);
        break;
      default:
        line(c, 2, 5, 9, 5, 12, 8, 22, 8, 22, 20, 2, 20, 2, 5);
        line(c, 2, 11, 22, 11);
    }
    c.restore();
  }
  public int getOpacity() {
    return PixelFormat.TRANSLUCENT;
  }
  public void setAlpha(int a) {
    p.setAlpha(a);
  }
  public void setColorFilter(ColorFilter f) {
    p.setColorFilter(f);
  }
}
