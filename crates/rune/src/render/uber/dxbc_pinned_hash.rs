// Written by `cargo run -p rune --example regen_dxbc` on Windows with uber.fs-k0/k1/k2.dxbc; nothing else writes them.
/// BLAKE3 of the WGSL each pinned fragment was compiled from (render/variant.rs `pinned_wgsl`, `PINNED` order).
pub(super) const UBER_DXBC_PINNED_WGSL_BLAKE3: [&str; 3] = ["6317fd8d2ac8fa091c6d9e846e0bad29d9087243a7ec09aa9b1cd3a159bf7501", "2846ce425d4ee462ae5f0f63bc6d1c3f2e744d65956d0cdf2fde64a65fb186e1", "e7e5d7894d18bb8b0752288111c17d2fd9c33db262be5a6f01648aa591d42b90"];
/// BLAKE3 of each pinned fragment's file, and of the `uber.vs.dxbc` it was compiled beside.
pub(super) const UBER_DXBC_PINNED_FS_BLAKE3: [&str; 3] = ["88d100f3586573be256a3f3b8663e647ac99be07c37836f130f6f90b6e92a2ee", "425b4080fc0ae702d91bb42e8021b209a9c32749404c8595e8b1e904bf6e51c1", "fbadfc1591fa8091feceadc37057d08c6804d41bd846783929c4379111dfad1c"];
pub(super) const UBER_DXBC_PINNED_VS_BLAKE3: &str = "e6a25a34357594d88ffdbe2f8f6e242ee9b42aa46005cc71d067b4891bbdd42c";
