package io.github.rustyfiles.android;
import static java.nio.charset.StandardCharsets.UTF_8;

import java.io.*;
import java.nio.file.Files;
import java.util.UUID;

final class Papelera {
  static final String NOMBRE = ".Carpetas-Papelera";
  static File raiz(java.util.List<File> volumes, File src) throws IOException {
    for (File v : volumes)
      if (src.toPath().startsWith(v.toPath()) && !src.equals(v))
        return new File(v, NOMBRE);
    throw new IOException("Volumen no disponible");
  }
  static File preparar(File raiz, File origen) throws IOException {
    Files.createDirectories(raiz.toPath());
    if (Files.isSymbolicLink(raiz.toPath()))
      throw new IOException("Papelera inválida");
    new File(raiz, ".nomedia").createNewFile();
    File id = new File(raiz, UUID.randomUUID().toString());
    File datos = new File(id, "datos");
    File item = new File(datos, origen.getName());
    Files.createDirectory(id.toPath());
    try {
      if (!datos.mkdir())
        throw new IOException("No se pudo preparar la Papelera");
      try (FileOutputStream out = new FileOutputStream(new File(id, "ruta"))) {
        out.write(origen.getAbsolutePath().getBytes(UTF_8));
        out.getFD().sync();
      }
      Files.write(new File(id, "fecha").toPath(),
          Long.toString(System.currentTimeMillis()).getBytes(UTF_8));
      return item;
    } catch (IOException e) {
      limpiar(item);
      throw e;
    }
  }
  static File original(File elemento) throws IOException {
    File id = elemento.getParentFile().getParentFile();
    File f = new File(new String(Files.readAllBytes(new File(id, "ruta").toPath()), UTF_8));
    if (!f.isAbsolute() || !f.getName().equals(elemento.getName()))
      throw new IOException("Ruta de restauración dañada");
    File bin = id.getParentFile();
    if (bin.getName().equals(NOMBRE)
        && (!f.toPath().startsWith(bin.getParentFile().toPath())
            || f.toPath().startsWith(bin.toPath())))
      throw new IOException("Volumen incorrecto");
    if (!f.getCanonicalFile().equals(f) || Reglas.bloqueado(f.getPath()))
      throw new IOException("Ruta no válida");
    Files.createDirectories(f.getParentFile().toPath());
    return f;
  }
  static void limpiar(File elemento) {
    File datos = elemento.getParentFile();
    if (datos.delete() || !datos.exists()) {
      File id = datos.getParentFile();
      new File(id, "ruta").delete();
      new File(id, "fecha").delete();
      id.delete();
    }
  }
}
