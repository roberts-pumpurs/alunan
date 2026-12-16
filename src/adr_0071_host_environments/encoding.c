// Fixed storage codecs. No retained pointers, network access or allocation.
#include <CommonCrypto/CommonDigest.h>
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
static _Bool Encoding_sha1(void *ctx, Bytes a, Bytes b, Array dest) {
  if (a.len > UINT32_MAX || b.len > UINT32_MAX ||
      dest.len < CC_SHA1_DIGEST_LENGTH)
    return 0;
  CC_SHA1_CTX state;
  return CC_SHA1_Init(&state) &&
         CC_SHA1_Update(&state, a.data, (CC_LONG)a.len) &&
         CC_SHA1_Update(&state, b.data, (CC_LONG)b.len) &&
         CC_SHA1_Final(dest.data, &state);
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
