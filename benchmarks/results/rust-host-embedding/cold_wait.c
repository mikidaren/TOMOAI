// Linux-only measurement shim. Fork after this tiny process is exec'd,
// not directly from the memory-holding Python parent. Child wait4 still
// measures fork-before-exec startup, with this minimal launcher RSS floor.
#define _GNU_SOURCE
#include <errno.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/resource.h>
#include <sys/types.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>
static int64_t ns(struct timespec t) {
    return (int64_t)t.tv_sec * 1000000000LL + (int64_t)t.tv_nsec;
}
int main(int argc, char **argv) {
    if (argc < 2) return 125;
    struct timespec start, end;
    if (clock_gettime(CLOCK_MONOTONIC, &start)) return 125;
    pid_t pid = fork();
    if (pid < 0) return 125;
    if (pid == 0) { execv(argv[1], argv + 1); _exit(127); }
    int status; struct rusage use;
    while (wait4(pid, &status, 0, &use) < 0) {
        if (errno != EINTR) return 125;
    }
    if (clock_gettime(CLOCK_MONOTONIC, &end)) return 125;
    fprintf(stderr, "tomoai_cold_wait %ld %lld %ld\n", (long)pid,
            (long long)(ns(end)-ns(start)), use.ru_maxrss);
    return WIFEXITED(status) ? WEXITSTATUS(status) : 128 + WTERMSIG(status);
}
