#include <errno.h>
#include <jni.h>
#include <pty.h>
#include <signal.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/wait.h>
#include <unistd.h>

static struct winsize window_size(jint columns, jint rows) {
    struct winsize size = {0};
    size.ws_col = columns > 0 && columns <= 300 ? columns : 80;
    size.ws_row = rows > 0 && rows <= 120 ? rows : 24;
    return size;
}

JNIEXPORT jintArray JNICALL Java_dev_lightengine_preview_LightActivity_launch(
    JNIEnv *env, jclass activity, jstring executable, jint columns, jint rows) {
    (void)activity;
    jintArray result = (*env)->NewIntArray(env, 2);
    if (!result) return NULL;
    const char *path = (*env)->GetStringUTFChars(env, executable, NULL);
    if (!path) return NULL;
    int master;
    struct winsize size = window_size(columns, rows);
    char *const argv[] = {(char *)path, NULL};
    char *const environment[] = {"TERM=xterm-256color", "COLORTERM=truecolor", "PATH=/system/bin", NULL};
    pid_t child = forkpty(&master, NULL, NULL, &size);
    if (child == 0) {
        execve(path, argv, environment);
        static const char message[] = "Light Engine could not start.\r\n";
        (void)write(STDERR_FILENO, message, sizeof(message) - 1);
        _exit(126);
    }
    int failure = errno;
    (*env)->ReleaseStringUTFChars(env, executable, path);
    if (child < 0) {
        jclass exception = (*env)->FindClass(env, "java/io/IOException");
        if (exception) (*env)->ThrowNew(env, exception, strerror(failure));
        return NULL;
    }
    jint values[] = {child, master};
    (*env)->SetIntArrayRegion(env, result, 0, 2, values);
    return result;
}

JNIEXPORT void JNICALL Java_dev_lightengine_preview_LightActivity_resize(
    JNIEnv *env, jclass activity, jint fd, jint columns, jint rows) {
    (void)env;
    (void)activity;
    struct winsize size = window_size(columns, rows);
    (void)ioctl(fd, TIOCSWINSZ, &size);
}

JNIEXPORT void JNICALL Java_dev_lightengine_preview_LightActivity_hangup(
    JNIEnv *env, jclass activity, jint child) {
    (void)env;
    (void)activity;
    (void)kill(child, SIGHUP);
}

JNIEXPORT jint JNICALL Java_dev_lightengine_preview_LightActivity_waitForChild(
    JNIEnv *env, jclass activity, jint child) {
    (void)env;
    (void)activity;
    int status;
    pid_t result;
    do {
        result = waitpid(child, &status, 0);
    } while (result < 0 && errno == EINTR);
    if (result < 0) return 1;
    if (WIFEXITED(status)) return WEXITSTATUS(status);
    return WIFSIGNALED(status) ? 128 + WTERMSIG(status) : 1;
}
