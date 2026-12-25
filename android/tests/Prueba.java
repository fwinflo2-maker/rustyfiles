package io.github.rustyfiles.android;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
class Motor {
  static native long control(int command);
  static native byte[] run(byte[] data);
  public static void main(String[] args) throws Exception {
    assert Reglas.tiempo(-1).equals("00:00");
    assert Reglas.tiempo(65999).equals("01:05");
    assert Reglas.tiempo(3599999).equals("59:59");
    assert Reglas.tiempo(3661000).equals("1:01:01");
    assert Reglas.avance(9000, -10000, 30000) == 0;
    assert Reglas.avance(12000, 10000, 30000) == 22000;
    assert Reglas.avance(25000, 10000, 30000) == 30000;
    assert Reglas.avance(Integer.MAX_VALUE, 10000, Integer.MAX_VALUE) == Integer.MAX_VALUE;
    assert Reglas.avance(0, 10000, -1) == 0;
    assert Reglas.procesados(1).equals("1 elemento procesado");
    assert Reglas.procesados(2).equals("2 elementos procesados");
    assert Reglas.seleccionados(1).equals("1 seleccionado");
    assert Reglas.seleccionados(0).equals("0 seleccionados");
    assert Reglas.nombre("Vídeo 📁.txt");
    for (String n : new String[] {"..", ".", "a/b", " ", "a\\b"}) assert !Reglas.nombre(n);
    assert Reglas.bloqueado("/storage/emulated/0/Android/OBB/a");
    assert Reglas.comprimido("Caja.RAR");
    assert Reglas.alto(true, 0) == 32 && Reglas.alto(false, 1) == 44 && Reglas.alto(true, 2) == 108;
    assert Reglas.ancho(0) == 156 && Reglas.ancho(250) == 250 && Reglas.ancho(1000) == 520;
    assert Reglas.vista(false, 0) == 1 && Reglas.vista(true, 0) == 0;
    assert Reglas.compartir(false, true, 1) && !Reglas.compartir(true, true, 1)
        && !Reglas.compartir(false, true, 2);
    assert !Reglas.visible(".carpetas-papelera", true) && Reglas.visible(".otro", true)
        && !Reglas.visible(".otro", false);
    java.util.Set<String> tipos = new java.util.HashSet<>();
    for (String n :
        new String[] {"JPG", "MP4", "MP3", "PDF", "DOCX", "CSV", "PPT", "7Z", "JAVA", "APK", "TXT"})
      assert tipos.add(Reglas.tipo(n));
    Reglas.Operacion op = new Reglas.Operacion();
    assert Reglas.DEMORA == 1000 && op.iniciar() && !op.iniciar();
    op.terminar();
    assert !op.solicitar();
    assert op.iniciar() && op.solicitar() && !op.solicitar();
    op.terminar();
    assert !op.solicitado;
    boolean skipJni = Boolean.getBoolean("skip.jni");
    if (!skipJni) {
      System.load(Paths
              .get(System.getenv().getOrDefault("CARPETAS_PRUEBAS", "."),
                  "build/lib/arm64-v8a/libcarpetas.so")
              .toAbsolutePath()
              .toString());
    }
    Path temp = Files.createTempDirectory(
        Paths.get(System.getenv().getOrDefault("CARPETAS_PRUEBAS", "."), "tmp").toAbsolutePath(),
        "jni");
    Path file = Files.createFile(temp.resolve("café📁.txt"));
    try {
      java.io.File papelera = temp.resolve("papelera").toFile();
      java.io.File dst = Papelera.preparar(papelera, file.toFile());
      Files.move(file, dst.toPath());
      assert Papelera.original(dst).equals(file.toFile());
      Files.move(dst.toPath(), Papelera.original(dst).toPath());
      Papelera.limpiar(dst);
      Files.delete(papelera.toPath().resolve(".nomedia"));
      Files.delete(papelera.toPath());
      for (String vol : new String[] {"interno", "sd"}) {
        Path root = Files.createDirectory(temp.resolve(vol));
        Path source = Files.createDirectory(root.resolve("padre")).resolve("dato");
        Files.createFile(source);
        java.io.File bin = Papelera.raiz(
            java.util.Arrays.asList(temp.resolve("otro").toFile(), root.toFile()), source.toFile());
        assert bin.toPath().equals(root.resolve(Papelera.NOMBRE));
        java.io.File item = Papelera.preparar(bin, source.toFile());
        Papelera.limpiar(item);
        assert !item.getParentFile().getParentFile().exists();
        item = Papelera.preparar(bin, source.toFile());
        assert Files.size(item.toPath().getParent().getParent().resolve("fecha")) > 0;
        Files.move(source, item.toPath());
        Files.delete(source.getParent());
        Files.move(item.toPath(), Papelera.original(item).toPath());
        Papelera.limpiar(item);
        Files.delete(source);
        Files.delete(source.getParent());
        Files.delete(bin.toPath().resolve(".nomedia"));
        Files.delete(bin.toPath());
        Files.delete(root);
      }
      if (skipJni) {
        System.out.println("Reglas y Papelera correctos (JNI omitido en host no Android)");
      } else {
        control(0);
        String request = "[\"search\",\"" + temp + "\",\"CAFÉ\",\"\"]";
        String answer =
            new String(run(request.getBytes(StandardCharsets.UTF_8)), StandardCharsets.UTF_8);
        assert answer.contains("café📁.txt") : answer;
        control(1);
        assert new String(run(request.getBytes())).contains("cancelada");
        control(3);
        String live = request.replace("search", "searchLive");
        assert new String(run(live.getBytes(StandardCharsets.UTF_8)), StandardCharsets.UTF_8)
            .contains("café📁.txt");
        assert new String(run(request.getBytes())).contains("cancelada");
        System.out.println("Reglas y JNI correctos");
      }
    } finally {
      Files.delete(file);
      Files.delete(temp);
    }
  }
}
