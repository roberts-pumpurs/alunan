// The virtual board has five fixed, aligned 32-bit registers. The emulator
// delivers a pending line at explicit sampling points, without preemption.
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
  REG32(0x40000014) = 1;
  return 0;
}
static _Bool LineConfigure_pending(void *ctx) { return REG32(0x40000018) != 0; }
static uint8_t LineConfigure_disable(void *ctx) {
  REG32(0x40000014) = 0;
  __asm__ volatile("dsb" ::: "memory");
  return 0;
}
