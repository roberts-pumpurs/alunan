
// Validate each available byte before reporting a truncated sequence.
// The first continuation excludes overlong encodings, surrogates and
// values beyond U+10FFFF.
static TextResult validate_utf8(Bytes b) {
    for (size_t i = 0; i < b.len;) {
        size_t start = i;
        uint8_t c = b.data[i++];
        if (c < 0x80) continue;
        if (c < 0xC2 || c > 0xF4)
            return (TextResult){.error=UTF8_INVALID, .value=start};
        unsigned remaining = c < 0xE0 ? 1 : c < 0xF0 ? 2 : 3;
        uint8_t low = c == 0xE0 ? 0xA0 : c == 0xF0 ? 0x90 : 0x80;
        uint8_t high = c == 0xED ? 0x9F : c == 0xF4 ? 0x8F : 0xBF;
        while (remaining--) {
            if (i == b.len)
                return (TextResult){.error=UTF8_INCOMPLETE, .value=start};
            uint8_t x = b.data[i++];
            if (x < low || x > high)
                return (TextResult){.error=UTF8_INVALID, .value=start};
            low = 0x80;
            high = 0xBF;
        }
    }
    return (TextResult){.error=OK, .text=b};
}
