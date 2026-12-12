// Rust code compiled to WebAssembly keeps its stack in linear memory, and the
// default is 1 MiB. Overflowing it writes past the stack into the module's data
// instead of trapping, so the engine's nesting limits (`crates/core/src/expression/
// limits.rs`) are set from this size. 8 MiB fits the deep recursion and nesting
// real documents use; untouched pages cost no physical memory.
// Keep in step with `locus_core::api::STACK_BYTES`.
const STACK_BYTES: u64 = 8 * 1024 * 1024;

fn main() {
    if std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("wasm32") {
        println!("cargo:rustc-link-arg=-zstack-size={STACK_BYTES}");
    }
    println!("cargo:rerun-if-changed=build.rs");
}
