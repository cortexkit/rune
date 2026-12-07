// Written by `cargo run -p rune --example regen_dxbc` on Windows, the one way to regenerate the uber bytecode:
// it also writes the pinned fragments and their hashes (dxbc_pinned_hash.rs), which nothing else updates.
pub const UBER_DXBC_WGSL_BLAKE3: &str = "8db32278870d6dbacdf87d331754ad828b645e9868d7112621c93c7da704de00";
pub const UBER_DXBC_ABI_FNV64: u64 = 0xbc5bf311530ef8f0;
#[cfg(any(test, feature = "test-hooks"))]
pub const UBER_DXBC_HLSL_BLAKE3: &str = "f14f5bb1f89fc8d57907ed76338a00c4c84572961d010aaab391ddf150f77fdd";
#[cfg(any(test, feature = "test-hooks"))]
pub const UBER_DXBC_DUAL_HLSL_BLAKE3: &str = "0c0c1212ae4bef9547cb764596d5647013094967d14dcf05ee0ac5eb2b6eba15";
