#!/bin/sh
# Run from the repository root with Zig and Docker on PATH.
set -eu
alu=${1:-target/debug/alunan}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
for cpu in aarch64 x86_64; do
    case "$cpu" in
        aarch64) arch=arm64 ;;
        x86_64) arch=amd64 ;;
    esac
    target=$cpu-unknown-linux-gnu
    dir=$work/$target
    mkdir "$dir"
    compile() {
        # Zig defines NDEBUG at -O2. The fault fixtures check syscall results with assert.
        zig cc -target "$cpu-linux-gnu.2.28" -std=c11 -O2 -UNDEBUG "$@"
    }
    "$alu" dump-c --target "$target" tests/library/streams.alu > "$dir/streams.c"
    compile -I "$dir" tests/library/linux-transfers.c -o "$dir/transfers"
    "$alu" build --target "$target" tests/library/streams.alu -o "$dir/streams"
    "$alu" build --target "$target" tests/library/task-output.alu -o "$dir/task-output"
    "$alu" build --target "$target" tests/library/child.alu -o "$dir/child"
    "$alu" dump-c --target "$target" tests/library/child.alu > "$dir/child.c"
    compile -include "$PWD/tests/library/child-wait.c" "$dir/child.c" -o "$dir/observed"
    compile tests/library/child-probe.c -o "$dir/probe"
    "$alu" build --target "$target" tests/library/tool.alu -o "$dir/tool"
    "$alu" build --target "$target" tests/library/tool-pair.alu -o "$dir/tool-pair"
    compile tests/library/tool-probe.c -o "$dir/tool-probe"
    "$alu" dump-c --target "$target" tests/library/tool-pair.alu > "$dir/tool.c"
    compile -I "$dir" tests/library/tool-provider.c -o "$dir/tool-provider"
    "$alu" build --target "$target" tests/library/list.alu -o "$dir/list"
    "$alu" dump-c --target "$target" tests/library/list.alu > "$dir/list.c"
    compile -include "$PWD/tests/library/list-errors.c" "$dir/list.c" -o "$dir/list-errors"
    "$alu" build --target "$target" tests/library/walk.alu -o "$dir/walk"
    "$alu" dump-c --target "$target" tests/library/walk.alu > "$dir/walk.c"
    compile -include "$PWD/tests/library/walk-errors.c" "$dir/walk.c" -o "$dir/walk-errors"
    cp tests/library/walk.py "$dir/"
    "$alu" build --target "$target" tests/library/tree.alu -o "$dir/tree"
    "$alu" build --target "$target" tests/library/tree-read.alu -o "$dir/tree-read"
    "$alu" build --target "$target" tests/library/read-at.alu -o "$dir/read-at"
    printf K1=value > "$dir/first.log"
    printf X2=other > "$dir/second.log"
    compile tests/library/tree-provider.c -o "$dir/tree-provider"
    cp tests/library/tree.py "$dir/"
    "$alu" build --target "$target" tests/library/visit-dir.alu -o "$dir/visit"
    "$alu" build --target "$target" tests/library/descriptor.alu -o "$dir/descriptor"
    "$alu" dump-c --target "$target" tests/library/descriptor.alu > "$dir/descriptor.c"
    compile -include "$PWD/tests/library/descriptor-errors.c" "$dir/descriptor.c" -o "$dir/descriptor-errors"
    cp tests/library/descriptor.py "$dir/"
    "$alu" build --target "$target" tests/library/shared.alu -o "$dir/shared"
    "$alu" dump-c --target "$target" tests/library/shared.alu > "$dir/shared.c"
    compile -include "$PWD/tests/library/shared-errors.c" "$dir/shared.c" -o "$dir/shared-errors"
    cp tests/library/shared.py "$dir/"
    "$alu" build --target "$target" tests/library/publish.alu -o "$dir/publish"
    "$alu" dump-c --target "$target" tests/library/publish.alu > "$dir/publish.c"
    compile -include "$PWD/tests/library/publication-errors.c" "$dir/publish.c" -o "$dir/publication-errors"
    cp tests/library/publication.py "$dir/"
    cp tests/library/list.py "$dir/"
    cp tests/library/child.py "$dir/"
    cp tests/library/task-output.py "$dir/"
    "$alu" build --target "$target" tests/library/i2c.alu -o "$dir/i2c"
    "$alu" build --target "$target" tests/library/spi.alu -o "$dir/spi"
    "$alu" build --target "$target" tests/library/signed-int.alu -o "$dir/signed"
    "$alu" build --target "$target" tests/library/nested-streams.alu -o "$dir/nested"
    "$alu" build --target "$target" tests/library/authority.alu -o "$dir/authority"
    cp tests/library/authority.py "$dir/"
    "$alu" dump-c --target "$target" tests/library/inherited.alu > "$dir/inherited.c"
    compile -D_GNU_SOURCE tests/library/closed-streams.c "$dir/inherited.c" -o "$dir/inherited"
    "$alu" build --target "$target" tests/library/inherited-file.alu -o "$dir/inherited-file"
    "$alu" dump-c --target "$target" tests/library/inherited-file.alu > "$dir/inherited-file.c"
    compile -include "$PWD/tests/library/file-errors.c" "$dir/inherited-file.c" -c -o "$dir/preopened.o"
    compile tests/library/closed-streams.c "$dir/preopened.o" -o "$dir/preopened"
    cp tests/library/inherited.py tests/library/relay-scopes.py tests/library/nested-streams.py tests/library/worker-launch.sh tests/library/consume-worker.sh tests/library/mutate-worker.sh tests/library/split-workers.sh tests/library/partition-workers.sh tests/library/cut-workers.sh tests/library/file-errors.sh "$dir/"
    "$alu" dump-c --target "$target" tests/library/mutate-worker.alu > "$dir/mutate-worker.c"
    compile -include "$PWD/tests/library/consume-worker.c" "$dir/mutate-worker.c" -o "$dir/mutate-worker"
    for fixture in partition-workers cut-workers; do
        "$alu" dump-c --target "$target" "tests/library/$fixture.alu" > "$dir/$fixture.c"
        compile -include "$PWD/tests/library/split-workers.c" "$dir/$fixture.c" -o "$dir/$fixture"
    done
    for fixture in relay-scopes connection-errors resolution tcp-deadlines read-deadline read-line io-errors provider-errors launch-order worker-launch consume-worker split-workers file-errors; do
        "$alu" dump-c --target "$target" "tests/library/$fixture.alu" > "$dir/$fixture.c"
        compile -include "$PWD/tests/library/$fixture.c" "$dir/$fixture.c" -o "$dir/$fixture"
    done
    docker run --rm --platform "linux/$arch" --network none --add-host echo.test:127.0.0.1 \
        -v "$dir:/checks:ro" python:3.12-slim sh -ec '
            cd /checks
            python3 shared.py ./shared ./shared-errors
            python3 descriptor.py ./descriptor ./descriptor-errors
            python3 publication.py ./publish ./publication-errors
            python3 list.py ./list ./list-errors ./visit
            python3 walk.py ./walk ./walk-errors
            python3 tree.py ./tree ./tree-read
            code=0
            ALUNAN_DIR_READ_Store=managed:/checks ./read-at || code=$?
            case "$code" in
                0) ;;
                26) echo "openat2 unsupported, managed readAt unavailable" ;;
                *) exit "$code" ;;
            esac
            (cd /tmp && mkdir -p tree/a/b && touch tree/a/b/leaf && /checks/tree-provider)
            python3 child.py ./child ./observed ./probe
            ./tool-provider ./tool-probe
            ALUNAN_TOOLS=1 ALUNAN_TOOL_probe=/checks/tool-probe \
                ALUNAN_ARGV_probe=all ALUNAN_ENV_probe=all ./tool
            ALUNAN_TOOLS=1 ALUNAN_PARALLEL_TOOLS=1 \
                ALUNAN_TOOL_large=/checks/tool-probe ALUNAN_ARGV_large=all \
                ALUNAN_TOOL_probe=/checks/tool-probe ALUNAN_ARGV_probe=all \
                ALUNAN_ENV_probe=all ./tool-pair
            ./signed
            ./i2c
            ./spi
            ./transfers
            ./transfers oversized
            ALUNAN_RESOLVE=echo.test:81 ALUNAN_CONNECT="[::1]:81,127.0.0.1:81" ./resolution
            python3 authority.py ./authority echo.test
            visits=$(ALUNAN_CONNECT=127.0.0.1:1 ./connection-errors)
            test "$visits" = "$(printf "visit\nvisit\nvisit")"
            ALUNAN_CONNECT=127.0.0.1:1 ./tcp-deadlines
            ALUNAN_CONNECT=127.0.0.1:1 ./read-deadline
            ALUNAN_CONNECT=127.0.0.1:1 ./read-line
            ./io-errors
            ./provider-errors
            export ALUNAN_DIR_READ_Config=managed:/checks ALUNAN_DIR_APPEND_Logs=managed:/checks
            check_launch() {
                code=0
                trace=$(./launch-order) || code=$?
                test "$code" = "$1"
                test "$trace" = "$2"
            }
            check_launch 2 21
            export ALUNAN_DIR_READ_Logs=managed:/checks
            check_launch 2 321
            export ALUNAN_LISTEN=127.0.0.1:8080
            ready=$(printf "entered\nL321")
            check_launch 23 "$ready"
            FAIL_PROBE_CLOSE=1 check_launch 2 PL321
            ALUNAN_LISTEN="[::ffff:7f00:1]:8080" check_launch 2 321
            export ALUNAN_LISTEN="[::]:8080"
            check_launch 23 "$ready"
            FAIL_V6ONLY=1 check_launch 2 L321
            for owner in L 3 2 1; do
                FAIL_RELEASE=$owner check_launch 2 "$ready"
            done
            sh worker-launch.sh ./worker-launch
            sh consume-worker.sh ./consume-worker
            sh mutate-worker.sh ./mutate-worker
            sh split-workers.sh ./split-workers
            sh partition-workers.sh ./partition-workers
            sh cut-workers.sh ./cut-workers
            sh file-errors.sh ./file-errors ./inherited-file ./preopened
            python nested-streams.py ./nested
            python task-output.py ./task-output
            python inherited.py ./inherited --before-main
            python relay-scopes.py ./relay-scopes
            result=$(printf "round trip" | ./streams)
            test "$result" = "round trip"
        '
    echo "$target passed"
done
