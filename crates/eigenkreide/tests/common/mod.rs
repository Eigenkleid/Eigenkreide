// SPDX-License-Identifier: MPL-2.0
use eframe::egui::mutex::RwLock;
use eframe::egui_wgpu::{RenderState, Renderer, RendererOptions};
use egui_kittest::wgpu::{create_render_state, default_wgpu_setup};
use std::sync::{Arc, OnceLock};

/// All tests of a program share one device: the Vulkan loader can crash when threads make and remove instances.
pub fn gpu() -> RenderState {
    static STATE: OnceLock<RenderState> = OnceLock::new();
    let state = STATE.get_or_init(|| create_render_state(default_wgpu_setup(), RendererOptions::PREDICTABLE));
    let renderer = Renderer::new(&state.device, state.target_format, RendererOptions::PREDICTABLE);
    RenderState { renderer: Arc::new(RwLock::new(renderer)), ..state.clone() }
}

/// A folder for the programs of the tests, without files of other programs.
#[allow(dead_code)]
pub fn folder() -> std::path::PathBuf {
    let f = std::env::temp_dir().join("eigenkreide-tests");
    std::fs::create_dir_all(&f).unwrap();
    f
}
