#![forbid(unsafe_code)]

// One searchable module per ADR. Inline modules contain only the design until
// their first implementation lands. See docs/implementation.md for coverage.
mod adr_0000_first_compiler;
mod adr_0001_typed_effects;
#[doc = include_str!("../docs/adr/0002-definition-identity.md")]
mod adr_0002_definition_identity {}
#[doc = include_str!("../docs/adr/0003-compile-time-evaluation.md")]
mod adr_0003_compile_time_evaluation {}
mod adr_0004_allocation;
#[doc = include_str!("../docs/adr/0005-suspension.md")]
mod adr_0005_suspension {}
#[doc = include_str!("../docs/adr/0006-traits-and-effects.md")]
mod adr_0006_traits_and_effects {}
mod adr_0007_explicit_effects;
#[doc = include_str!("../docs/adr/0008-source-readability.md")]
mod adr_0008_source_readability {}
mod adr_0009_recoverable_errors;
mod adr_0010_discard;
#[doc = include_str!("../docs/adr/0011-memory-safety.md")]
mod adr_0011_memory_safety {}
mod adr_0012_ownership;
#[doc = include_str!("../docs/adr/0013-moves-and-copies.md")]
mod adr_0013_moves_and_copies {}
#[doc = include_str!("../docs/adr/0014-explicit-cleanup.md")]
mod adr_0014_explicit_cleanup {}
#[doc = include_str!("../docs/adr/0015-chained-cleanup.md")]
mod adr_0015_chained_cleanup {}
#[doc = include_str!("../docs/adr/0016-typed-blocks.md")]
mod adr_0016_typed_blocks {}
#[doc = include_str!("../docs/adr/0017-union-types.md")]
mod adr_0017_union_types {}
#[doc = include_str!("../docs/adr/0018-finish.md")]
mod adr_0018_finish {}
#[doc = include_str!("../docs/adr/0019-cleanup-ownership.md")]
mod adr_0019_cleanup_ownership {}
#[doc = include_str!("../docs/adr/0020-pattern-matching.md")]
mod adr_0020_pattern_matching {}
#[doc = include_str!("../docs/adr/0021-typed-remainders.md")]
mod adr_0021_typed_remainders {}
#[doc = include_str!("../docs/adr/0022-receiver-fields.md")]
mod adr_0022_receiver_fields {}
#[doc = include_str!("../docs/adr/0023-mixed-field-borrows.md")]
mod adr_0023_mixed_field_borrows {}
#[doc = include_str!("../docs/adr/0024-permission-aliases.md")]
mod adr_0024_permission_aliases {}
mod adr_0025_bytes_and_text;
#[doc = include_str!("../docs/adr/0026-owned-strings.md")]
mod adr_0026_owned_strings {}
#[doc = include_str!("../docs/adr/0027-allocator-identity.md")]
mod adr_0027_allocator_identity {}
#[doc = include_str!("../docs/adr/0028-resource-effects.md")]
mod adr_0028_resource_effects {}
#[doc = include_str!("../docs/adr/0029-scoped-io.md")]
mod adr_0029_scoped_io {}
#[doc = include_str!("../docs/adr/0030-generic-scopes.md")]
mod adr_0030_generic_scopes {}
#[doc = include_str!("../docs/adr/0031-grant-identity.md")]
mod adr_0031_grant_identity {}
#[doc = include_str!("../docs/adr/0032-compile-time-enforcement.md")]
mod adr_0032_compile_time_enforcement {}
#[doc = include_str!("../docs/adr/0033-checked-paths.md")]
mod adr_0033_checked_paths {}
mod adr_0034_general_refinements;
#[doc = include_str!("../docs/adr/0035-library-policies.md")]
mod adr_0035_library_policies {}
mod adr_0036_compiler_architecture;
#[doc = include_str!("../docs/adr/0037-incremental-compilation.md")]
mod adr_0037_incremental_compilation {}
#[doc = include_str!("../docs/adr/0038-cache-lifetime.md")]
mod adr_0038_cache_lifetime {}
#[doc = include_str!("../docs/adr/0039-native-backend.md")]
mod adr_0039_native_backend {}
#[doc = include_str!("../docs/adr/0040-compiler-distribution.md")]
mod adr_0040_compiler_distribution {}
mod adr_0041_indexing_and_arithmetic;
#[doc = include_str!("../docs/adr/0042-reusable-indices.md")]
mod adr_0042_reusable_indices {}
#[doc = include_str!("../docs/adr/0043-refinement-aliases.md")]
mod adr_0043_refinement_aliases {}
#[doc = include_str!("../docs/adr/0044-pure-functions.md")]
mod adr_0044_pure_functions {}
mod adr_0045_termination;
#[doc = include_str!("../docs/adr/0046-never.md")]
mod adr_0046_never {}
#[doc = include_str!("../docs/adr/0047-abort.md")]
mod adr_0047_abort {}
#[doc = include_str!("../docs/adr/0048-panic-recovery.md")]
mod adr_0048_panic_recovery {}
#[doc = include_str!("../docs/adr/0049-typed-raise.md")]
mod adr_0049_typed_raise {}
#[doc = include_str!("../docs/adr/0050-explicit-propagation.md")]
mod adr_0050_explicit_propagation {}
#[doc = include_str!("../docs/adr/0051-error-cleanup.md")]
mod adr_0051_error_cleanup {}
#[doc = include_str!("../docs/adr/0052-defer.md")]
mod adr_0052_defer {}
#[doc = include_str!("../docs/adr/0053-conditional-borrows.md")]
mod adr_0053_conditional_borrows {}
#[doc = include_str!("../docs/adr/0054-borrow-conditions.md")]
mod adr_0054_borrow_conditions {}
#[doc = include_str!("../docs/adr/0055-disjoint-borrows.md")]
mod adr_0055_disjoint_borrows {}
#[doc = include_str!("../docs/adr/0056-slice-results.md")]
mod adr_0056_slice_results {}
mod adr_0057_contract_diagnostics;
mod adr_0058_tooling_defaults;
mod adr_0059_compiler_data;
#[doc = include_str!("../docs/adr/0060-loan-analysis.md")]
mod adr_0060_loan_analysis {}
mod adr_0061_constraint_checking;
mod adr_0062_parser_architecture;
mod adr_0063_stateful_handlers;
mod adr_0064_streaming_input;

use adr_0001_typed_effects as effects;
use adr_0007_explicit_effects as explicit;
use adr_0009_recoverable_errors as recover;
use adr_0010_discard as discard;
use adr_0012_ownership as ownership;
use adr_0034_general_refinements as refinements;
use adr_0036_compiler_architecture as compiler;
use adr_0041_indexing_and_arithmetic as arithmetic;
use adr_0045_termination as termination;
use adr_0057_contract_diagnostics as diagnostic;
use adr_0059_compiler_data as data;
use adr_0061_constraint_checking as constraints;
use adr_0062_parser_architecture as syntax;
use adr_0063_stateful_handlers as stateful;
use adr_0064_streaming_input as stream;

fn main() -> std::process::ExitCode {
    match adr_0058_tooling_defaults::command() {
        Ok(status) => status.into(),
        Err(err) => {
            eprintln!("{}", err.trim_end());
            2.into()
        }
    }
}
