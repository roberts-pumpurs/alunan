# /// script
# requires-python = ">=3.11"
# dependencies = ["pyelftools==0.32", "unicorn==2.1.4"]
# ///
"""Load the linked image exactly as the virtual board would."""
from pathlib import Path
import struct
import subprocess
import sys

from elftools.elf.elffile import ELFFile
from unicorn import (Uc, UC_ARCH_ARM, UC_MODE_THUMB, UC_MODE_MCLASS,
                     UC_HOOK_MEM_READ, UC_HOOK_MEM_WRITE, UC_MEM_READ)
from unicorn.arm_const import UC_ARM_REG_SP

FLASH, RAM, IO = 0x08000000, 0x20000000, 0x40000000
ALU = Path(sys.argv[1]).resolve() if len(sys.argv) > 1 else Path("../../target/debug/alunan")


def execute(image, code, events, pending):
    cpu = Uc(UC_ARCH_ARM, UC_MODE_THUMB | UC_MODE_MCLASS)
    cpu.mem_map(FLASH, 128 * 1024)
    cpu.mem_map(RAM, 32 * 1024)
    cpu.mem_write(RAM, b"\xa5" * 32768)
    cpu.mem_map(IO, 4096)
    with image.open("rb") as f:
        elf = ELFFile(f)
        assert elf.header.e_machine == "EM_ARM"
        for segment in elf.iter_segments():
            if segment.header.p_type == "PT_LOAD" and segment.header.p_filesz:
                addr = segment.header.p_paddr
                assert FLASH <= addr and addr + segment.header.p_filesz <= FLASH + 131072
                cpu.mem_write(addr, segment.data())
        stack, reset = struct.unpack("<II", cpu.mem_read(FLASH, 8))
        assert stack == RAM + 32768 and reset & 1 and reset == elf.header.e_entry
    cpu.reg_write(UC_ARM_REG_SP, stack)
    trace = []

    def memory(machine, access, addr, size, value, _):
        assert size == 4 and addr % 4 == 0
        offset = addr - IO
        if access == UC_MEM_READ:
            value = {0: code, 16: events, 24: pending}[offset]
            machine.mem_write(addr, struct.pack("<I", value))
            trace.append(("read", offset, value))
        else:
            trace.append(("write", offset, value))
            if offset == 28:
                machine.emu_stop()

    cpu.hook_add(UC_HOOK_MEM_READ | UC_HOOK_MEM_WRITE, memory, begin=IO, end=IO + 4095)
    cpu.emu_start(reset, FLASH + 131072, count=10000)
    assert trace[0:2] == [("write", 20, 1), ("read", 24, pending)], trace
    expected = []
    if pending:
        expected.append(("read", 16, events))
        if events & 2:
            expected.append(("write", 16, 2))
    expected.append(("write", 20, 0))
    if pending and events & 2:
        status = 2
    else:
        expected.append(("read", 0, code))
        status = int(code == 255)
        if not status:
            expected.append(("write", 4, int(code >= 30)))
    expected.append(("write", 28, status))
    assert trace[2:] == expected, trace


for target in ["wasm32-wasip2", "wasm32-wasip3"]:
    subprocess.run([ALU, "run", "--locked", "-p", "simulation", "--target", target], check=True)
    print(target, "command passed")
arm = "thumbv6m-none-eabi"
subprocess.run([ALU, "build", "--locked", "-p", "firmware", "--target", arm], check=True)
for sample in (0, 29, 30, 254, 255):
    for bits in range(4):
        for interrupt in (0, 1):
            execute(Path("target") / arm / "firmware/firmware", sample, bits, interrupt)
print("40 ARM runs matched the register sequence and command status")
