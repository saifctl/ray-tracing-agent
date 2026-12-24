//! The engine, shared by the desktop program and the browser.

pub mod camera;
#[cfg(any(target_arch = "wasm32", test))]
mod gpu;
pub mod render;
pub mod scene;
pub mod tree;
#[cfg(target_arch = "wasm32")]
mod web;
