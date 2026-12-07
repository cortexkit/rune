// Written by `cargo run -p rune --example regen_dxbc` on Windows, the one way to regenerate the uber bytecode:
// it also writes the pinned fragments and their hashes (dxbc_pinned_hash.rs), which nothing else updates.
pub(super) const UBER_DXBC_WGSL_BLAKE3: &str = "2fc524f02636623fee515e3d24b0e2e0a3c15d00c964cd470eac0e47b67af2da";
pub(super) const UBER_DXBC_ABI_FNV64: u64 = 0x6b9932e7795ec011;
#[cfg(test)]
pub(super) const UBER_DXBC_HLSL_BLAKE3: &str = "1ab7c5c883d81ca1c15a808e7ff9ef2a7057bbead92f9248a36e2662239edafd";
#[cfg(test)]
pub(super) const UBER_DXBC_DUAL_HLSL_BLAKE3: &str = "f156fee8087dac2820880a032404cbcdd9680f9ed560a1f326aa078bbe9801b7";
