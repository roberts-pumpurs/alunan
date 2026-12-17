// Compile aggregate copies with the firmware's stack-size records. Volatile
// stores keep the optimizer from turning this loop into a call to itself.
__attribute__((minsize)) void __aeabi_memcpy(void *dst, const void *src, size_t count) {
  volatile uint8_t *out = dst;
  const uint8_t *in = src;
  for (size_t i = 0; i < count; ++i)
    out[i] = in[i];
}

extern unsigned char _stack_top, _data_load[], _data_start[], _data_end[],
    _bss_start[], _bss_end[];
__attribute__((noreturn)) void _start(void) {
  unsigned char *src = _data_load;
  for (volatile unsigned char *dst = _data_start; dst != _data_end; dst++)
    *dst = *src++;
  for (volatile unsigned char *dst = _bss_start; dst != _bss_end; dst++)
    *dst = 0;
  int status = command();
  REG32(0x4000001c) = (uint32_t)status;
  for (;;)
    __asm__ volatile("wfi");
}
__attribute__((used, section(".vectors"))) static const uintptr_t vectors[] = {
    (uintptr_t)&_stack_top, (uintptr_t)_start,
#ifdef ALU_IRQ
    [16] = (uintptr_t)irq0,
#endif
};
