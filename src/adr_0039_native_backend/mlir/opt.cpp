#include "mlir/Conversion/ArithToLLVM/ArithToLLVM.h"
#include "mlir/Conversion/ControlFlowToLLVM/ControlFlowToLLVM.h"
#include "mlir/Conversion/ConvertToLLVM/ToLLVMPass.h"
#include "mlir/Conversion/FuncToLLVM/ConvertFuncToLLVM.h"
#include "mlir/Conversion/ReconcileUnrealizedCasts/ReconcileUnrealizedCasts.h"
#include "mlir/Conversion/SCFToControlFlow/SCFToControlFlow.h"
#include "mlir/Dialect/Arith/IR/Arith.h"
#include "mlir/Dialect/Arith/Transforms/Passes.h"
#include "mlir/Dialect/ControlFlow/IR/ControlFlow.h"
#include "mlir/Dialect/Func/IR/FuncOps.h"
#include "mlir/Dialect/LLVMIR/LLVMDialect.h"
#include "mlir/Dialect/LLVMIR/Transforms/Passes.h"
#include "mlir/Dialect/SCF/IR/SCF.h"
#include "mlir/IR/Matchers.h"
#include "mlir/Pass/Pass.h"
#include "mlir/Pass/PassManager.h"
#include "mlir/Tools/mlir-opt/MlirOptMain.h"
#include "mlir/Transforms/GreedyPatternRewriteDriver.h"
#include "mlir/Transforms/Passes.h"

#include "Dialect.h.inc"
#define GET_OP_CLASSES
#include "Alunan.h.inc"
#include "Dialect.cpp.inc"
#define GET_OP_CLASSES
#include "Alunan.cpp.inc"

using namespace mlir;
namespace alunan {
void Alunan::initialize() {
  addOperations<
#define GET_OP_LIST
#include "Alunan.cpp.inc"
      >();
}

// Only the checked graph can establish the relation on all incoming edges.
// Catch contradictory constants in the interchange format as well.
LogicalResult SliceOp::verify() {
  APInt start, end, limit;
  if (matchPattern(getEnd(), m_ConstantInt(&end))) {
    if (matchPattern(getStart(), m_ConstantInt(&start)) && start.ugt(end))
      return emitOpError("start exceeds end");
    if (matchPattern(getLimit(), m_ConstantInt(&limit)) && end.ugt(limit))
      return emitOpError("end exceeds source length");
  }
  return success();
}

LogicalResult ByteOp::verify() {
  APInt index, length;
  if (matchPattern(getIndex(), m_ConstantInt(&index)) &&
      matchPattern(getLength(), m_ConstantInt(&length)) && index.uge(length))
    return emitOpError("index must be below source length");
  return success();
}

namespace {
Value offset(OpBuilder &b, Location loc, Value base, Value index) {
  if (matchPattern(index, m_Zero()))
    return base;
  return LLVM::GEPOp::create(b, loc, base.getType(), b.getI8Type(), base,
                             ArrayRef<LLVM::GEPArg>{index});
}

Value loadByte(OpBuilder &b, Location loc, Value base, Value index) {
  return LLVM::LoadOp::create(b, loc, b.getI8Type(), offset(b, loc, base, index),
                              1);
}

struct LowerSlice : OpRewritePattern<SliceOp> {
  using OpRewritePattern::OpRewritePattern;
  LogicalResult matchAndRewrite(SliceOp op, PatternRewriter &b) const override {
    auto loc = op.getLoc();
    Value ptr = offset(b, loc, op.getBase(), op.getStart());
    Value len = arith::SubIOp::create(b, loc, op.getEnd(), op.getStart(),
                                      arith::IntegerOverflowFlags::nuw);
    b.replaceOp(op, {ptr, len});
    return success();
  }
};

struct LowerByte : OpRewritePattern<ByteOp> {
  using OpRewritePattern::OpRewritePattern;
  LogicalResult matchAndRewrite(ByteOp op, PatternRewriter &b) const override {
    b.replaceOp(op, loadByte(b, op.getLoc(), op.getBase(), op.getIndex()));
    return success();
  }
};

struct LowerGet : OpRewritePattern<GetOp> {
  using OpRewritePattern::OpRewritePattern;
  LogicalResult matchAndRewrite(GetOp op, PatternRewriter &b) const override {
    auto loc = op.getLoc();
    Value failed = arith::CmpIOp::create(b, loc, arith::CmpIPredicate::uge,
                                         op.getIndex(), op.getLength());
    // An empty view may have a null base. Keep the load inside the success arm.
    auto read = scf::IfOp::create(
        b, loc, failed,
        [](OpBuilder &b, Location loc) {
          Value zero = arith::ConstantIntOp::create(b, loc, 0, 8);
          scf::YieldOp::create(b, loc, zero);
        },
        [&](OpBuilder &b, Location loc) {
          Value byte = loadByte(b, loc, op.getBase(), op.getIndex());
          scf::YieldOp::create(b, loc, byte);
        });
    b.replaceOp(op, {read.getResult(0), failed});
    return success();
  }
};

struct LowerAlunan : PassWrapper<LowerAlunan, OperationPass<ModuleOp>> {
  MLIR_DEFINE_EXPLICIT_INTERNAL_INLINE_TYPE_ID(LowerAlunan)
  StringRef getArgument() const override { return "lower-alunan"; }
  StringRef getDescription() const override {
    return "Lower checked byte views and fallible reads";
  }
  void getDependentDialects(DialectRegistry &registry) const override {
    registry.insert<arith::ArithDialect, LLVM::LLVMDialect, scf::SCFDialect>();
  }
  void runOnOperation() override {
    RewritePatternSet patterns(&getContext());
    patterns.add<LowerSlice, LowerByte, LowerGet>(&getContext());
    if (failed(applyPatternsGreedily(getOperation(), std::move(patterns))))
      signalPassFailure();
  }
};
} // namespace
} // namespace alunan

int main(int argc, char **argv) {
  PassRegistration<alunan::LowerAlunan>();
  PassPipelineRegistration<> pipeline(
      "alunan-to-llvm", "Lower a checked Alunan application to the LLVM dialect",
      [](OpPassManager &pm) {
        pm.addPass(createCanonicalizerPass());
        pm.addPass(createCSEPass());
        pm.addPass(createSROA());
        pm.addPass(createMem2Reg());
        pm.addPass(std::make_unique<alunan::LowerAlunan>());
        pm.addPass(arith::createArithIntRangeOpts());
        pm.addPass(createCanonicalizerPass());
        pm.addPass(createCSEPass());
        pm.addPass(createSCFToControlFlowPass());
        pm.addPass(createConvertToLLVMPass());
        pm.addPass(createReconcileUnrealizedCastsPass());
        pm.addPass(LLVM::createDIScopeForLLVMFuncOpPass());
      });
  DialectRegistry registry;
  registry.insert<alunan::Alunan, arith::ArithDialect, cf::ControlFlowDialect,
                  func::FuncDialect, LLVM::LLVMDialect, scf::SCFDialect>();
  arith::registerConvertArithToLLVMInterface(registry);
  cf::registerConvertControlFlowToLLVMInterface(registry);
  registerConvertFuncToLLVMInterface(registry);
  return asMainReturnCode(MlirOptMain(argc, argv, "Alunan optimizer\n", registry));
}
