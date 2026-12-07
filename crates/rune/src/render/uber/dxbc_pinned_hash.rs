// Written by `cargo run -p rune --example regen_dxbc` on Windows with uber.fs-k0/k1/k2.dxbc; nothing else writes them.
/// BLAKE3 of the WGSL each pinned fragment was compiled from (render/variant.rs `pinned_wgsl`, `PINNED` order).
pub(super) const UBER_DXBC_PINNED_WGSL_BLAKE3: [&str; 3] = ["358ccd5caf657b95242cd815e0ff3cc59b01f7901c1eda544a333928629e678d", "64a1e9ba66094c9e39d758a6c0875a0331ef6bfde57e8e003bf161ce189031a3", "05acd8ed57a49b1c7e087e5169f739a45d990b035fe5cf313ef60f51dac140e8"];
/// BLAKE3 of each pinned fragment's file, and of the `uber.vs.dxbc` it was compiled beside.
pub(super) const UBER_DXBC_PINNED_FS_BLAKE3: [&str; 3] = ["d7563bca18952ddf4f01da4dd334f21c91431ba22a68408b2673433c468d577f", "c44b23a61fb9d1cade43e8822580403238a3e71fa52d9e7b864768626e36cc05", "8383fc43c6b0d105ad71e7c9c26e5329aa7bb1de21e8850bad698df85e18c4e8"];
pub(super) const UBER_DXBC_PINNED_VS_BLAKE3: &str = "e6a25a34357594d88ffdbe2f8f6e242ee9b42aa46005cc71d067b4891bbdd42c";
