#include <jni.h>
#include <string.h>
extern char* operar(const void*, size_t);
extern void liberar(char*);
JNIEXPORT jbyteArray JNICALL
Java_io_github_rustyfiles_android_Motor_run(JNIEnv* env, jclass cls, jbyteArray input) {
  jsize n = (*env)->GetArrayLength(env, input);
  jbyte* data = (*env)->GetByteArrayElements(env, input, NULL);
  if (!data) return NULL;
  char* result = operar(data, n);
  (*env)->ReleaseByteArrayElements(env, input, data, JNI_ABORT);
  if (!result) return NULL;
  jsize len = strlen(result);
  jbyteArray out = (*env)->NewByteArray(env, len);
  if (out) (*env)->SetByteArrayRegion(env, out, 0, len, (jbyte*)result);
  liberar(result);
  return out;
}
extern jlong control_rust(JNIEnv*, jclass, jint);
JNIEXPORT jlong JNICALL Java_io_github_rustyfiles_android_Motor_control(JNIEnv* env,
                                                                        jclass cls,
                                                                        jint cmd) {
  return control_rust(env, cls, cmd);
}
