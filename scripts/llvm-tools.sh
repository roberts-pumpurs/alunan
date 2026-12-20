# Source from the checkout root in the release shell. The tools distributed
# with Alunan must run on Macs without a Nix store.
: "${LLVM_SOURCE_DIR:?Run nix develop .#release first}"
if [ -z "${ALUNAN_LLVM_BUILD:-}" ]; then
    ALUNAN_LLVM_BUILD="$PWD/target/llvm-23.1.8"
    cmake -G Ninja -DCMAKE_OSX_DEPLOYMENT_TARGET=27.0 -S "$LLVM_SOURCE_DIR/llvm" -B "$ALUNAN_LLVM_BUILD" \
        -DCMAKE_BUILD_TYPE=Release -DCMAKE_CXX_FLAGS_RELEASE="-O1 -DNDEBUG" \
        -DLLVM_TARGETS_TO_BUILD="AArch64;ARM;X86;WebAssembly" \
        -DLLVM_ENABLE_PROJECTS=mlir -DLLVM_INCLUDE_EXAMPLES=OFF \
        -DLLVM_INCLUDE_TESTS=OFF -DLLVM_INCLUDE_BENCHMARKS=OFF \
        -DLLVM_ENABLE_ZSTD=OFF -DLLVM_ENABLE_ZLIB=OFF \
        -DLLVM_ENABLE_LIBXML2=OFF -DLLVM_ENABLE_BINDINGS=OFF
    cmake --build "$ALUNAN_LLVM_BUILD" --parallel "${ALUNAN_JOBS:-6}" \
        --target mlir-translate mlir-tblgen opt llvm-link llc llvm-dwarfdump \
        MLIROptLib MLIRArithDialect MLIRControlFlowDialect MLIRFuncDialect \
        MLIRLLVMDialect MLIRLLVMIRTransforms MLIRSCFDialect MLIRTransforms \
        MLIRArithTransforms MLIRArithToLLVM MLIRControlFlowToLLVM MLIRFuncToLLVM \
        MLIRSCFToControlFlow MLIRConvertToLLVMPass MLIRReconcileUnrealizedCasts
fi
cmake -G Ninja -DCMAKE_OSX_DEPLOYMENT_TARGET=27.0 -S src/adr_0039_native_backend/mlir -B target/alunan-opt \
    -DCMAKE_BUILD_TYPE=Release \
    -DLLVM_DIR="$ALUNAN_LLVM_BUILD/lib/cmake/llvm" \
    -DMLIR_DIR="$ALUNAN_LLVM_BUILD/lib/cmake/mlir"
cmake --build target/alunan-opt --parallel "${ALUNAN_JOBS:-6}"
export PATH="$PWD/target/alunan-opt:$ALUNAN_LLVM_BUILD/bin:$PATH"
