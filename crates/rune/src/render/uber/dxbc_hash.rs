// Written by `cargo run -p rune --example regen_dxbc` on Windows, the one way to regenerate the uber bytecode:
// it also writes the pinned fragments and their hashes (dxbc_pinned_hash.rs), which nothing else updates.
pub(super) const UBER_DXBC_WGSL_BLAKE3: &str = "afdb4cebec51773fba1fa2bd057f11b65dc1d7ddb367c24b91040d82102a33d4";
pub(super) const UBER_DXBC_ABI_FNV64: u64 = 0x6b9932e7795ec011;
#[cfg(test)]
pub(super) const UBER_DXBC_HLSL_BLAKE3: &str = "9dc6a1518d2f9fae8c920f1e8e0fc2978412b5dc7663f190a606cdc3af988faf";
#[cfg(test)]
pub(super) const UBER_DXBC_DUAL_HLSL_BLAKE3: &str = "dc2f29eb699541f51ec2951ad1a93c914eb950e51d3edac7471167fb28fe04fa";
