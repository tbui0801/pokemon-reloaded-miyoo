#[cfg_attr(feature = "nightly-rustdoc", doc(cfg(target_os = "windows")))]
#[cfg_attr(not(feature = "nightly-rustdoc"), cfg(target_os = "windows"))]
pub mod win32;

#[cfg(target_os = "windows")]
pub(crate) use win32 as imp;

#[cfg_attr(feature = "nightly-rustdoc", doc(cfg(target_os = "linux")))]
#[cfg_attr(not(feature = "nightly-rustdoc"), cfg(all(target_os = "linux", not(target_arch = "arm"))))]
pub mod linux;

#[cfg(all(target_os = "linux", not(target_arch = "arm")))]
pub(crate) use linux as imp;

#[cfg_attr(not(feature = "nightly-rustdoc"), cfg(any(target_os = "android", all(target_os = "linux", target_arch = "arm"))))]
pub mod android;

#[cfg(any(target_os = "android", all(target_os = "linux", target_arch = "arm")))]
pub(crate) use android as imp;
