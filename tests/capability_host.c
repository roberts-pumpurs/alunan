#include <stdio.h>
#include <assert.h>

typedef struct { int id, fail; } Destination;

static int deliver(void *context, Bytes key, Bytes data) {
    Destination *dest = context;
    assert(putchar('0' + dest->id) != EOF);
    assert(fwrite(key.data, 1, key.len, stdout) == key.len);
    assert(putchar(':') != EOF);
    assert(fwrite(data.data, 1, data.len, stdout) == data.len);
    assert(putchar('\n') != EOF);
    return dest->id == dest->fail;
}

int main(int argc, char **argv) {
    assert(argc == 4);
    int fail = atoi(argv[1]);
    Destination first = {1, fail}, second = {2, fail};
    Capability a = {&first, deliver}, b = {&second, deliver};
    return alunan_command(argc - 1, argv + 1, a, b);
}
