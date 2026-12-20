# /// script
# requires-python = ">=3.11"
# dependencies = ["pyelftools==0.32", "unicorn==2.1.4"]
# ///
"""Load the linked image exactly as the virtual board would."""
import argparse
import os
import shutil
import struct
import subprocess
from pathlib import Path
from tempfile import TemporaryDirectory

from elftools.elf.elffile import ELFFile
from unicorn import (
    UC_ARCH_ARM,
    UC_HOOK_CODE,
    UC_HOOK_MEM_READ,
    UC_HOOK_MEM_WRITE,
    UC_MEM_READ,
    UC_MODE_MCLASS,
    UC_MODE_THUMB,
    Uc,
)
from unicorn.arm_const import UC_ARM_REG_LR, UC_ARM_REG_PC, UC_ARM_REG_SP

FLASH, RAM, IO = 0x08000000, 0x20000000, 0x40000000
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("alunan", nargs="?", type=Path, default=Path("../../target/debug/alunan"))
parser.add_argument("--backend", choices=["llvm", "mlir"], help="Run only the ARM checks with the selected backend.")
args = parser.parse_args()
ALU = args.alunan.resolve()
arm = "thumbv6m-none-eabi"
backend = ("--backend", args.backend) if args.backend else ()
arm_build = (ALU, "build", "--target", arm, *backend)


def check_layout(image):
    """Relink the same program with bad placements that still fit the linker script."""
    layout = Path(__file__).resolve().parents[2] / "src/adr_0071_host_environments/chip_a.ld"
    original = layout.read_text()
    cases = [
        (original.replace("LOADADDR(.data)", "LOADADDR(.data) + 4"), "data load disagrees"),
        (original.replace("_bss_start = .", "_bss_start = . + 4"), "BSS disagrees"),
        (original.replace(".bss (NOLOAD)", ".bss 0x20006000 (NOLOAD)")
                 .replace("_stack_top - 8K", "_stack_top - 4K"), "outside data RAM"),
        (original.replace(".text :", ".text 0x08020000 :")
                 .replace("128K", "256K"), "load outside flash"),
    ]
    with TemporaryDirectory() as temp:
        work = Path(temp)
        installed = work / "firmware"
        shutil.copyfile(image, installed)
        script = work / "zig"
        script.write_text("""#!/usr/bin/env python3
import os, sys
args = sys.argv[1:]
args[args.index("-T") + 1] = os.environ["TEST_LAYOUT"]
os.execv(os.environ["REAL_ZIG"], ["zig", *args])
""")
        script.chmod(0o755)
        env = dict(os.environ, PATH=temp + os.pathsep + os.environ["PATH"],
                   REAL_ZIG=shutil.which("zig"), TEST_LAYOUT=str(work / "test.ld"))
        for changed, expected in cases:
            (work / "test.ld").write_text(changed)
            result = subprocess.run(
                [*arm_build, "--locked", "-p", "firmware", "-o", installed],
                capture_output=True, text=True, env=env, check=False,
            )
            assert result.returncode and expected in result.stderr, result.stderr
            assert installed.read_bytes() == image.read_bytes()
    print("4 invalid linked layouts rejected before installation")


class EventDma:
    """Each status read advances the virtual transfer one step."""

    def __init__(self, cpu, slot, events, race):
        self.cpu = cpu
        self.slot = slot
        self.events = bytes([events])
        self.race = race
        self.dest = None
        self.pending = None
        cpu.hook_add(UC_HOOK_MEM_READ | UC_HOOK_MEM_WRITE, self.access, begin=slot, end=slot)

    def access(self, machine, access, addr, size, value, _):
        assert self.dest is None, "CPU accessed the DMA destination before acknowledgement"

    def write(self, offset, value):
        if offset == 48:
            assert self.dest is None and value == self.slot
            self.dest = value
        elif value == 1:  # START
            assert self.dest is not None and self.pending is None
            expected = b"\0" if self.race else b"\xff"
            assert self.cpu.mem_read(self.dest, 1) == expected, "missing initialization or reuse"
            self.pending = "running"
            if self.race == "late-cancel":
                self.cpu.mem_write(self.dest, self.events)
                self.pending = "complete"
        else:
            assert value == 2 and self.pending in ("running", "complete")
            if self.pending == "running":
                self.pending = "cancelling"

    def status(self):
        match self.pending:
            case "running":
                self.cpu.mem_write(self.dest, self.events)
                self.pending = "complete"
            case "cancelling":
                if self.race == "in-flight":
                    self.cpu.mem_write(self.dest, self.events)
                self.pending = "cancelled"
            case "complete" | "cancelled":
                result = 1 if self.pending == "complete" else 2
                self.dest = None
                self.pending = None
                self.race = None
                return result
            case _:
                raise AssertionError("DMA status without START")
        return 0


def emulate(image, code, events, injection, loss=0, lamp_fault=False, *, budget=10000, dma_race=None):
    cpu = Uc(UC_ARCH_ARM, UC_MODE_THUMB | UC_MODE_MCLASS)
    cpu.mem_map(FLASH, 128 * 1024)
    cpu.mem_map(RAM, 32 * 1024)
    cpu.mem_write(RAM, b"\xa5" * 32768)
    cpu.mem_map(IO, 4096)
    with image.open("rb") as f:
        elf = ELFFile(f)
        assert elf.header.e_machine == "EM_ARM"
        table = elf.get_section_by_name(".symtab")
        symbols = {sym.name: sym.entry.st_value for sym in table.iter_symbols()}
        for segment in elf.iter_segments():
            if segment.header.p_type == "PT_LOAD" and segment.header.p_filesz:
                addr = segment.header.p_paddr
                assert FLASH <= addr and addr + segment.header.p_filesz <= FLASH + 131072
                cpu.mem_write(addr, segment.data())
        stack, reset = struct.unpack("<II", cpu.mem_read(FLASH, 8))
        assert stack == RAM + 32768 and reset & 1 and reset == elf.header.e_entry
    cpu.reg_write(UC_ARM_REG_SP, stack)
    vector = struct.unpack("<I", cpu.mem_read(FLASH + 16 * 4, 4))[0]
    if "irq0" in symbols:
        assert vector == symbols["irq0"] and vector & 1 and FLASH <= vector < FLASH + 131072
    if dma_race:
        dma = EventDma(cpu, symbols["arrays"], events, dma_race)
    enabled = False
    takes = 0

    def binding():
        return struct.unpack("<I", cpu.mem_read(symbols["bound"], 4))[0]

    def read_state(machine, access, addr, size, value, _):
        nonlocal remaining, takes
        if enabled:
            return
        assert binding() == 0, "foreground reached state before teardown"
        takes += 1
        if injection == "during-take" and takes == 1:
            # Latch a fresh device event between the foreground load and clear.
            remaining |= 2

    if injection in ("during-take", "stale"):
        state = symbols["arrays"]
        cpu.hook_add(UC_HOOK_MEM_READ, read_state, begin=state, end=state)
    trace = []
    remaining = events
    delay = None
    delivered = 0
    phase = 0

    def memory(machine, access, addr, size, value, _):
        nonlocal remaining, delay, phase, enabled
        assert size == 4 and addr % 4 == 0
        offset = addr - IO
        if access == UC_MEM_READ:
            if dma_race and offset == 56:
                value = dma.status()
            elif offset == 36:
                phase += 1
                value = int(phase == loss)
            else:
                value = {0: code, 8: int(lamp_fault), 16: remaining}[offset]
            machine.mem_write(addr, struct.pack("<I", value))
            trace.append(("read", offset, value))
        else:
            trace.append(("write", offset, value))
            if dma_race and offset in (48, 52):
                dma.write(offset, value)
            if offset == 16:
                remaining &= ~value
            if offset == 20:
                assert value == int(not enabled)
                assert RAM <= binding() < RAM + 32768
                enabled = bool(value)
                delay = None
                if enabled and injection != "disabled":
                    delay = 3 if injection == "late" else 0
            if offset == 28:
                assert not enabled
                if "bound" in symbols:
                    assert binding() == 0, "stale IRQ context at return"
                machine.emu_stop()

    cpu.hook_add(UC_HOOK_MEM_READ | UC_HOOK_MEM_WRITE, memory, begin=IO, end=IO + 4095)
    def schedule(machine, address, size, _):
        nonlocal delay
        if delay == 0:
            machine.emu_stop()
        elif delay is not None:
            delay -= 1

    # Pause the foreground on an instruction boundary. Reserve space for
    # the basic exception frame and execute the linked vector on its stack.
    cpu.hook_add(UC_HOOK_CODE, schedule)
    foreground = reset
    while True:
        cpu.emu_start(foreground, FLASH + 131072, count=budget)
        if delay != 0:
            assert trace and trace[-1][:2] == ("write", 28), f"{image} did not exit within {budget} instructions"
            break
        assert enabled
        delay = None
        foreground = cpu.reg_read(UC_ARM_REG_PC) | 1
        context = cpu.context_save()
        irq_sp = (cpu.reg_read(UC_ARM_REG_SP) - 32) & ~7
        cpu.reg_write(UC_ARM_REG_SP, irq_sp)
        sentinel = FLASH + 131070
        cpu.reg_write(UC_ARM_REG_LR, sentinel | 1)
        cpu.emu_start(vector, sentinel, count=1000)
        assert cpu.reg_read(UC_ARM_REG_PC) == sentinel
        assert cpu.reg_read(UC_ARM_REG_SP) == irq_sp
        cpu.context_restore(context)
        delivered += 1
        if injection == "twice" and delivered == 1:
            delay = 1

    if injection in ("during-take", "stale"):
        assert takes == 2
    return trace, delivered, remaining


def execute(image, code, events, injection, loss=0, lamp_fault=False, retry=False):
    trace, delivered, remaining = emulate(image, code, events, injection, loss, lamp_fault)
    expected = [] if retry else [("write", 20, 1)]
    count = {"pending": 1, "late": 1, "twice": 2, "disabled": 0}[injection]
    assert delivered == count
    for i in range(count):
        expected.append(("read", 16, events if i == 0 else events & ~2))
        if events & 2 and not i:
            expected.append(("write", 16, 2))
    assert remaining == (events & ~2 if count else events)
    if not retry:
        expected.append(("write", 20, 0))
    if count and events & 2:
        status = 2
    else:
        # Address 0x48 for write, command 1, repeated START for read.
        for index, (register, byte) in enumerate([(32, 0x90), (40, 1), (32, 0x91)], 1):
            expected.append(("write", register, byte))
            expected.append(("read", 36, int(index == loss)))
            if index == loss:
                status = index if retry else 1
                break
        else:
            expected.append(("write", 44, 1))  # receive, NACK and STOP
            expected.append(("read", 0, code))
            status = int(code == 255)
            if not status:
                expected.append(("write", 4, int(code >= 30)))
                expected.append(("read", 8, int(lamp_fault)))
                if lamp_fault:
                    status = 3
    expected.append(("write", 28, status))
    assert trace == expected, (trace, expected)


def check_dma(work):
    source = Path("dma.alu").read_text()
    invalid = work / "invalid.alu"
    for target, changed, expected in [
        (arm, source.replace(" needs EventDma", ""), "EventDma.capture requires EventDma"),
        (arm, source.replace("Events, EventDma", "Events"), "explicit use of std::board::chipA::EventDma"),
        (arm, source.replace("slot, true", "slot, slot[0] == 0u8"), "`slot` is already borrowed"),
        ("wasm32-wasip2", source, "no binding for EventDma"),
    ]:
        invalid.write_text(changed)
        for command in ("check", "build", "run"):
            flags = backend if target == arm and command != "check" else ()
            result = subprocess.run(
                [ALU, command, "--target", target, *flags, invalid], text=True, capture_output=True
            )
            assert result.returncode and expected in result.stderr, result.stderr
    core = subprocess.check_output(
        [ALU, "explain", "--host", "--locked", "--target", arm, "-p", "simulation"], text=True
    )
    assert "provider " not in core and "EventDma" not in core, core
    image = work / "dma"
    subprocess.run([*arm_build, "dma.alu", "-o", image], check=True)
    for race, status in [("early-cancel", 1), ("in-flight", 2), ("late-cancel", 0)]:
        trace, _, _ = emulate(image, 0, 3, "disabled", dma_race=race)
        start = [("write", 48, trace[0][2]), ("write", 52, 1)]
        expected = start + [("write", 52, 2)]
        if race != "late-cancel":
            expected.append(("read", 56, 0))
        expected.append(("read", 56, 1 if race == "late-cancel" else 2))
        expected += start + [("read", 56, 0), ("read", 56, 1), ("write", 28, status)]
        assert trace == expected, (race, trace, expected)
    print("Linked ARM DMA released the same byte after early, in-flight and late cancellation")


if not args.backend:
    for target in ["wasm32-wasip2", "wasm32-wasip3"]:
        subprocess.run([ALU, "run", "--locked", "-p", "simulation", "--target", target], check=True)
        component = Path("target") / target / "simulation/simulation"
        wit = subprocess.check_output(["wasm-tools", "component", "wit", component], text=True)
        assert "import " not in wit, wit
        print(target, "command passed without imports")
subprocess.run([*arm_build, "--locked", "-p", "firmware"], check=True)
image = Path("target") / arm / "firmware/firmware"
check_layout(image)
with TemporaryDirectory() as work:
    check_dma(Path(work))
    hal = Path(work) / "hal"
    subprocess.run([*arm_build, "../../tests/library/board-hal.alu", "-o", hal], check=True)
    # The combined driver tests executed 11,686 foreground instructions with Zig 0.14.1.
    trace, _, _ = emulate(hal, 0, 0, "disabled", budget=20000)
    assert trace == [("write", 4, 1), ("read", 8, 0), ("write", 28, 0)], trace
    print("Linked ARM serial loopback, I2C and SPI transactions and PWM control loop reported success through the lamp")
    division = Path(work) / "division"
    subprocess.run([*arm_build, "../../tests/library/board-division.alu", "-o", division], check=True)
    for divisor, status in [(0, 2), (10, 0), (11, 3), (255, 3)]:
        trace, _, _ = emulate(division, divisor, 0, "disabled")
        assert trace[-1] == ("write", 28, status), trace
    print("Linked ARM arithmetic passed for 8, 32 and 64 bits")
for sample in (0, 29, 30, 254, 255):
    for bits in range(4):
        for interrupt in ("pending", "late", "twice", "disabled"):
            execute(image, sample, bits, interrupt)
for loss in (1, 2, 3):
    execute(image, 42, 0, "disabled", loss)
for sample in (29, 30, 255):
    execute(image, sample, 0, "pending", lamp_fault=True)
subprocess.run([*arm_build, "retry.alu"], check=True)
for loss in (1, 2, 3):
    execute(Path("target") / arm / "retry", 42, 0, "disabled", loss, retry=True)
subprocess.run([*arm_build, "rebind.alu"], check=True)
for injection in ("stale", "during-take"):
    trace, delivered, remaining = emulate(Path("target") / arm / "rebind", 0, 3, injection)
    assert delivered == 2 and remaining == 1
    pending = 3 if injection == "during-take" else 1
    expected = [
        ("write", 20, 1), ("read", 16, 3), ("write", 16, 2), ("write", 20, 0),
        ("read", 16, pending), ("write", 20, 1), ("read", 16, pending),
    ]
    if pending == 3:
        expected.append(("write", 16, 2))
    expected.extend([("write", 20, 0), ("read", 16, 1), ("write", 28, 0)])
    assert trace == expected, (trace, expected)
print("80 IRQ schedules, 3 arbitration losses, 3 retries, 3 lamp faults and 2 rebindings matched the ARM trace")
