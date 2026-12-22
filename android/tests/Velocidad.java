package io.github.rustyfiles.android;
import java.io.*;
import java.nio.file.*;
import java.util.*;
import java.util.concurrent.*;
import java.util.concurrent.atomic.*;

class Velocidad {
  static void esperar(CountDownLatch latch) throws Exception {
    if (!latch.await(5, TimeUnit.SECONDS))
      throw new AssertionError("Tiempo agotado");
  }
  static void cola() throws Exception {
    Cola<AtomicBoolean, String> q = new Cola<>(1, AtomicBoolean::new, s -> s.set(true));
    try {
      CountDownLatch inicio = new CountDownLatch(1), fin = new CountDownLatch(1),
                     entregas = new CountDownLatch(4);
      List<String> orden = new ArrayList<>();
      AtomicInteger veces = new AtomicInteger();
      Object destino = new Object();
      Cola.Trabajo<AtomicBoolean, String> carga = s -> {
        if (veces.incrementAndGet() == 1) {
          inicio.countDown();
          esperar(fin);
          if (!s.get())
            throw new AssertionError("Faltó cancelar");
        }
        return "a";
      };
      q.pedir("a", destino, false, carga, x -> orden.add("cancelada"));
      esperar(inicio);
      q.quitar(destino);
      q.pedir("a", destino, false, carga, x -> {
        orden.add(x);
        entregas.countDown();
      });
      q.pedir("b", destino, false, s -> "b", x -> {
        orden.add(x);
        entregas.countDown();
      });
      q.pedir("c", destino, false, s -> "c", x -> {
        orden.add(x);
        entregas.countDown();
      });
      q.pedir("d", destino, true, s -> "d", x -> {
        orden.add(x);
        entregas.countDown();
      });
      fin.countDown();
      esperar(entregas);
      assert orden.equals(Arrays.asList("a", "c", "b", "d")) : orden;
      assert veces.get() == 2;
      CountDownLatch gate = new CountDownLatch(1), dos = new CountDownLatch(2);
      AtomicInteger trabajos = new AtomicInteger();
      for (int i = 0; i < 2; i++)
        q.pedir("unica", new Object(), false, s -> {
          trabajos.incrementAndGet();
          esperar(gate);
          return "ok";
        }, x -> dos.countDown());
      gate.countDown();
      esperar(dos);
      assert trabajos.get() == 1;
    } finally {
      q.cerrar();
    }
  }
  static void disco() throws Exception {
    File dir = Files
                   .createTempDirectory(
                       Paths.get(System.getenv().getOrDefault("CARPETAS_PRUEBAS", "."), "tmp")
                           .toAbsolutePath(),
                       "disco")
                   .toFile();
    try {
      Disco d = new Disco(dir, 10);
      File a = d.archivo("vieja"), b = d.archivo("nueva");
      Files.write(a.toPath(), new byte[5]);
      assert a.setLastModified(100000);
      String k = Disco.clave(new Entrada(a, 0));
      assert a.setLastModified(200000);
      assert !k.equals(Disco.clave(new Entrada(a, 0)));
      Files.write(b.toPath(), new byte[6]);
      d.registrar(a);
      d.registrar(b);
      assert !a.exists() && b.exists() && d.total == 6;
    } finally {
      for (File f : dir.listFiles()) Files.delete(f.toPath());
      Files.delete(dir.toPath());
    }
  }
  public static void main(String[] args) throws Exception {
    cola();
    disco();
    System.out.println("Cola y disco correctos");
  }
}
