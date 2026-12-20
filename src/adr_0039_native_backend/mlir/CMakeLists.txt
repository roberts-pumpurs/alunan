cmake_minimum_required(VERSION 3.20)
project(AlunanMLIR LANGUAGES C CXX)
find_package(MLIR REQUIRED CONFIG)
list(APPEND CMAKE_MODULE_PATH "${LLVM_CMAKE_DIR}" "${MLIR_CMAKE_DIR}")
include(TableGen)
include(AddLLVM)
include(AddMLIR)
include_directories(${LLVM_INCLUDE_DIRS} ${MLIR_INCLUDE_DIRS} ${CMAKE_CURRENT_BINARY_DIR})
add_definitions(${LLVM_DEFINITIONS})

set(LLVM_TARGET_DEFINITIONS Alunan.td)
mlir_tablegen(Alunan.h.inc -gen-op-decls)
mlir_tablegen(Alunan.cpp.inc -gen-op-defs)
mlir_tablegen(Dialect.h.inc -gen-dialect-decls -dialect=alunan)
mlir_tablegen(Dialect.cpp.inc -gen-dialect-defs -dialect=alunan)
add_public_tablegen_target(AlunanOps)

add_executable(alunan-opt opt.cpp)
add_dependencies(alunan-opt AlunanOps)
target_compile_features(alunan-opt PRIVATE cxx_std_17)
llvm_update_compile_flags(alunan-opt)
target_link_libraries(alunan-opt PRIVATE MLIROptLib MLIRArithDialect MLIRControlFlowDialect
  MLIRFuncDialect MLIRLLVMDialect MLIRLLVMIRTransforms MLIRSCFDialect MLIRTransforms
  MLIRArithTransforms MLIRArithToLLVM MLIRControlFlowToLLVM MLIRFuncToLLVM
  MLIRSCFToControlFlow MLIRConvertToLLVMPass MLIRReconcileUnrealizedCasts)
install(TARGETS alunan-opt RUNTIME DESTINATION bin)
