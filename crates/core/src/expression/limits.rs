// Parsing is linear, and evaluation is bounded by MAX_EVAL_STEPS and the value
// limits, so source limits only need to admit the largest value a row may hold:
// a literal list of MAX_LIST_ITEMS numbers takes two tokens per item, and up to
// about 24 bytes per item for full-precision decimals.
pub(super) const MAX_TOKENS: usize = 4 * MAX_LIST_ITEMS;
pub(super) const MAX_SOURCE_BYTES: usize = 32 * MAX_LIST_ITEMS;

// Nesting limits keep recursion inside the stack the engine runs on
// (`api::STACK_BYTES`). The tightest host is a browser worker, whose JavaScript
// stack holds WebAssembly frames; measured there (Chrome, 8 MiB linked stack),
// evaluation fits about 650 nested operators, 470 nested calls or 257 frames of
// direct recursion, and parsing about 1300 nested parentheses. Each limit is
// about half of that. Evaluation depth counts across function frames, so it
// alone bounds the stack; the call limit stops runaway recursion sooner.
pub(super) const MAX_SYNTAX_DEPTH: usize = 640;
pub(super) const MAX_DEPTH: usize = 320;
pub(super) const MAX_FUNCTION_CALL_DEPTH: usize = 128;
// Keep per-collection limits aligned with the bounded total value budget.
pub(super) const MAX_LIST_ITEMS: usize = 65_536;
pub(super) const MAX_RECURSION_TERMS: usize = 10_000;
pub(super) const MAX_VALUE_ITEMS: usize = 65_536;
pub(super) const MAX_EVAL_STEPS: usize = 1_000_000;
