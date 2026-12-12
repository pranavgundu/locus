//! The stack engine work runs on.
//!
//! Evaluation and parsing recurse once per level of nesting and per function
//! call, so the depth limits in `expression/limits.rs` are set from the stack
//! every host gives the engine: `STACK_BYTES`. The WebAssembly build links its
//! stack at this size (`crates/wasm/build.rs`); native hosts run requests
//! through [`on_engine_stack`], whose threads have it too.

/// Bytes of stack for engine work, on every host.
pub const STACK_BYTES: usize = 8 * 1024 * 1024;

#[cfg(not(target_arch = "wasm32"))]
fn build_pool(threads: usize, name: &'static str) -> Option<rayon::ThreadPool> {
    // Unoptimized builds use several times the stack per frame.
    let bytes = if cfg!(debug_assertions) { 8 * STACK_BYTES } else { STACK_BYTES };
    let mut builder = rayon::ThreadPoolBuilder::new()
        .stack_size(bytes)
        .thread_name(move |i| format!("{name}-{i}"));
    if threads > 0 {
        builder = builder.num_threads(threads);
    }
    builder.build().ok()
}

/// Runs `work` on a thread with [`STACK_BYTES`] of stack (more in debug builds). Parallel work it
/// starts runs on threads of the same size.
#[cfg(not(target_arch = "wasm32"))]
pub fn on_engine_stack<T: Send>(work: impl FnOnce() -> T + Send) -> T {
    use std::sync::OnceLock;
    static POOL: OnceLock<Option<rayon::ThreadPool>> = OnceLock::new();
    match POOL.get_or_init(|| build_pool(0, "locus-engine")) {
        Some(pool) => pool.install(work),
        None => work(),
    }
}

/// Like [`on_engine_stack`], on a small pool of its own: for short interactive requests
/// (previews, hover) that must not queue behind long scene work occupying the engine pool.
/// Results are the same; only the threads differ.
#[cfg(not(target_arch = "wasm32"))]
pub fn on_interactive_stack<T: Send>(work: impl FnOnce() -> T + Send) -> T {
    use std::sync::OnceLock;
    static POOL: OnceLock<Option<rayon::ThreadPool>> = OnceLock::new();
    match POOL.get_or_init(|| build_pool(2, "locus-interactive")) {
        Some(pool) => pool.install(work),
        None => work(),
    }
}

/// WebAssembly has a single thread, whose stack is linked at [`STACK_BYTES`].
#[cfg(target_arch = "wasm32")]
pub fn on_engine_stack<T>(work: impl FnOnce() -> T) -> T {
    work()
}

/// WebAssembly has a single thread: nothing to queue behind.
#[cfg(target_arch = "wasm32")]
pub fn on_interactive_stack<T>(work: impl FnOnce() -> T) -> T {
    work()
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    #[test]
    fn interactive_work_does_not_wait_for_a_busy_engine_pool() {
        use std::sync::mpsc;
        let (started, running) = mpsc::channel::<()>();
        // Occupy every thread of the engine pool until released.
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
        let blockers: Vec<_> = (0..threads)
            .map(|_| {
                let started = started.clone();
                let (tx, rx) = mpsc::channel::<()>();
                let handle = std::thread::spawn(move || {
                    on_engine_stack(move || {
                        started.send(()).ok();
                        rx.recv().ok();
                    })
                });
                (tx, handle)
            })
            .collect();
        for _ in 0..threads {
            running.recv().unwrap();
        }
        assert_eq!(on_interactive_stack(|| 7), 7);
        for (tx, handle) in blockers {
            tx.send(()).ok();
            handle.join().unwrap();
        }
    }
}
