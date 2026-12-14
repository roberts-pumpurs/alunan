#include <stddef.h>
#include <stdint.h>

uint32_t matches(const uint8_t *line, size_t n, const uint8_t *pattern, size_t m) {
    if (m > n) return 0;
    for (size_t start = 0; start <= n - m; ++start) {
        size_t i = 0;
        while (i < m && line[start + i] == pattern[i]) ++i;
        if (i == m) return 1;
    }
    return 0;
}
