#define REG32(addr) (*(volatile uint32_t *)(uintptr_t)(addr))
static uint8_t ProbeRead_sample(void *ctx) {
  return (uint8_t)REG32(0x40000000);
}
static uint8_t LampWrite_set(void *ctx, _Bool on) {
  REG32(0x40000004) = on;
  return 0;
}
static _Bool EventsQuery_overrun(void *ctx) {
  return (REG32(0x40000010) & 2) != 0;
}
static uint8_t OverrunAck_clear(void *ctx) {
  REG32(0x40000010) = 2;
  __asm__ volatile("dsb" ::: "memory");
  return 0;
}
static uint8_t LineConfigure_enable(void *ctx) {
  __asm__ volatile("dmb" ::: "memory");
  REG32(0x40000014) = 1;
  __asm__ volatile("dsb\n isb" ::: "memory");
  return 0;
}
static uint8_t LineConfigure_disable(void *ctx) {
  REG32(0x40000014) = 0;
  __asm__ volatile("dsb\n isb" ::: "memory");
  return 0;
}

#ifdef ALU_IRQ
typedef struct {
  Array state;
  void *context;
  uint8_t (*invoke)(void *, Array);
} Binding;
// Only IRQ0 can enter this image. The controller serializes delivery and
// masks it at reset. The caller waits for disable before retiring the loan.
static Binding *volatile bound;
static void irq0(void) {
  Binding *line = bound;
  line->invoke(line->context, line->state);
}
#endif
