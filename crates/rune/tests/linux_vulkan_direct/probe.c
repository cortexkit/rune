#include <stdio.h>
#include <stdlib.h>

__attribute__((constructor)) static void mark_library_open(void) {
    const char *path = getenv("RUNE_TEST_LIBRARY_PROBE");
    if (path) {
        FILE *file = fopen(path, "a");
        if (file) {
            fputs("opened\n", file);
            fclose(file);
        }
    }
}
