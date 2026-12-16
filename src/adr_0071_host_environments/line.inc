    Binding line = {v1, v2, s1.ctx0, s1.op0};
    bound = &line;
    s0.op0(s0.ctx0, v0);
    __asm__ volatile("nop\n nop" ::: "memory");
    s0.op1(s0.ctx1, v0);
    bound = NULL;
    return s2.op0(s2.ctx0, v2);
