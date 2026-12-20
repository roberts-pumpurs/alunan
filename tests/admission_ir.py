"""Extract admission operations from the optimized, uninstrumented server."""

import platform
import re
import subprocess


def native_compiler():
    # Match the native backends in src/adr_0040_compiler_distribution.rs.
    if platform.system() == "Darwin":
        clang = subprocess.check_output(["xcrun", "--find", "clang"], text=True).strip()
        sdk = subprocess.check_output(
            ["xcrun", "--sdk", "macosx", "--show-sdk-path"], text=True
        ).strip()
        return [clang, "-isysroot", sdk, "-std=c11", "-O2"]
    return [
        "zig",
        "cc",
        "-target",
        f"{platform.machine()}-linux-gnu.2.28",
        "-D_GNU_SOURCE",
        "-pthread",
        "-std=c11",
        "-O2",
        "-g0",
        "-fno-sanitize=undefined",
    ]


def compile_ir(work, compiler, source):
    unit, output = work / "unit.c", work / "unit.ll"
    unit.write_text(source)
    subprocess.run([*compiler, unit, "-S", "-emit-llvm", "-o", output], check=True)
    return output.read_text()


def require(condition, message):
    if not condition:
        raise ValueError(message)


def match(line, pattern):
    result = re.fullmatch(pattern, line)
    if not result:
        raise ValueError(f"expected {pattern}, got {line}")
    return result.groups()


def function(lines, name):
    (start,) = (
        i
        for i, line in enumerate(lines)
        if line.startswith("define ") and f"@{name}(" in line
    )
    return lines[start + 1 : lines.index("}", start)]


class Flow:
    """Numbered LLVM blocks. Keep successor order, including both arms of a branch."""

    def __init__(self, lines):
        block = []
        self.blocks = {"entry": block}
        for line in lines:
            if line.endswith(":"):
                block = []
                self.blocks[line[:-1]] = block
            else:
                block.append(line)

        self.edges = {}
        for label, block in self.blocks.items():
            term = block[-1]
            if term == "]":
                (start,) = (
                    i for i, line in enumerate(block) if line.startswith("switch ")
                )
                term = " ".join(block[start:])
            require(
                term.startswith(("br ", "switch ", "ret ", "unreachable")),
                f"unknown terminator {term}",
            )
            self.edges[label] = re.findall(r"label %(\d+)", term)

    def definition(self, name):
        label = self.site(f"{name} = ")
        return next(
            line for line in self.blocks[label] if line.startswith(f"{name} = ")
        )

    def predecessors(self, target):
        return {label for label, edges in self.edges.items() if target in edges}

    def site(self, needle):
        (label,) = (
            name
            for name, block in self.blocks.items()
            for line in block
            if needle in line
        )
        return label

    def returns(self, guard, release, exit, ops):
        # The true and false successors determine which outcome returns capacity.
        require(set(self.edges[guard]) == {release, exit}, "wrong return successors")
        require(self.edges[release] == [exit], "return does not rejoin the dispatcher")
        require(
            self.predecessors(release) == {guard}, "unexpected entry to return block"
        )
        return tuple(ops if target == release else [] for target in self.edges[guard])

    def paths(self, parent, start, exit):
        """Every path to the join, with no side entries, cycles or other exits."""
        region = set()

        def visit(label, path):
            if label == exit:
                yield path
                return
            require(
                label not in path and self.edges[label],
                f"cycle or early exit at %{label}",
            )
            region.add(label)
            for target in set(self.edges[label]):
                yield from visit(target, path + [label])

        yield from visit(start, [])
        for label, targets in self.edges.items():
            if label not in region:
                incoming = region.intersection(targets)
                require(
                    incoming == ({start} if label == parent else set()),
                    f"unexpected edges from %{label} to {incoming}",
                )


GEP = r"getelementptr inbounds (?:nuw )?i8, ptr "
TASK = r"(%\d+) = getelementptr inbounds (?:nuw )?\[32 x %struct.Task\], ptr (%\d+), i64 0, i64 %\d+"
BRANCH = r"br i1 (%\d+), label %\d+, label %\d+"


def descriptor(block):
    task, array = match(block[-5], TASK)
    (ptr,) = match(block[-4], rf"(%\d+) = {GEP}{task}, i64 8")
    (fd,) = match(block[-3], rf"(%\d+) = load i32, ptr {ptr}, align \d+")
    (test,) = match(block[-1], BRANCH)
    match(block[-2], rf"{test} = icmp slt i32 {fd}, 0")
    return task, array, ptr


def closed(block, ptr):
    (fd,) = match(block[0], rf"(%\d+) = load i32, ptr {ptr}, align \d+")
    match(block[1], rf"store i32 -1, ptr {ptr}, align \d+")
    match(block[2], rf"%\d+ = (?:tail )?call i32 @close\(i32 {fd}\).*")


def descriptor_writes(flow, region):
    # The only unrelated i32 stores set errno or an on-stack socket option.
    local = r" = (?:alloca i32|(?:tail )?call ptr @__(?:error|errno_location)\()"
    for label in region:
        for i, line in enumerate(flow.blocks[label]):
            if line.startswith("store i32 "):
                (dest,) = match(line, r"store i32 \S+, ptr (%\d+), align \d+")
                if not re.search(local, flow.definition(dest)):
                    yield label, i


def setup(flow, cas, admit, exit, rollback):
    # The free-slot phi takes the scanned task only on its negative fd edge.
    prepare = flow.site("@prepare_task(")
    block = flow.blocks[prepare]
    status, slot = match(
        block[-3], r"(%\d+) = call fastcc i32 @prepare_task\(ptr (%\d+), .*"
    )
    (test,) = match(block[-1], BRANCH)
    match(block[-2], rf"{test} = icmp eq i32 {status}, 0")
    failed, started = flow.edges[prepare]
    select = flow.site(f"{slot} = phi ptr ")
    phi = flow.definition(slot)
    previous, candidate, scan = match(
        phi,
        rf"{slot} = phi ptr \[ (%\d+), %\d+ \], \[ (%\d+), %(\d+) \], \[ \1, %\d+ \]",
    )
    # The caller can cap admission below the provider's physical slot count.
    (occupied,) = flow.predecessors(scan)
    task, array, _ = descriptor(flow.blocks[occupied])
    (within,) = match(flow.blocks[scan][0], r"(%\d+) = icmp ugt i64 %1, %\d+")
    match(flow.blocks[scan][1], rf"{candidate} = select i1 {within}, ptr {task}, ptr {previous}")
    require(
        flow.edges[occupied][0] == scan and flow.edges[scan] == [select],
        "slot selected on occupied edge",
    )
    require("@tasks)" in flow.definition(array), "not the worker task array")
    prior = flow.definition(previous)
    match(prior, rf"{previous} = phi ptr \[ null, %\d+ \], \[ {slot}, %{select} \]")

    accept = flow.blocks[admit]
    (fd,) = match(accept[1], r"(%\d+) = call i32 @accept\(.*")
    (test,) = match(accept[-1], BRANCH)
    match(accept[-2], rf"{test} = icmp slt i32 {fd}, 0")
    refused, accepted = flow.edges[admit]
    rejected = flow.site(f"@close(i32 {fd})")

    # Adoption writes the accepted fd. Failed preparation must invalidate it again.
    (store,) = (
        i for i, line in enumerate(block) if line.startswith(f"store i32 {fd}, ")
    )
    (ptr,) = match(block[store - 1], rf"(%\d+) = {GEP}{slot}, i64 8")
    match(block[store], rf"store i32 {fd}, ptr {ptr}, align \d+")
    closed(flow.blocks[failed], ptr)

    release = flow.site(rollback)
    (guard,) = flow.predecessors(release)
    check = flow.blocks[guard]
    (address,) = match(check[-4], rf"(%\d+) = {GEP}{slot}, i64 8")
    (incoming,) = match(check[-3], rf"(%\d+) = load i32, ptr {address}, align \d+")
    (test,) = match(check[-1], BRANCH)
    match(check[-2], rf"{test} = icmp slt i32 {incoming}, 0")
    require(
        flow.blocks[release] == [rollback, f"br label %{exit}"], "wrong rollback exit"
    )

    # The descriptor sign at the join is known for each setup outcome.
    outcomes = set()
    region = set()
    choices = [
        [refused],
        [accepted, rejected],
        [accepted, prepare, failed],
        [accepted, prepare, started],
    ]
    markers = {label for choice in choices for label in choice}
    for path in flow.paths(cas, admit, exit):
        decisions = [label for label in path if label in markers]
        require(decisions in choices and guard in path, f"unexpected setup path {path}")
        outcomes.add(decisions[-1])
        region.update(path)
    require(
        set(descriptor_writes(flow, region)) == {(prepare, store), (failed, 1)},
        "unexpected setup descriptor writes",
    )
    require(outcomes == {refused, rejected, failed, started}, "missing setup outcome")
    return array, flow.returns(guard, release, exit, [".rollback"])


def preparation_result(prepare, mapping):
    flow = Flow(prepare)
    entry = flow.blocks["entry"]
    (test,) = match(entry[-1], BRANCH)
    match(entry[-2], rf"{test} = icmp eq ptr {mapping}, inttoptr \(i64 -1 to ptr\)")
    join, protect = flow.edges["entry"]
    context, cleanup = flow.edges[protect]
    ready, failed = flow.edges[context]
    require(failed == cleanup, "different preparation failure exits")
    for label, name in [(protect, "mprotect"), (context, "getcontext")]:
        block = flow.blocks[label]
        (status,) = match(block[-3], rf"(%\d+) = call i32 @{name}\(.*")
        (test,) = match(block[-1], BRANCH)
        match(block[-2], rf"{test} = icmp eq i32 {status}, 0")
    require(
        flow.site("@makecontext(") == ready and flow.site("@munmap(") == cleanup,
        "wrong task setup branch",
    )
    require(flow.edges[ready] == flow.edges[cleanup] == [join], "missing setup result")
    phi, ret = flow.blocks[join]
    (result,) = match(ret, r"ret i32 (%\d+)")
    match(
        phi,
        rf"{result} = phi i32 \[ 0, %\d+ \], \[ 0, %{cleanup} \], \[ 1, %{ready} \]",
    )


def task_offsets(lines):
    # Recover Task offsets from the producer. Context sizes differ by target.
    prepare = function(lines, "prepare_task")
    (mmap,) = (i for i, line in enumerate(prepare) if "call ptr @mmap(" in line)
    length_ptr, length = match(prepare[mmap - 2], rf"(%\d+) = {GEP}%0, i64 (\d+)")
    (size,) = match(
        prepare[mmap - 1], rf"store i64 (%\d+), ptr {length_ptr}, align \d+"
    )
    (mapping,) = match(
        prepare[mmap], rf"(%\d+) = call ptr @mmap\(ptr null, i64 {size}, .*"
    )
    mapping_ptr, address = match(prepare[mmap + 1], rf"(%\d+) = {GEP}%0, i64 (\d+)")
    match(prepare[mmap + 2], rf"store ptr {mapping}, ptr {mapping_ptr}, align \d+")
    preparation_result(prepare, mapping)
    (init,) = (i for i, line in enumerate(prepare) if line.startswith("store i8 0,"))
    flag, done = match(prepare[init - 1], rf"(%\d+) = {GEP}%0, i64 (\d+)")
    match(prepare[init], rf"store i8 0, ptr {flag}, align \d+")
    start = function(lines, "start_connection")
    (finish,) = (i for i, line in enumerate(start) if line.startswith("store i8 1,"))
    (index,) = (i for i, line in enumerate(start) if re.fullmatch(TASK, line))
    owner, _ = match(start[index], TASK)
    _, context = match(start[index + 1], rf"(%\d+) = {GEP}{owner}, i64 (\d+)")
    (flag,) = match(start[finish - 1], rf"(%\d+) = {GEP}{owner}, i64 {done}")
    match(start[finish], rf"store i8 1, ptr {flag}, align \d+")

    return context, done, address, length


def retirement(flow, lines, retire):
    context, done, address, length = task_offsets(lines)
    # A successful swap returns to the done test for that same task.
    swap = flow.site("@swapcontext(")
    block = flow.blocks[swap]
    result, machine = match(
        block[-3], r"(%\d+) = (?:tail )?call i32 @swapcontext\(ptr %\d+, ptr (%\d+)\).*"
    )
    (test,) = match(block[-1], BRANCH)
    match(block[-2], rf"{test} = icmp eq i32 {result}, 0")
    dest = flow.definition(machine)
    (task,) = match(dest, rf"{machine} = {GEP}(%\d+), i64 {context}")
    scan = flow.site(f"{task} = getelementptr")
    candidate, base, fd = descriptor(flow.blocks[scan])
    require(candidate == task and "@tasks)" in flow.definition(base), "different dispatch task")
    exit = flow.edges[scan][0]
    guard, abort = flow.edges[swap]
    require(
        "@abort()" in flow.blocks[abort][0] and not flow.edges[abort],
        "unexpected swap failure path",
    )
    check = flow.blocks[guard]
    (flag,) = match(check[-4], rf"(%\d+) = {GEP}{task}, i64 {done}")
    (value,) = match(check[-3], rf"(%\d+) = load i8, ptr {flag}, align \d+")
    (test,) = match(check[-1], BRANCH)
    match(check[-2], rf"{test} = trunc (?:nuw )?i8 {value} to i1")

    release = flow.site(retire)
    cleanup_label = flow.edges[guard][0]
    cleanup = flow.blocks[cleanup_label]
    closed(cleanup, fd)
    (ptr,) = match(cleanup[3], rf"(%\d+) = {GEP}{task}, i64 {address}")
    (region,) = match(cleanup[4], rf"(%\d+) = load ptr, ptr {ptr}, align \d+")
    (field,) = match(cleanup[5], rf"(%\d+) = {GEP}{task}, i64 {length}")
    (size,) = match(cleanup[6], rf"(%\d+) = load i64, ptr {field}, align \d+")
    match(cleanup[7], rf"%\d+ = (?:tail )?call i32 @munmap\(ptr {region}, i64 {size}\).*")
    match(flow.blocks[release][0], rf"store ptr null, ptr {ptr}, align \d+")
    require(flow.blocks[release][1] == retire, "return before unmap")
    require(flow.predecessors(guard) == {swap}, "unexpected entry to done test")
    require(flow.edges[guard][1] == exit, "parked task enters cleanup")
    for path in flow.paths(guard, cleanup_label, exit):
        require(path[-1] == release, "retirement skips capacity return")
        require(set(descriptor_writes(flow, path)) == {(cleanup_label, 1)},
                "unexpected retirement descriptor writes")
    return [".free", ".retire"], []


def atomics(ir):
    # Drop metadata, predecessor comments and Darwin's assembler name prefix.
    ir = re.sub(r'@"\\01_(\w+)"', r"@\1", ir)
    ir = ir.replace(" noundef", "").replace(" nonnull", "")
    lines = [re.split(r", !|;", line)[0].strip() for line in ir.splitlines() if line]
    uses = [i for i, line in enumerate(lines) if "@admission_slots" in line]
    if len(uses) != 7:
        raise ValueError(
            f"expected global and six admission sites, got {[lines[i] for i in uses]}"
        )
    global_, store, poll, load, cas, rollback, retire = uses

    def at(i, pattern):
        return match(lines[i], pattern)

    at(global_, r"@admission_slots = internal global i64 0, align 8")
    slots, init = at(
        store, r"store atomic i64 (%\d+), ptr @admission_slots (\w+), align 8"
    )
    (listen,) = [i for i in range(store) if "call i32 @listen(" in lines[i]]
    at(listen - 1, rf"{slots} = phi i64 .*")
    (status,) = at(listen, r"(%\d+) = call i32 @listen\(.*")
    (ok,) = at(listen + 1, rf"(%\d+) = icmp eq i32 {status}, 0")
    (ready,) = at(listen + 2, rf"br i1 {ok}, label %(\d+), label %\d+")
    at(store - 2, rf"{ready}:")

    read = r"(%\d+) = load atomic i64, ptr @admission_slots (\w+), align 8"
    capacity, gate = at(poll, read)
    at(poll + 1, rf"%\d+ = icmp eq i64 {capacity}, 0")
    assert any("call i32 @poll(" in line for line in lines[poll:load])

    # Follow the initial load and the failed CAS result through the same phi.
    initial, observe = at(load, read)
    (entry,) = at(load - 1, r"(\d+):")
    (loop,) = at(load + 1, r"br label %(\d+)")
    at(load + 2, rf"{loop}:")
    result, expected, desired, success, failure = at(
        cas,
        r"(%\d+) = cmpxchg weak ptr @admission_slots, i64 (%\d+), i64 (%\d+) (\w+) (\w+), align 8",
    )
    (body,) = at(cas - 2, r"(\d+):")
    (delta,) = at(cas - 1, rf"{desired} = add (?:nsw )?i64 {expected}, (-?\d+)")
    extract = r"(%\d+) = extractvalue \{ i64, i1 \} " + result
    (won,) = at(cas + 1, extract + ", 1")
    (old,) = at(cas + 2, extract + ", 0")
    at(
        load + 3,
        rf"{expected} = phi i64 \[ {initial}, %{entry} \], \[ {old}, %{body} \]",
    )
    (positive,) = at(load + 4, rf"(%\d+) = icmp sgt i64 {expected}, 0")
    (exit,) = at(load + 5, rf"br i1 {positive}, label %{body}, label %(\d+)")
    at(load - 2, rf"br i1 %\d+, label %{exit}, label %{entry}")
    (admit,) = at(cas + 3, rf"br i1 {won}, label %(\d+), label %{loop}")
    at(cas + 4, rf"{admit}:")

    add = r"%\d+ = atomicrmw add ptr @admission_slots, i64 (-?\d+) (\w+), align 8"
    undo, on_error = at(rollback, add)
    give_back, on_done = at(retire, add)
    start = max(i for i in range(load) if lines[i].startswith("define "))
    end = lines.index("}", start)
    flow = Flow(lines[start + 1 : end])
    _, (failed, started) = setup(flow, body, admit, exit, lines[rollback])
    resume = function(lines, "NetAccept_resume")
    completed, parked = retirement(Flow(resume), lines, lines[retire])
    paths = ", ".join(
        "[" + ", ".join(path) + "]" for path in [failed, started, completed, parked]
    )

    return (
        f"⟨.{init}, .{gate}, .{observe}, .{success}, .{failure}, {delta}, "
        f"(.{on_error}, {undo}), (.{on_done}, {give_back}), ⟨{paths}⟩⟩"
    )
