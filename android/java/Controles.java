package io.github.rustyfiles.android;

import android.view.*;
import android.widget.*;

final class Controles implements SeekBar.OnSeekBarChangeListener {
  private final VideoView video;
  private final TextView accion, actual, total;
  private final SeekBar barra;
  private final LinearLayout panel;
  private final Runnable reloj = this::actualizar;
  private boolean terminado, cerrado, arrastrando;

  Controles(Main m, LinearLayout body, VideoView video) {
    this.video = video;
    panel = m.box(false);
    panel.setVisibility(View.INVISIBLE);
    body.addView(panel);

    LinearLayout tiempos = m.box(true);
    tiempos.setGravity(Gravity.CENTER_VERTICAL);
    actual = m.label("00:00");
    total = m.label("00:00");
    barra = new SeekBar(m.ui);
    barra.setThumbTintList(android.content.res.ColorStateList.valueOf(m.blue));
    barra.setProgressTintList(android.content.res.ColorStateList.valueOf(m.blue));
    barra.setProgressBackgroundTintList(android.content.res.ColorStateList.valueOf(m.tema.line));
    barra.setContentDescription("Posición de reproducción");
    barra.setOnSeekBarChangeListener(this);
    tiempos.addView(actual);
    m.flex(tiempos, barra);
    tiempos.addView(total);
    panel.addView(tiempos);

    LinearLayout botones = m.box(true);
    botones.setGravity(Gravity.CENTER);
    TextView atras = m.button("−10 s", () -> saltar(-10000));
    atras.setContentDescription("Retroceder 10 segundos");
    TextView adelante = m.button("+10 s", () -> saltar(10000));
    adelante.setContentDescription("Avanzar 10 segundos");
    accion = m.button("Pausar", this::alternar);
    botones.addView(atras);
    botones.addView(accion);
    botones.addView(adelante);
    panel.addView(botones);

    video.setOnPreparedListener(mp -> {
      if (cerrado)
        return;
      barra.setMax(Math.max(0, mp.getDuration()));
      total.setText(Reglas.tiempo(barra.getMax()));
      panel.setVisibility(View.VISIBLE);
      panel.post(reloj);
    });
    video.setOnCompletionListener(mp -> {
      if (!cerrado) {
        terminado = true;
        actualizar();
      }
    });
  }

  void cerrar() {
    cerrado = true;
    panel.removeCallbacks(reloj);
    panel.setVisibility(View.GONE);
  }

  boolean buscando() {
    return arrastrando || barra.hasFocus();
  }

  private void alternar() {
    if (video.isPlaying()) {
      video.pause();
    } else {
      if (terminado)
        video.seekTo(0);
      terminado = false;
      video.start();
    }
    actualizar();
  }

  private void actualizar() {
    panel.removeCallbacks(reloj);
    if (cerrado)
      return;
    if (!arrastrando) {
      barra.setProgress(terminado ? barra.getMax() : video.getCurrentPosition());
      actual.setText(Reglas.tiempo(barra.getProgress()));
    }
    String texto = !terminado && video.isPlaying() ? "Pausar" : "Reproducir";
    if (!texto.contentEquals(accion.getText())) {
      accion.setText(texto);
      accion.setContentDescription(texto);
    }
    if (!terminado)
      panel.postDelayed(reloj, 500);
  }

  private void saltar(int salto) {
    barra.setProgress(Reglas.avance(barra.getProgress(), salto, barra.getMax()));
    buscar();
  }

  private void buscar() {
    terminado = false;
    video.seekTo(barra.getProgress());
    panel.removeCallbacks(reloj);
    panel.postDelayed(reloj, 500);
  }

  public void onProgressChanged(SeekBar b, int ms, boolean usuario) {
    actual.setText(Reglas.tiempo(ms));
    if (usuario && !arrastrando)
      buscar();
  }

  public void onStartTrackingTouch(SeekBar b) {
    arrastrando = true;
  }

  public void onStopTrackingTouch(SeekBar b) {
    arrastrando = false;
    buscar();
  }
}
