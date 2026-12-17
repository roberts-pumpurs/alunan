#include "host_trace.h"

int main(int argc, char **argv) {
    assert(argc == 5);
    int mode = atoi(argv[2]);
    fail = atoi(argv[3]);
    broken_pipe = atoi(argv[4]);
    output.call = line;
    system_allocator.allocate = allocate_block;
    system_allocator.release = free_block;
    printf("trace %s", argv[1]);
    int status = run_program(mode + 1, argv);
    for (int i = 1; i <= requests; ++i) assert(!live[i]);
    printf(" %d\n", status);
}
