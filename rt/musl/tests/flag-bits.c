/* Argument bits a call does not define: what Linux (v7.0, x86-64) does with each. mmap ignores every protection
 * bit but read, write and execute; mprotect answers EINVAL for one outside read, write, execute and PROT_SEM,
 * after the grow bits, the alignment, a zero length and a wrapping length; open and openat drop flags outside
 * VALID_OPEN_FLAGS; fcntl answers EINVAL for a command it does not know and F_SETFL keeps only O_APPEND and
 * O_NONBLOCK of the bits checked here; newfstatat answers EINVAL for a flag outside its five before the name's
 * copy error is reported; unlinkat answers EINVAL for a flag but AT_REMOVEDIR before it reads the name.
 *
 * argv[1] selects a case: "protections" (mmap, mprotect), "open-flags" (open, openat, fcntl), "path-flags"
 * (newfstatat, unlinkat) or "agree" (all three). Optional argv[2] is the end of device memory; natively,
 * partial_edge maps a read/write page followed by a PROT_NONE guard page. */
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <unistd.h>

#ifndef PROT_SEM
#define PROT_SEM 0x8
#endif
/* Open flags outside Linux's VALID_OPEN_FLAGS on x86-64. */
#define OPEN_UNKNOWN (04 | 010 | 020 | 040 | 040000000 | 0100000000 | 0x40000000)
/* __O_SYNC: O_SYNC without O_DSYNC. */
#define SYNC_ONLY (O_SYNC & ~O_DSYNC)

static char *partial_edge(int argc, char **argv)
{
    if (argc >= 3) return (char *)(uintptr_t)strtoull(argv[2], NULL, 10);
    char *pages = mmap(NULL, 8192, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    if (pages == MAP_FAILED) _exit(99);
    if (mprotect(pages + 4096, 4096, PROT_NONE) != 0) _exit(98);
    return pages + 4096;
}

static void report(const char *label, long ret, int err)
{
    printf("%s: ret=%ld errno=%d\n", label, ret, err);
}

/* Maps two read/write pages with protection `prot` and reports whether the call succeeded. */
static char *map(const char *label, unsigned long prot)
{
    errno = 0;
    long r = syscall(SYS_mmap, 0l, 8192l, prot, (long)(MAP_PRIVATE | MAP_ANONYMOUS), -1l, 0l);
    int ok = r != -1;
    printf("%s: ok=%d errno=%d\n", label, ok, errno);
    return ok ? (char *)r : 0;
}

static void protections(void)
{
    char *m = map("mmap-rw-sem", PROT_READ | PROT_WRITE | PROT_SEM);
    if (m) { m[0] = 'a'; m[4096] = 'b'; printf("mmap-rw-sem bytes=%c%c\n", m[0], m[4096]); }
    char *n = map("mmap-rw-0x10", PROT_READ | PROT_WRITE | 0x10);
    if (n) { n[1] = 'c'; printf("mmap-rw-0x10 byte=%c\n", n[1]); }
    char *o = map("mmap-rw-high", PROT_READ | PROT_WRITE | 0x80000000ul | 1ul << 40);
    if (o) { o[2] = 'd'; printf("mmap-rw-high byte=%c\n", o[2]); }
    char *p = map("mmap-rw-grows", PROT_READ | PROT_WRITE | PROT_GROWSDOWN | PROT_GROWSUP);
    if (p) { p[3] = 'e'; printf("mmap-rw-grows byte=%c\n", p[3]); }
    map("mmap-unknown-only", 0x10 | 0x100);
    if (!m) return;

    long r;
    const long rw = PROT_READ | PROT_WRITE;
    errno = 0; r = syscall(SYS_mprotect, m, 4096l, rw | 0x10); report("mprotect-0x10", r, errno);
    errno = 0; r = syscall(SYS_mprotect, m, 4096l, rw | 0x80000000l); report("mprotect-bit31", r, errno);
    errno = 0; r = syscall(SYS_mprotect, m, 4096l, rw | 1l << 40); report("mprotect-bit40", r, errno);
    errno = 0; r = syscall(SYS_mprotect, m, 4096l, rw | PROT_SEM); report("mprotect-sem", r, errno);
    errno = 0; r = syscall(SYS_mprotect, m, 4096l, rw | PROT_GROWSDOWN | PROT_GROWSUP); report("mprotect-both-grows", r, errno);
    errno = 0; r = syscall(SYS_mprotect, m, 0l, rw | PROT_GROWSDOWN | PROT_GROWSUP); report("mprotect-both-grows-len0", r, errno);
    errno = 0; r = syscall(SYS_mprotect, m + 1, 4096l, rw | PROT_GROWSDOWN | PROT_GROWSUP); report("mprotect-both-grows-unaligned", r, errno);
    errno = 0; r = syscall(SYS_mprotect, m, 4096l, rw | PROT_GROWSDOWN); report("mprotect-growsdown", r, errno);
    errno = 0; r = syscall(SYS_mprotect, m, 4096l, rw | PROT_GROWSUP); report("mprotect-growsup", r, errno);
    errno = 0; r = syscall(SYS_mprotect, m + 1, 4096l, rw | 0x10); report("mprotect-0x10-unaligned", r, errno);
    errno = 0; r = syscall(SYS_mprotect, m, 0l, rw | 0x10); report("mprotect-0x10-len0", r, errno);
    errno = 0; r = syscall(SYS_mprotect, m, -1l, rw | 0x10); report("mprotect-0x10-wrapping-len", r, errno);
    errno = 0; r = syscall(SYS_mprotect, m, -4096l, rw | 0x10); report("mprotect-0x10-len-past-top", r, errno);
    errno = 0; r = syscall(SYS_mprotect, m, 8192l, rw); report("mprotect-rw", r, errno);
    m[5] = 'f'; printf("after mprotect byte=%c\n", m[5]);
}

static void report_flags(const char *label, int fd)
{
    errno = 0;
    long r = syscall(SYS_fcntl, fd, F_GETFL);
    printf("%s: getfl=%#lo errno=%d\n", label, r, errno);
}

static void open_flags(void)
{
    long r;
    errno = 0; r = syscall(SYS_open, "flag_bits.file", O_CREAT | O_RDWR | O_TRUNC | OPEN_UNKNOWN, 0644); report("open-creat-unknown", r >= 0, errno);
    int fd = r;
    if (fd >= 0) report_flags("open-creat-unknown", fd);
    errno = 0; r = syscall(SYS_write, fd, "abcd", 4l); report("write", r, errno);
    errno = 0; r = syscall(SYS_open, "flag_bits.file", O_RDONLY | (int)0x80000000u); report("open-sign-bit", r >= 0, errno);
    if (r >= 0) report_flags("open-sign-bit", r);
    errno = 0; r = syscall(SYS_openat, AT_FDCWD, "flag_bits.file", O_WRONLY | O_APPEND | OPEN_UNKNOWN); report("openat-append-unknown", r >= 0, errno);
    if (r >= 0) report_flags("openat-append-unknown", r);
    errno = 0; r = syscall(SYS_open, "flag_bits.file", O_RDWR | SYNC_ONLY); report("open-sync-only", r >= 0, errno);
    if (r >= 0) report_flags("open-sync-only", r);
    errno = 0; r = syscall(SYS_open, "flag_bits.file", O_RDWR | O_DSYNC); report("open-dsync", r >= 0, errno);
    if (r >= 0) report_flags("open-dsync", r);
    errno = 0; r = syscall(SYS_open, "flag_bits.file", O_RDONLY | O_TRUNC | 020); report("open-trunc-unknown", r >= 0, errno);
    struct stat st;
    errno = 0; r = syscall(SYS_fstat, fd, &st); printf("size after trunc: ret=%ld size=%ld\n", r, (long)st.st_size);
    errno = 0; r = syscall(SYS_open, "flag_bits.missing", O_RDONLY | OPEN_UNKNOWN); report("open-missing-unknown", r, errno);
    errno = 0; r = syscall(SYS_open, "flag_bits.dir", O_WRONLY | OPEN_UNKNOWN); report("open-dir-write-unknown", r, errno);
    errno = 0; r = syscall(SYS_open, "flag_bits.new", O_CREAT | O_DIRECTORY | OPEN_UNKNOWN, 0644); report("open-creat-directory-unknown", r, errno);
    errno = 0; r = syscall(SYS_open, "flag_bits.file", O_RDONLY | O_EXCL | O_CREAT | 040, 0644); report("open-excl-unknown", r, errno);

    /* fcntl: F_SETFL keeps O_APPEND and O_NONBLOCK; unknown commands are EINVAL after the descriptor. */
    errno = 0; r = syscall(SYS_fcntl, fd, F_SETFL, (long)(O_APPEND | OPEN_UNKNOWN | (int)0x80000000u)); report("setfl-append-unknown", r, errno);
    report_flags("setfl-append-unknown", fd);
    errno = 0; r = syscall(SYS_fcntl, fd, F_SETFL, (long)(O_NONBLOCK | O_CREAT | O_EXCL | O_TRUNC | O_NOCTTY | O_CLOEXEC | O_DIRECTORY | O_NOFOLLOW));
    report("setfl-nonblock-creation-flags", r, errno);
    report_flags("setfl-nonblock-creation-flags", fd);
    errno = 0; r = syscall(SYS_fstat, fd, &st); printf("size after setfl: ret=%ld size=%ld\n", r, (long)st.st_size);
    errno = 0; r = syscall(SYS_fcntl, fd, F_SETFL, (long)(O_RDONLY | O_SYNC | O_DSYNC | O_LARGEFILE | O_PATH | O_TMPFILE)); report("setfl-ignored-valid", r, errno);
    report_flags("setfl-ignored-valid", fd);
    errno = 0; r = syscall(SYS_fcntl, fd, F_SETFL, 1l << 40 | O_APPEND); report("setfl-wide", r, errno);
    report_flags("setfl-wide", fd);
    static const long unknown_commands[] = {12, 13, 14, 18, 35, 39, 99, 1023, 1029, 1037, 1038, 1041, 0x7fffffff, 0x80000000l, 0xffffffffl};
    for (size_t i = 0; i < sizeof unknown_commands / sizeof *unknown_commands; ++i) {
        char label[32];
        snprintf(label, sizeof label, "fcntl-command-%ld", unknown_commands[i]);
        errno = 0; r = syscall(SYS_fcntl, fd, unknown_commands[i], 0l); report(label, r, errno);
    }
    errno = 0; r = syscall(SYS_fcntl, 999, 99l, 0l); report("fcntl-bad-fd-unknown-command", r, errno);
    errno = 0; r = syscall(SYS_fcntl, fd, F_GETFD); report("fcntl-getfd-after", r, errno);
}

static void path_flags(int argc, char **argv)
{
    struct stat st;
    long r;
    const char *low = (const char *)(uintptr_t)8;
    char *edge = partial_edge(argc, argv);
    static const int unknown_stat[] = {0x1, 0x80, 0x200, 0x400, 0x8000, 0x10000, (int)0x80000000u};
    for (size_t i = 0; i < sizeof unknown_stat / sizeof *unknown_stat; ++i) {
        char label[40];
        snprintf(label, sizeof label, "newfstatat-flag-%#x", unknown_stat[i]);
        errno = 0; r = syscall(SYS_newfstatat, AT_FDCWD, "flag_bits.file", &st, unknown_stat[i]); report(label, r, errno);
    }
    errno = 0; r = syscall(SYS_newfstatat, AT_FDCWD, "flag_bits.file", &st, AT_NO_AUTOMOUNT); report("newfstatat-no-automount", r, errno);
    printf("newfstatat-no-automount size=%ld\n", (long)st.st_size);
    errno = 0; r = syscall(SYS_newfstatat, AT_FDCWD, "flag_bits.file", &st, AT_STATX_FORCE_SYNC); report("newfstatat-force-sync", r, errno);
    errno = 0; r = syscall(SYS_newfstatat, AT_FDCWD, "flag_bits.file", &st, AT_STATX_DONT_SYNC); report("newfstatat-dont-sync", r, errno);
    errno = 0; r = syscall(SYS_newfstatat, AT_FDCWD, "flag_bits.dir", &st, AT_STATX_SYNC_TYPE | AT_NO_AUTOMOUNT | AT_SYMLINK_NOFOLLOW); report("newfstatat-all-accepted", r, errno);
    printf("newfstatat-all-accepted dir=%d\n", S_ISDIR(st.st_mode));
    errno = 0; r = syscall(SYS_newfstatat, AT_FDCWD, "flag_bits.missing", &st, AT_NO_AUTOMOUNT); report("newfstatat-missing-accepted", r, errno);
    /* The flag check comes before the name's copy error, the directory descriptor and the walk. */
    errno = 0; r = syscall(SYS_newfstatat, AT_FDCWD, low, &st, 0x400); report("newfstatat-low-name-unknown", r, errno);
    errno = 0; r = syscall(SYS_newfstatat, AT_FDCWD, "", &st, 0x400); report("newfstatat-empty-unknown", r, errno);
    errno = 0; r = syscall(SYS_newfstatat, AT_FDCWD, "flag_bits.missing", &st, 0x400); report("newfstatat-missing-unknown", r, errno);
    errno = 0; r = syscall(SYS_newfstatat, 999, "relative", &st, 0x400); report("newfstatat-bad-dirfd-unknown", r, errno);
    errno = 0; r = syscall(SYS_newfstatat, AT_FDCWD, "flag_bits.file", (void *)8, 0x400); report("newfstatat-low-output-unknown", r, errno);
    errno = 0; r = syscall(SYS_newfstatat, AT_FDCWD, edge, &st, 0x400); report("newfstatat-name-past-end-unknown", r, errno);

    static const int unknown_unlink[] = {0x1, 0x100, 0x400, 0x1000, 0x200 | 0x100, (int)0x80000000u};
    for (size_t i = 0; i < sizeof unknown_unlink / sizeof *unknown_unlink; ++i) {
        char label[40];
        snprintf(label, sizeof label, "unlinkat-flag-%#x", unknown_unlink[i]);
        errno = 0; r = syscall(SYS_unlinkat, AT_FDCWD, "flag_bits.file", unknown_unlink[i]); report(label, r, errno);
    }
    errno = 0; r = syscall(SYS_unlinkat, AT_FDCWD, "flag_bits.dir", AT_REMOVEDIR | 0x100); report("unlinkat-dir-unknown", r, errno);
    errno = 0; r = syscall(SYS_unlinkat, AT_FDCWD, low, 0x100); report("unlinkat-low-name-unknown", r, errno);
    errno = 0; r = syscall(SYS_unlinkat, 999, "relative", 0x100); report("unlinkat-bad-dirfd-unknown", r, errno);
    errno = 0; r = syscall(SYS_unlinkat, AT_FDCWD, edge, 0x100); report("unlinkat-name-past-end-unknown", r, errno);
    errno = 0; r = access("flag_bits.file", F_OK); report("file-still-there", r, errno);
    errno = 0; r = access("flag_bits.dir", F_OK); report("dir-still-there", r, errno);
    errno = 0; r = syscall(SYS_unlinkat, AT_FDCWD, "flag_bits.file", 0); report("unlinkat-file", r, errno);
    errno = 0; r = syscall(SYS_unlinkat, AT_FDCWD, "flag_bits.dir", AT_REMOVEDIR); report("unlinkat-dir", r, errno);
}

/* The names the cases create, removed without a row so that a run starts and ends with none of them. */
static void remove_leftovers(void)
{
    unlink("flag_bits.file");
    unlink("flag_bits.new");
    rmdir("flag_bits.dir");
}

int main(int argc, char **argv)
{
    if (argc < 2) return 2;
    const char *c = argv[1];
    int all = !strcmp(c, "agree");
    if (!all && strcmp(c, "protections") && strcmp(c, "open-flags") && strcmp(c, "path-flags")) return 2;
    umask(022); /* the device's, whatever the host's */
    remove_leftovers(); /* an interrupted run's */
    if (mkdir("flag_bits.dir", 0755)) return 90;
    if (all || !strcmp(c, "protections")) protections();
    if (all || !strcmp(c, "open-flags")) open_flags();
    if (!strcmp(c, "path-flags")) {
        int fd = open("flag_bits.file", O_CREAT | O_RDWR | O_TRUNC, 0644);
        if (fd < 0) return 91;
    }
    if (all || !strcmp(c, "path-flags")) path_flags(argc, argv);
    remove_leftovers(); /* path-flags removes both in its rows; the other cases leave them */
    return 0;
}
