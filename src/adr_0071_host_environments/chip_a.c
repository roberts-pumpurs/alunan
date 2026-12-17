#define REG32(addr) (*(volatile uint32_t *)(uintptr_t)(addr))
// The virtual controller has one fixed endpoint at seven-bit address 0x48.
// The receive command latches a byte until the next successful transaction.
#ifdef ALU_SENSOR
static uint8_t ProbeWrite_request(void *ctx, SensorPort *port) {
  REG32(0x40000020) = 0x90; // START, address + write
  if (REG32(0x40000024) & 1)
    return ProbeStatus_LostWriteAddress;
  REG32(0x40000028) = 1; // identification register
  if (REG32(0x40000024) & 1)
    return ProbeStatus_LostCommand;
  REG32(0x40000020) = 0x91; // repeated START, address + read
  if (REG32(0x40000024) & 1)
    return ProbeStatus_LostReadAddress;
  REG32(0x4000002c) = 1; // receive one byte, NACK, STOP
  return ProbeStatus_Complete;
}
static uint8_t ProbeRead_sample(void *ctx, SensorPort *port) {
  return (uint8_t)REG32(0x40000000);
}
#endif
#ifdef ALU_LAMP
static _Bool LampWrite_set(void *ctx, Lamp *lamp, _Bool on) {
  REG32(0x40000004) = on;
  return (REG32(0x40000008) & 1) == 0;
}
#endif
#ifdef ALU_EVENTS
static _Bool EventDma_capture(void *ctx, Events *events, Array dest, _Bool cancel) {
  if (dest.len != 1)
    return 0;
  enum { START = 1, CANCEL = 2 };
  enum { COMPLETE = 1, CANCELLED = 2 };
  REG32(0x40000030) = (uintptr_t)dest.data;
  __asm__ volatile("dmb" ::: "memory");
  REG32(0x40000034) = START;
  if (cancel)
    REG32(0x40000034) = CANCEL;
  uint32_t status;
  do {
    status = REG32(0x40000038);
  } while (status != COMPLETE && status != CANCELLED);
  __asm__ volatile("dmb" ::: "memory");
  return status == COMPLETE;
}
static _Bool EventsQuery_overrun(void *ctx, const Events *events) {
  return (REG32(0x40000010) & 2) != 0;
}
static uint8_t OverrunAck_clear(void *ctx, Events *events) {
  REG32(0x40000010) = 2;
  __asm__ volatile("dsb" ::: "memory");
  return 0;
}
#endif
#ifdef ALU_IRQ0
static uint8_t LineConfigure_enable(void *ctx, Irq0 *line) {
  __asm__ volatile("dmb" ::: "memory");
  REG32(0x40000014) = 1;
  __asm__ volatile("dsb\n isb" ::: "memory");
  return 0;
}
static uint8_t LineConfigure_disable(void *ctx, Irq0 *line) {
  REG32(0x40000014) = 0;
  __asm__ volatile("dsb\n isb" ::: "memory");
  return 0;
}
#endif

#ifdef ALU_IRQ
typedef struct {
  Events *events;
  Array state;
  void *context;
  uint8_t (*invoke)(void *, Events *, Array);
} Binding;
// Only IRQ0 can enter this image. The controller serializes delivery and
// masks it at reset. The caller waits for disable before retiring the loan.
static Binding *volatile bound;
static void irq0(void) {
  Binding *line = bound;
  line->invoke(line->context, line->events, line->state);
}
#endif
