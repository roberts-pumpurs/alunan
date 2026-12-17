//go:build entropy

#include <CommonCrypto/CommonRandom.h>
#include <dirent.h>
#include <dlfcn.h>
#include <fcntl.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/stat.h>
#include <openssl/core_names.h>
#include <openssl/err.h>
#include <openssl/proverr.h>
#include <openssl/rand.h>

#if OPENSSL_VERSION_MAJOR != 3 || OPENSSL_VERSION_MINOR != 5 || OPENSSL_VERSION_PATCH != 10 \
    || !defined(OPENSSL_RAND_SEED_GETRANDOM) || defined(OPENSSL_RAND_SEED_DEVRANDOM)
#error Expected OpenSSL 3.5.10 with --with-rand-seed=getrandom
#endif

// The Go runtime also uses libc before the test starts. Only guard
// direct calls on the client thread during seeding and the exchange.
static _Thread_local int watching;

void watch_client(int active) {
    watching = active;
}

int refuse, allowed, denied;

CCRNGStatus CCRandomGenerateBytes(void *bytes, size_t count) {
    if (watching && refuse) {
        denied++;
        return kCCRNGFailure;
    }
    CCRNGStatus (*generate)(void *, size_t) = dlsym(RTLD_NEXT, "CCRandomGenerateBytes");
    if (!generate || generate(bytes, count) != kCCSuccess)
        abort();
    if (watching)
        allowed++;
    return kCCSuccess;
}

// The first child DRBG created by SSL_CTX_new must draw from a ready
// primary whose next generate request requires fresh OS entropy.
int seed_primary(void) {
    EVP_RAND_CTX *primary = RAND_get0_primary(NULL);
    unsigned int interval = 1;
    OSSL_PARAM params[] = {
        OSSL_PARAM_uint(OSSL_DRBG_PARAM_RESEED_REQUESTS, &interval),
        OSSL_PARAM_END
    };
    return primary && EVP_RAND_get_state(primary) == EVP_RAND_STATE_READY
        && EVP_RAND_CTX_set_params(primary, params);
}

int reseed_failed(void) {
    unsigned long err;
    while ((err = ERR_get_error()) != 0)
        if (ERR_GET_LIB(err) == ERR_LIB_PROV && ERR_GET_REASON(err) == PROV_R_RESEED_ERROR)
            return 1;
    return 0;
}

static void *forward(const char *api, const char *path) {
    if (watching) {
        fprintf(stderr, "unexpected %s(%s)\n", api, path);
        _Exit(1);
    }
    return dlsym(RTLD_NEXT, api);
}

int open(const char *path, int flags, ...) {
    int mode = 0;
    if (flags & O_CREAT) {
        va_list args;
        va_start(args, flags);
        mode = va_arg(args, int);
        va_end(args);
    }
    int (*next)(const char *, int, ...) = forward("open", path);
    return next(path, flags, mode);
}

FILE *fopen(const char *path, const char *mode) {
    FILE *(*next)(const char *, const char *) = forward("fopen", path);
    return next(path, mode);
}

DIR *opendir(const char *path) {
    DIR *(*next)(const char *) = forward("opendir", path);
    return next(path);
}

int stat(const char *path, struct stat *st) {
    int (*next)(const char *, struct stat *) = forward("stat", path);
    return next(path, st);
}

int lstat(const char *path, struct stat *st) {
    int (*next)(const char *, struct stat *) = forward("lstat", path);
    return next(path, st);
}

int chmod(const char *path, mode_t mode) {
    int (*next)(const char *, mode_t) = forward("chmod", path);
    return next(path, mode);
}
