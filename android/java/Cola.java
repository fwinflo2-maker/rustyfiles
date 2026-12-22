package io.github.rustyfiles.android;
import java.util.*;
import java.util.concurrent.*;
import java.util.function.*;

// Keep each consumer's request alive until it finishes or its view leaves the screen.
class Cola<S, T> {
  interface Trabajo<S, T> {
    T cargar(S signal) throws Exception;
  }
  final Supplier<S> crear;
  final Consumer<S> cancelar;
  final Map<String, Pedido> activos = new HashMap<>();
  final ThreadPoolExecutor pool;
  long turno;
  class Pedido implements Runnable, Comparable<Pedido> {
    final String clave;
    final Trabajo<S, T> trabajo;
    final S signal = crear.get();
    final Map<Object, Consumer<T>> destinos = new IdentityHashMap<>();
    boolean previo, cancelado, iniciado;
    long orden = ++turno;
    Pedido(String k, boolean p, Trabajo<S, T> t) {
      clave = k;
      previo = p;
      trabajo = t;
    }
    public int compareTo(Pedido otro) {
      return previo == otro.previo ? Long.compare(otro.orden, orden)
                                   : Boolean.compare(previo, otro.previo);
    }
    public void run() {
      synchronized (Cola.this) {
        if (cancelado)
          return;
        iniciado = true;
      }
      T valor = null;
      try {
        valor = trabajo.cargar(signal);
      } catch (Exception | OutOfMemoryError ignored) {
      }
      List<Consumer<T>> lista;
      synchronized (Cola.this) {
        activos.remove(clave);
        if (cancelado) {
          if (!destinos.isEmpty()) {
            Pedido siguiente = new Pedido(clave, previo, trabajo);
            siguiente.destinos.putAll(destinos);
            iniciar(siguiente);
          }
          return;
        }
        lista = new ArrayList<>(destinos.values());
      }
      for (Consumer<T> destino : lista) destino.accept(valor);
    }
  }
  Cola(int n, Supplier<S> crear, Consumer<S> cancelar) {
    this.crear = crear;
    this.cancelar = cancelar;
    pool = new ThreadPoolExecutor(n, n, 0, TimeUnit.SECONDS, new PriorityBlockingQueue<>());
  }
  void iniciar(Pedido p) {
    activos.put(p.clave, p);
    pool.execute(p);
  }
  synchronized void pedir(
      String k, Object owner, boolean previo, Trabajo<S, T> t, Consumer<T> destino) {
    if (pool.isShutdown())
      return;
    Pedido p = activos.get(k);
    if (p == null) {
      p = new Pedido(k, previo, t);
      p.destinos.put(owner, destino);
      iniciar(p);
    } else {
      p.destinos.put(owner, destino);
      if (!p.iniciado && pool.remove(p)) {
        p.previo &= previo;
        p.orden = ++turno;
        pool.execute(p);
      }
    }
  }
  synchronized void quitar(Object owner) {
    Iterator<Pedido> it = activos.values().iterator();
    while (it.hasNext()) {
      Pedido p = it.next();
      if (p.destinos.remove(owner) != null && p.destinos.isEmpty()) {
        p.cancelado = true;
        if (p.iniciado)
          cancelar.accept(p.signal);
        else {
          pool.remove(p);
          it.remove();
        }
      }
    }
  }
  synchronized void cerrar() {
    for (Pedido p : activos.values()) {
      p.destinos.clear();
      p.cancelado = true;
      cancelar.accept(p.signal);
    }
    pool.shutdownNow();
    activos.clear();
  }
}
