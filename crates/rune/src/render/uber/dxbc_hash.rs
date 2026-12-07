// Written by `cargo run -p rune --example regen_dxbc` on Windows, the one way to regenerate the uber bytecode:
// it also writes the pinned fragments and their hashes (dxbc_pinned_hash.rs), which nothing else updates.
pub(super) const UBER_DXBC_WGSL_BLAKE3: &str = "5faee9d6cbb9f0000a00ae3395240beb9056ac177272becabc5183d029232c02";
pub(super) const UBER_DXBC_ABI_FNV64: u64 = 0x6b9932e7795ec011;
#[cfg(test)]
pub(super) const UBER_DXBC_HLSL_BLAKE3: &str = "c002d41800203511a96aec00580c95b81b69a76b54e45a23a2b66878f539a2e4";
#[cfg(test)]
pub(super) const UBER_DXBC_DUAL_HLSL_BLAKE3: &str = "6fbdb6095ecaa49f6987f1fac9be52b1a4ffea2cfed4aa0cbc2135d406a8bf6a";
