// Fixed storage codecs. No retained pointers, network access or allocation.

static size_t Encoding_number(void *ctx, uint8_t b) { return b; }
static uint8_t Encoding_low(void *ctx, size_t n) { return (uint8_t)n; }
static size_t Encoding_big(void *ctx, Bytes data) {
  if (data.len > sizeof(size_t))
    return SIZE_MAX;
  size_t n = 0;
  for (size_t i = 0; i < data.len; i++)
    n = (n << 8) | data.data[i];
  return n;
}
static _Bool Encoding_put(void *ctx, Array dest, size_t n) {
  if (dest.len > sizeof n || (dest.len < sizeof n && (n >> (dest.len * 8))))
    return 0;
  for (size_t i = dest.len; i; i--) {
    dest.data[i - 1] = (uint8_t)n;
    n >>= 8;
  }
  return 1;
}
static _Bool Encoding_xorCycle(void *ctx, Array dest, Bytes key) {
  if (!key.len)
    return 0;
  for (size_t i = 0; i < dest.len; i++)
    dest.data[i] ^= key.data[i % key.len];
  return 1;
}
static _Bool Encoding_equal(void *ctx, Bytes a, Bytes b) {
  return a.len == b.len && (!a.len || !memcmp(a.data, b.data, a.len));
}
static uint8_t lowercase(uint8_t c) {
  return c >= 'A' && c <= 'Z' ? c + 32 : c;
}
static _Bool Encoding_equalAscii(void *ctx, Bytes a, Bytes b) {
  if (a.len != b.len)
    return 0;
  for (size_t i = 0; i < a.len; i++)
    if (lowercase(a.data[i]) != lowercase(b.data[i]))
      return 0;
  return 1;
}
static _Bool Encoding_copyBytes(void *ctx, Array dest, Bytes data) {
  if (dest.len < data.len)
    return 0;
  if (data.len)
    memmove(dest.data, data.data, data.len);
  return 1;
}
static _Bool Encoding_utf8(void *ctx, Bytes data) {
  return validate_utf8(data).error == 0;
}
// SHA-1 is the specified WebSocket upgrade transform. Process two
// borrowed parts and the padding without materializing a joined input.
static uint32_t rol32(uint32_t x, unsigned n) {
  return (x << n) | (x >> (32 - n));
}
static _Bool Encoding_sha1(void *ctx, Bytes a, Bytes b, Array dest) {
  if (dest.len < 20 || a.len > UINT32_MAX || b.len > UINT32_MAX)
    return 0;
  uint64_t n = (uint64_t)a.len + b.len;
  uint64_t end = (n + 72) & ~UINT64_C(63);
  uint32_t h[5] = {0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476, 0xc3d2e1f0};
  for (uint64_t at = 0; at < end; at += 64) {
    uint32_t w[80] = {0};
    for (unsigned j = 0; j < 64; j++) {
      uint64_t i = at + j;
      uint8_t x = i < a.len      ? a.data[i]
                  : i < n        ? b.data[i - a.len]
                  : i == n       ? 0x80
                  : i >= end - 8 ? (uint8_t)((n * 8) >> (8 * (end - 1 - i)))
                                 : 0;
      w[j / 4] = (w[j / 4] << 8) | x;
    }
    for (unsigned i = 16; i < 80; i++)
      w[i] = rol32(w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16], 1);
    uint32_t v = h[0], x = h[1], y = h[2], z = h[3], u = h[4];
    for (unsigned i = 0; i < 80; i++) {
      uint32_t f = i < 20              ? (x & y) | (~x & z)
                   : i >= 40 && i < 60 ? (x & y) | (x & z) | (y & z)
                                       : x ^ y ^ z;
      uint32_t k = i < 20   ? 0x5a827999
                   : i < 40 ? 0x6ed9eba1
                   : i < 60 ? 0x8f1bbcdc
                            : 0xca62c1d6;
      uint32_t t = rol32(v, 5) + f + u + k + w[i];
      u = z;
      z = y;
      y = rol32(x, 30);
      x = v;
      v = t;
    }
    h[0] += v;
    h[1] += x;
    h[2] += y;
    h[3] += z;
    h[4] += u;
  }
  for (unsigned i = 0; i < 20; i++)
    dest.data[i] = (uint8_t)(h[i / 4] >> (24 - 8 * (i % 4)));
  return 1;
}
static _Bool Encoding_base64(void *ctx, Bytes src, Array dest) {
  static const char digits[] =
      "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
  if (src.len > SIZE_MAX - 2 || (src.len + 2) / 3 > dest.len / 4)
    return 0;
  size_t k = 0;
  for (size_t i = 0; i < src.len; i += 3) {
    uint32_t v = (uint32_t)src.data[i] << 16;
    if (i + 1 < src.len)
      v |= (uint32_t)src.data[i + 1] << 8;
    if (i + 2 < src.len)
      v |= src.data[i + 2];
    dest.data[k++] = digits[v >> 18];
    dest.data[k++] = digits[v >> 12 & 63];
    dest.data[k++] = i + 1 < src.len ? digits[v >> 6 & 63] : '=';
    dest.data[k++] = i + 2 < src.len ? digits[v & 63] : '=';
  }
  return 1;
}
