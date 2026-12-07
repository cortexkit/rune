// Written by `cargo run -p rune --example regen_dxbc` on Windows with uber.fs-k0/k1/k2.dxbc; nothing else writes them.
/// BLAKE3 of the WGSL each pinned fragment was compiled from (render/variant.rs `pinned_wgsl`, `PINNED` order).
pub(super) const UBER_DXBC_PINNED_WGSL_BLAKE3: [&str; 3] = ["0e1d8dc7d887fe191a7413e329106b2df98fd2453a7c6afe04885618c6bc26cd", "c0cd9900c2762a065df861b269b2ab6dc7801e05a703c21da4831efc27d477d8", "f5234404fddb0e151291bd2d07eee57b91a1fe5b5d12ed1fd8d8f01023dc8be0"];
/// BLAKE3 of each pinned fragment's file, and of the `uber.vs.dxbc` it was compiled beside.
pub(super) const UBER_DXBC_PINNED_FS_BLAKE3: [&str; 3] = ["88d100f3586573be256a3f3b8663e647ac99be07c37836f130f6f90b6e92a2ee", "425b4080fc0ae702d91bb42e8021b209a9c32749404c8595e8b1e904bf6e51c1", "fbadfc1591fa8091feceadc37057d08c6804d41bd846783929c4379111dfad1c"];
pub(super) const UBER_DXBC_PINNED_VS_BLAKE3: &str = "e6a25a34357594d88ffdbe2f8f6e242ee9b42aa46005cc71d067b4891bbdd42c";
