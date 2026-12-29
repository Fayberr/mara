// LD_PRELOAD shim for tools/memtrace: records every live heap allocation with its call stack and
// writes them to $MEMTRACE_OUT when the process gets SIGUSR2, together with the memory map so the
// addresses can be symbolized. Also counts all allocations since start.
#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <execinfo.h>
#include <pthread.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

extern void *__libc_malloc(size_t);
extern void *__libc_calloc(size_t, size_t);
extern void *__libc_realloc(void *, size_t);
extern void __libc_free(void *);
extern void *__libc_memalign(size_t, size_t);

#define DEPTH 24
#define SLOTS (1u << 20)

struct slot {
    void *ptr;
    size_t size;
    int depth;
    void *stack[DEPTH];
};

static struct slot *table;
static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
static __thread int busy;
static unsigned long long total_count, total_bytes, live_bytes, peak_bytes;

static unsigned hash(void *p) { return (unsigned)(((uintptr_t)p >> 4) * 2654435761u) & (SLOTS - 1); }

static void record(void *p, size_t n) {
    if (!p || !table || busy) return;
    busy = 1;
    void *stack[DEPTH];
    int depth = backtrace(stack, DEPTH);
    pthread_mutex_lock(&lock);
    total_count++;
    total_bytes += n;
    live_bytes += n;
    if (live_bytes > peak_bytes) peak_bytes = live_bytes;
    for (unsigned i = hash(p), k = 0; k < SLOTS; k++, i = (i + 1) & (SLOTS - 1)) {
        if (table[i].ptr == NULL || table[i].ptr == (void *)1) {
            table[i].ptr = p;
            table[i].size = n;
            table[i].depth = depth;
            memcpy(table[i].stack, stack, sizeof(void *) * depth);
            break;
        }
    }
    pthread_mutex_unlock(&lock);
    busy = 0;
}

static void forget(void *p) {
    if (!p || !table) return;
    pthread_mutex_lock(&lock);
    for (unsigned i = hash(p), k = 0; k < SLOTS && table[i].ptr; k++, i = (i + 1) & (SLOTS - 1)) {
        if (table[i].ptr == p) {
            live_bytes -= table[i].size;
            table[i].ptr = (void *)1; // tombstone
            break;
        }
    }
    pthread_mutex_unlock(&lock);
}

static void dump(int signo) {
    (void)signo;
    const char *path = getenv("MEMTRACE_OUT");
    if (!path) return;
    busy = 1;
    FILE *f = fopen(path, "w");
    if (f) {
        fprintf(f, "totals %llu %llu %llu %llu\n", total_count, total_bytes, live_bytes, peak_bytes);
        for (unsigned i = 0; i < SLOTS; i++) {
            if (table[i].ptr > (void *)1) {
                fprintf(f, "alloc %zu", table[i].size);
                for (int d = 0; d < table[i].depth; d++) fprintf(f, " %p", table[i].stack[d]);
                fputc('\n', f);
            }
        }
        FILE *maps = fopen("/proc/self/maps", "r");
        if (maps) {
            char line[1024];
            while (fgets(line, sizeof line, maps)) fprintf(f, "map %s", line);
            fclose(maps);
        }
        fclose(f);
    }
    busy = 0;
}

__attribute__((constructor)) static void setup(void) {
    busy = 1;
    table = __libc_calloc(SLOTS, sizeof *table);
    void *warm[2];
    backtrace(warm, 2); // loads the unwinder before the first traced allocation
    signal(SIGUSR2, dump);
    busy = 0;
}

void *malloc(size_t n) {
    void *p = __libc_malloc(n);
    record(p, n);
    return p;
}

void *calloc(size_t a, size_t b) {
    void *p = __libc_calloc(a, b);
    record(p, a * b);
    return p;
}

void *realloc(void *old, size_t n) {
    if (old && !busy) forget(old);
    void *p = __libc_realloc(old, n);
    record(p, n);
    return p;
}

void free(void *p) {
    if (!busy) forget(p);
    __libc_free(p);
}

void *memalign(size_t align, size_t n) {
    void *p = __libc_memalign(align, n);
    record(p, n);
    return p;
}

void *aligned_alloc(size_t align, size_t n) { return memalign(align, n); }

int posix_memalign(void **out, size_t align, size_t n) {
    void *p = memalign(align, n);
    if (!p && n) return ENOMEM;
    *out = p;
    return 0;
}
