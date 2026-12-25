package io.github.rustyfiles.android;
import android.content.*;
import android.database.*;
import android.net.Uri;
import android.os.ParcelFileDescriptor;
import android.webkit.MimeTypeMap;
import java.io.*;
import java.util.*;
public class Lectura extends ContentProvider {
  static Uri uri(File f) {
    return new Uri.Builder()
        .scheme("content")
        .authority("io.github.rustyfiles.android.archivo")
        .appendPath(f.getAbsolutePath())
        .appendPath(f.getName())
        .build();
  }
  static String tipo(File f) {
    String n = f.getName();
    String t = MimeTypeMap.getSingleton().getMimeTypeFromExtension(
        n.substring(n.lastIndexOf('.') + 1).toLowerCase(Locale.ROOT));
    return t == null ? "application/octet-stream" : t;
  }
  File file(Uri u) {
    return new File(u.getPathSegments().get(0));
  }
  public boolean onCreate() {
    return true;
  }
  public String getType(Uri u) {
    return tipo(file(u));
  }
  public ParcelFileDescriptor openFile(Uri u, String mode) throws FileNotFoundException {
    File f = file(u);
    try {
      if (!mode.equals("r") || !f.isFile() || !f.getCanonicalFile().equals(f)
          || !f.getPath().startsWith("/storage/") || Reglas.bloqueado(f.getPath()))
        throw new IOException();
    } catch (IOException e) {
      throw new FileNotFoundException();
    }
    return ParcelFileDescriptor.open(f, ParcelFileDescriptor.MODE_READ_ONLY);
  }
  public Cursor query(Uri u, String[] cols, String s, String[] args, String order) {
    File f = file(u);
    MatrixCursor c =
        new MatrixCursor(cols == null ? new String[] {"_display_name", "_size"} : cols);
    MatrixCursor.RowBuilder r = c.newRow();
    for (String key : c.getColumnNames())
      r.add(key.equals("_size")             ? Long.valueOf(f.length())
              : key.equals("_display_name") ? f.getName()
                                            : null);
    return c;
  }
  public Uri insert(Uri u, ContentValues v) {
    throw new UnsupportedOperationException();
  }
  public int update(Uri u, ContentValues v, String s, String[] a) {
    throw new UnsupportedOperationException();
  }
  public int delete(Uri u, String s, String[] a) {
    throw new UnsupportedOperationException();
  }
}
