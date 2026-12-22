package io.github.rustyfiles.android;
import android.app.*;
import android.content.Intent;
import android.os.IBinder;
public class Trabajo extends Service {
  static final Reglas.Operacion estado = new Reglas.Operacion();
  static Trabajo servicio;
  static void terminar() {
    estado.terminar();
    if (servicio != null)
      servicio.stopSelf();
    servicio = null;
  }
  public IBinder onBind(Intent i) {
    return null;
  }
  public void onCreate() {
    super.onCreate();
    getSystemService(NotificationManager.class)
        .createNotificationChannel(
            new NotificationChannel("op", "Operaciones", NotificationManager.IMPORTANCE_LOW));
    startForeground(1,
        new Notification.Builder(this, "op")
            .setSmallIcon(android.R.drawable.stat_sys_download)
            .setContentTitle("Archivos · Operación en curso")
            .build());
  }
  public int onStartCommand(Intent i, int flags, int id) {
    // A delayed start request can arrive after the operation already ended; stop immediately if so.
    if (estado.solicitado)
      servicio = this;
    else
      stopSelf(id);
    return START_NOT_STICKY;
  }
}
