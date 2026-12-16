_Static_assert(sizeof(double) == sizeof(uint64_t), "binary64 Float required");

static uint64_t float_bits(double value) {
    uint64_t bits;
    memcpy(&bits, &value, sizeof(bits));
    return bits;
}

static double float_value(uint64_t bits) {
    double value;
    memcpy(&value, &bits, sizeof(value));
    return value;
}
