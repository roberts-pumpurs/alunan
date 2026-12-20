include "mlir/IR/OpBase.td"
include "mlir/Dialect/LLVMIR/LLVMOpBase.td"
include "mlir/Interfaces/SideEffectInterfaces.td"

def Alunan : Dialect {
  let name = "alunan";
  let cppNamespace = "::alunan";
}

def SliceOp : Op<Alunan, "slice", [Pure, AllTypesMatch<["base", "data"]>]> {
  let summary = "View with checked start <= end <= source length";
  let arguments = (ins LLVM_AnyPointer:$base, I64:$limit, I64:$start, I64:$end);
  let results = (outs LLVM_AnyPointer:$data, I64:$length);
  let hasVerifier = 1;
  let assemblyFormat = "$base `,` $limit `,` $start `,` $end attr-dict `:` type($base)";
}

def ByteOp : Op<Alunan, "byte", [MemoryEffects<[MemRead]>]> {
  let summary = "Load at a statically proven index";
  let arguments = (ins LLVM_AnyPointer:$base, I64:$index, I64:$length);
  let results = (outs I8:$value);
  let hasVerifier = 1;
  let assemblyFormat = "$base `,` $index `,` $length attr-dict `:` type($base)";
}

def GetOp : Op<Alunan, "get", [MemoryEffects<[MemRead]>]> {
  let summary = "Fallible byte access with zero payload on failure";
  let arguments = (ins LLVM_AnyPointer:$base, I64:$index, I64:$length);
  let results = (outs I8:$value, I1:$failed);
  let assemblyFormat = "$base `,` $index `,` $length attr-dict `:` type($base)";
}
