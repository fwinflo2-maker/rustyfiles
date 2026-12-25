package io.github.rustyfiles.android;
import android.graphics.*;
import android.graphics.drawable.Drawable;
class Carpeta extends Drawable {
  final Paint paint = new Paint(3);
  private int alpha = 255;
  final Simbolo mark;
  final boolean wide;
  Carpeta(String name, boolean wide) {
    this.wide = wide;
    String symbol = Diseno.simbolo(name);
    mark = symbol.isEmpty() ? null : new Simbolo(symbol, 0xff0963ac, 48);
  }
  public int getIntrinsicWidth() {
    return wide ? 118 : 110;
  }
  public int getIntrinsicHeight() {
    return 90;
  }
  public void draw(Canvas c) {
    if (alpha == 255)
      c.save();
    else
      c.saveLayerAlpha(new RectF(getBounds()), alpha);
    c.translate(getBounds().left, getBounds().top);
    c.scale(getBounds().width() / 110f, getBounds().height() / 90f);
    paint.setAlpha(255);
    paint.setShader(new LinearGradient(0, 3, 0, 29, 0xff49bdff, 0xff0075cc, Shader.TileMode.CLAMP));
    Path back = new Path();
    back.moveTo(5, 39);
    back.lineTo(5, 14);
    back.quadTo(5, 3, 16, 3);
    back.lineTo(36, 3);
    back.cubicTo(43, 3, 44, 11, 51, 11);
    back.lineTo(94, 11);
    back.quadTo(105, 11, 105, 22);
    back.lineTo(105, 39);
    back.close();
    c.drawPath(back, paint);
    paint.setShader(null);
    for (int i = 4; i > 0; i--) {
      paint.setColor(0x0d112840);
      c.drawRoundRect(5 - i, 21, 105 + i, 85 + i, 12, 12, paint);
    }
    paint.setAlpha(255);
    paint.setShader(
        new LinearGradient(0, 17, 0, 84, new int[] {0xffaff0ff, 0xff72ccff, 0xff32a7f4, 0xff168bd9},
            new float[] {0, .04f, .96f, 1}, Shader.TileMode.CLAMP));
    c.drawRoundRect(5, 17, 105, 84, 10, 10, paint);
    if (mark != null) {
      c.translate(31, 26);
      mark.draw(c);
    }
    c.restore();
  }
  public int getAlpha() {
    return alpha;
  }
  public void setAlpha(int a) {
    alpha = a;
    invalidateSelf();
  }
  public void setColorFilter(ColorFilter f) {
    paint.setColorFilter(f);
  }
  public int getOpacity() {
    return PixelFormat.TRANSLUCENT;
  }
}
