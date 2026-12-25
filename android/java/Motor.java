package io.github.rustyfiles.android;
import java.io.*;
import java.nio.charset.StandardCharsets;
import org.json.*;
final class Motor {
  static {
    System.loadLibrary("carpetas");
  }
  static native long control(int cmd);
  private static native byte[] run(byte[] data);
  static Object call(String op, File src, String dest, String policy) throws Exception {
    JSONArray a = new JSONArray().put(op).put(src.getAbsolutePath()).put(dest).put(policy);
    byte[] result = run(a.toString().getBytes(StandardCharsets.UTF_8));
    if (result == null)
      throw new IOException("Fallo interno del motor");
    JSONObject obj = new JSONObject(new String(result, StandardCharsets.UTF_8));
    if (obj.has("error"))
      throw new IOException(obj.getString("error"));
    return obj.get("value");
  }
}
