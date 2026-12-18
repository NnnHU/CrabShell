#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod files;
mod fonts;
mod i18n;
mod icons;
mod sessions;
mod settings;
mod ssh_tools;
mod tab;
mod term_view;
mod theme;
mod transfer;
mod widgets;

use std::time::Instant;

use eframe::egui;

fn main() -> eframe::Result {
    env_logger::init();

    let started = Instant::now();
    let preferred = renderer();
    match run(preferred, started) {
        // winit forbids creating a second EventLoop in the same process, so falling
        // back to the other renderer re-execs with CRABSHELL_RENDERER set.
        Err(error)
            if preferred == default_renderer()
                && std::env::var_os("CRABSHELL_RENDERER").is_none()
                && std::env::var_os("CRABSHELL_NO_FALLBACK").is_none() =>
        {
            let fallback = other(preferred);
            eprintln!("CrabShell: the {preferred:?} renderer could not start ({error}); trying {fallback:?}");
            let name = if fallback == eframe::Renderer::Glow { "glow" } else { "wgpu" };
            if let Ok(exe) = std::env::current_exe()
                && let Ok(status) = std::process::Command::new(exe)
                    .args(std::env::args_os().skip(1))
                    .env("CRABSHELL_RENDERER", name)
                    .env("CRABSHELL_NO_FALLBACK", "1")
                    .status()
            {
                std::process::exit(status.code().unwrap_or(1));
            }
            Err(error)
        },
        result => result,
    }
}

fn run(renderer: eframe::Renderer, started: Instant) -> eframe::Result {
    let initial = settings::Settings::load();
    let [w, h] = initial.window_size;
    let icon_rgba = decode_icon();
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("CrabShell")
        .with_app_id("crabshell")
        .with_inner_size([w.clamp(720.0, 3840.0), h.clamp(480.0, 2160.0)])
        .with_min_inner_size([720.0, 480.0]);
    if let Some((rgba, width, height)) = &icon_rgba {
        viewport = viewport.with_icon(std::sync::Arc::new(egui::IconData { rgba: rgba.clone(), width: *width, height: *height }));
    }
    let options = eframe::NativeOptions {
        viewport,
        // Ctrl+C, Ctrl+V and Ctrl+X belong to the shell, not to the clipboard.
        clipboard_shortcuts: false,
        // The app installs the font fallbacks itself, with its own before the system's.
        system_font_fallback: false,
        renderer,
        wgpu_options: wgpu_options(),
        ..Default::default()
    };
    // Starting this before the window exists gives it the time the graphics take.
    let fonts = fonts::providers();
    eframe::run_native(
        "CrabShell",
        options,
        Box::new(move |cc| Ok(Box::new(app::App::new(cc, started, fonts, icon_rgba)))),
    )
}

/// Decode the embedded Crab-Shell PNG icon into RGBA pixels.
fn decode_icon() -> Option<(Vec<u8>, u32, u32)> {
    let bytes: &[u8] = include_bytes!("../assets/icon.png");
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::ALPHA);
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0u8; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    buf.truncate(info.buffer_size());
    Some((buf, info.width, info.height))
}

/// The renderer each platform starts with.
///
/// On Linux, wgpu loads every Vulkan driver installed on the system to look
/// for a graphics adapter. With Mesa's drivers that costs over 100 MB of
/// memory, which OpenGL does not spend. Elsewhere wgpu is the safer choice:
/// Windows remote desktops and macOS do not promise a working OpenGL.
fn default_renderer() -> eframe::Renderer {
    if cfg!(target_os = "linux") {
        eframe::Renderer::Glow
    } else {
        eframe::Renderer::Wgpu
    }
}

fn other(renderer: eframe::Renderer) -> eframe::Renderer {
    if renderer == eframe::Renderer::Glow {
        eframe::Renderer::Wgpu
    } else {
        eframe::Renderer::Glow
    }
}

/// `CRABSHELL_RENDERER` is `glow` or `wgpu` to override the default.
fn renderer() -> eframe::Renderer {
    match std::env::var("CRABSHELL_RENDERER").as_deref() {
        Ok("glow") => eframe::Renderer::Glow,
        Ok("wgpu") => eframe::Renderer::Wgpu,
        _ => default_renderer(),
    }
}

/// Which graphics APIs wgpu may use; `CRABSHELL_BACKEND` is `gl` or `vulkan`.
fn wgpu_options() -> eframe::egui_wgpu::WgpuConfiguration {
    use eframe::egui_wgpu::{WgpuConfiguration, WgpuSetup, wgpu::Backends};

    let mut config = WgpuConfiguration::default();
    if let WgpuSetup::CreateNew(mut setup) = config.wgpu_setup {
        setup.instance_descriptor.backends = match std::env::var("CRABSHELL_BACKEND").as_deref() {
            Ok("gl") => Backends::GL,
            Ok("vulkan") => Backends::VULKAN,
            _ => setup.instance_descriptor.backends,
        };
        config.wgpu_setup = WgpuSetup::CreateNew(setup);
    }
    config
}
