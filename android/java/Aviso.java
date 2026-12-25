package io.github.rustyfiles.android;

final class Aviso {
  static final long DURACION = 8000L;

  interface Reloj {
    void programar(Runnable tarea, long ms);
    void cancelar(Runnable tarea);
  }

  private final Reloj reloj;
  private Runnable pendiente;
  private Runnable cierre;
  private int turno;

  Aviso(Reloj reloj) {
    this.reloj = reloj;
  }

  void mostrar(Runnable alCaducar) {
    ocultar();
    int id = ++turno;
    cierre = alCaducar;
    pendiente = () -> {
      if (id != turno)
        return;
      pendiente = null;
      Runnable fin = cierre;
      cierre = null;
      if (fin != null)
        fin.run();
    };
    reloj.programar(pendiente, DURACION);
  }

  void ocultar() {
    turno++;
    if (pendiente != null) {
      reloj.cancelar(pendiente);
      pendiente = null;
    }
    cierre = null;
  }

  boolean activo() {
    return pendiente != null;
  }
}
