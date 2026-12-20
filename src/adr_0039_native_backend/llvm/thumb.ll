; Chip A is little-endian. ARM relocates the low half of the function slot.
%ChipOperation = type { i64, ptr, i32 }

@_stack_top = external global i8
@_data_load = external constant [0 x i8]
@_data_start = external global [0 x i8]
@_data_end = external global [0 x i8]
@_bss_start = external global [0 x i8]
@_bss_end = external global [0 x i8]

; Use the same stack-accounted routines for reset and lowered aggregate
; copies. Volatile stores prevent LLVM from folding a loop into a self-call.
@__aeabi_memcpy4 = alias void (ptr, ptr, i32), ptr @__aeabi_memcpy
@__aeabi_memcpy8 = alias void (ptr, ptr, i32), ptr @__aeabi_memcpy

define void @__aeabi_memcpy(ptr %dst, ptr %src, i32 %count) minsize nounwind {
entry:
  br label %test
test:
  %i = phi i32 [ 0, %entry ], [ %next, %copy ]
  %done = icmp eq i32 %i, %count
  br i1 %done, label %end, label %copy
copy:
  %from = getelementptr i8, ptr %src, i32 %i
  %to = getelementptr i8, ptr %dst, i32 %i
  %byte = load i8, ptr %from
  store volatile i8 %byte, ptr %to
  %next = add i32 %i, 1
  br label %test
end:
  ret void
}

@__aeabi_memclr4 = alias void (ptr, i32), ptr @__aeabi_memclr
@__aeabi_memclr8 = alias void (ptr, i32), ptr @__aeabi_memclr

define void @__aeabi_memclr(ptr %dst, i32 %count) minsize nounwind {
entry:
  br label %test
test:
  %i = phi i32 [ 0, %entry ], [ %next, %clear ]
  %done = icmp eq i32 %i, %count
  br i1 %done, label %end, label %clear
clear:
  %to = getelementptr i8, ptr %dst, i32 %i
  store volatile i8 0, ptr %to
  %next = add i32 %i, 1
  br label %test
end:
  ret void
}

define void @_start() noreturn nounwind {
  %out = alloca i64, align 8
  %data = sub i32 ptrtoint (ptr @_data_end to i32), ptrtoint (ptr @_data_start to i32)
  call void @__aeabi_memcpy(ptr @_data_start, ptr @_data_load, i32 %data)
  %bss = sub i32 ptrtoint (ptr @_bss_end to i32), ptrtoint (ptr @_bss_start to i32)
  call void @__aeabi_memclr(ptr @_bss_start, i32 %bss)
  call void @chip_command(ptr %out)
  %result = load i64, ptr %out
  %valid = icmp ult i64 %result, 256
  %code = trunc i64 %result to i32
  %status = select i1 %valid, i32 %code, i32 2
  store volatile i32 %status, ptr inttoptr (i32 u0x4000001C to ptr)
  br label %halt
halt:
  call void asm sideeffect "wfi", ""()
  br label %halt
}

; Each arbitration check ends the transaction on loss. ProbeStatus in
; library/sensor.alu numbers the three losses in bus order after Complete.
define internal void @ProbeWrite_request(ptr %out, ptr %context, ptr %port) {
write:
  store volatile i32 144, ptr inttoptr (i32 u0x40000020 to ptr)
  %s1 = load volatile i32, ptr inttoptr (i32 u0x40000024 to ptr)
  %lost1 = trunc i32 %s1 to i1
  br i1 %lost1, label %done, label %command
command:
  store volatile i32 1, ptr inttoptr (i32 u0x40000028 to ptr)
  %s2 = load volatile i32, ptr inttoptr (i32 u0x40000024 to ptr)
  %lost2 = trunc i32 %s2 to i1
  br i1 %lost2, label %done, label %read
read:
  store volatile i32 145, ptr inttoptr (i32 u0x40000020 to ptr)
  %s3 = load volatile i32, ptr inttoptr (i32 u0x40000024 to ptr)
  %lost3 = trunc i32 %s3 to i1
  br i1 %lost3, label %done, label %receive
receive:
  store volatile i32 1, ptr inttoptr (i32 u0x4000002C to ptr)
  br label %done
done:
  %status = phi i64 [ 1, %write ], [ 2, %command ], [ 3, %read ], [ 0, %receive ]
  store i64 %status, ptr %out
  ret void
}

define internal void @ProbeRead_sample(ptr %out, ptr %context, ptr %port) {
  %value = load volatile i32, ptr inttoptr (i32 u0x40000000 to ptr)
  %byte = and i32 %value, 255
  %sample = zext i32 %byte to i64
  store i64 %sample, ptr %out
  ret void
}

define internal void @LampWrite_set(ptr %out, ptr %context, ptr %lamp, ptr %on) {
  %value = load i32, ptr %on
  store volatile i32 %value, ptr inttoptr (i32 u0x40000004 to ptr)
  %status = load volatile i32, ptr inttoptr (i32 u0x40000008 to ptr)
  %fault = trunc i32 %status to i1
  %ok = xor i1 %fault, true
  %result = zext i1 %ok to i64
  store i64 %result, ptr %out
  ret void
}

define internal void @EventDma_capture(ptr %out, ptr %context, ptr %events, ptr %dest, ptr %cancel) {
entry:
  %length = getelementptr i64, ptr %dest, i32 1
  %len = load i64, ptr %length
  %single = icmp eq i64 %len, 1
  br i1 %single, label %start, label %done
start:
  %address = load i32, ptr %dest
  store volatile i32 %address, ptr inttoptr (i32 u0x40000030 to ptr)
  call void asm sideeffect "dmb", "~{memory}"()
  store volatile i32 1, ptr inttoptr (i32 u0x40000034 to ptr)
  %flag = load i64, ptr %cancel
  %requested = icmp ne i64 %flag, 0
  br i1 %requested, label %stop, label %wait
stop:
  store volatile i32 2, ptr inttoptr (i32 u0x40000034 to ptr)
  br label %wait
wait:
  ; Even after CANCEL the controller owns the byte until it acknowledges.
  %status = load volatile i32, ptr inttoptr (i32 u0x40000038 to ptr)
  %complete = icmp eq i32 %status, 1
  %cancelled = icmp eq i32 %status, 2
  %released = or i1 %complete, %cancelled
  br i1 %released, label %ack, label %wait
ack:
  call void asm sideeffect "dmb", "~{memory}"()
  %success = zext i1 %complete to i64
  br label %done
done:
  %result = phi i64 [ 0, %entry ], [ %success, %ack ]
  store i64 %result, ptr %out
  ret void
}

define internal void @EventsQuery_overrun(ptr %out, ptr %context, ptr %events) {
  %status = load volatile i32, ptr inttoptr (i32 u0x40000010 to ptr)
  %bit = and i32 %status, 2
  %set = icmp ne i32 %bit, 0
  %result = zext i1 %set to i64
  store i64 %result, ptr %out
  ret void
}

define internal void @OverrunAck_clear(ptr %out, ptr %context, ptr %events) {
  store volatile i32 2, ptr inttoptr (i32 u0x40000010 to ptr)
  call void asm sideeffect "dsb", "~{memory}"()
  store i64 0, ptr %out
  ret void
}

define internal void @LineConfigure_enable(ptr %out, ptr %context, ptr %line) {
  call void asm sideeffect "dmb", "~{memory}"()
  store volatile i32 1, ptr inttoptr (i32 u0x40000014 to ptr)
  call void asm sideeffect "dsb\0Aisb", "~{memory}"()
  store i64 0, ptr %out
  ret void
}

define internal void @LineConfigure_disable(ptr %out, ptr %context, ptr %line) {
  store volatile i32 0, ptr inttoptr (i32 u0x40000014 to ptr)
  call void asm sideeffect "dsb\0Aisb", "~{memory}"()
  store i64 0, ptr %out
  ret void
}

; The foreground owns all three pointers until IRQ0 is disabled.
@bound = internal global ptr null

define internal void @irq0() {
  %out = alloca i64, align 8
  %binding = load volatile ptr, ptr @bound
  %events = load ptr, ptr %binding
  %state.slot = getelementptr ptr, ptr %binding, i32 1
  %state = load ptr, ptr %state.slot
  %callback.slot = getelementptr ptr, ptr %binding, i32 2
  %callback = load ptr, ptr %callback.slot
  %context = load ptr, ptr %callback
  %method = getelementptr i64, ptr %callback, i32 1
  %invoke = load ptr, ptr %method
  call void %invoke(ptr %out, ptr %context, ptr %events, ptr %state)
  ret void
}

define internal void @chip_call(ptr %out, ptr %operation, ptr %arg) {
  %context = load ptr, ptr %operation
  %method = getelementptr i64, ptr %operation, i32 1
  %invoke = load ptr, ptr %method
  call void %invoke(ptr %out, ptr %context, ptr %arg)
  ret void
}

define internal void @withLine(ptr %out, ptr %line, ptr %events, ptr %state,
                               ptr %configure, ptr %onEvent, ptr %take) {
  %unit = alloca i64, align 8
  %binding = alloca [3 x ptr]
  store ptr %events, ptr %binding
  %state.slot = getelementptr ptr, ptr %binding, i32 1
  ; The ISR borrows the bytes. Its copy of the slice descriptor cannot
  ; replace the caller's pointer or length across the interrupt barrier.
  %borrow = alloca [2 x i64], align 8
  call void @llvm.memcpy.p0.p0.i64(ptr %borrow, ptr %state, i64 16, i1 false)
  store ptr %borrow, ptr %state.slot
  %callback.slot = getelementptr ptr, ptr %binding, i32 2
  store ptr %onEvent, ptr %callback.slot
  store volatile ptr %binding, ptr @bound
  call void @chip_call(ptr %unit, ptr %configure, ptr %line)
  call void asm sideeffect "nop\0Anop", "~{memory}"()
  %disable = getelementptr %ChipOperation, ptr %configure, i32 1
  call void @chip_call(ptr %unit, ptr %disable, ptr %line)
  store volatile ptr null, ptr @bound
  call void @chip_call(ptr %out, ptr %take, ptr %state)
  ret void
}
