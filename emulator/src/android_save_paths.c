/* SPDX-License-Identifier: MPL-2.0 */
#include <jni.h>
#include <stdint.h>

// Called only with the byte[] parameters of NativeSaveCheck.verify.
int32_t hi_read_android_path(JNIEnv *env, jbyteArray value, uint8_t *dest, int32_t capacity) {
    if (!value || (*env)->ExceptionCheck(env)) return -1;
    jsize n = (*env)->GetArrayLength(env, value);
    if (n <= 0 || n > capacity) return -1;
    (*env)->GetByteArrayRegion(env, value, 0, n, (jbyte *)dest);
    return (*env)->ExceptionCheck(env) ? -1 : n;
}
