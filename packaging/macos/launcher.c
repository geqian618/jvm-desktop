// macOS .app 启动器：为 Finder 启动的应用设置可写数据根，再 exec 真正的 GUI。
// 编译进 JVM Desktop.app/Contents/MacOS/JVM Desktop，作为 CFBundleExecutable。
#include <limits.h>
#include <mach-o/dyld.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

int main(int argc, char **argv) {
    (void)argc;

    char exe[PATH_MAX];
    uint32_t size = sizeof(exe);
    if (_NSGetExecutablePath(exe, &size) != 0) {
        return 1;
    }

    char *slash = strrchr(exe, '/');
    if (slash == NULL) {
        return 1;
    }
    *slash = '\0';

    if (getenv("JVM_HOME") == NULL) {
        const char *home = getenv("HOME");
        if (home != NULL) {
            char data_home[PATH_MAX];
            snprintf(data_home, sizeof(data_home),
                     "%s/Library/Application Support/JVM Desktop", home);
            setenv("JVM_HOME", data_home, 1);
        }
    }

    char binary[PATH_MAX];
    snprintf(binary, sizeof(binary), "%s/jvm-desktop-bin", exe);
    execv(binary, argv);
    return 1;
}
