#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use thermalprint::ui::ThermalPrint;
fn main() -> eframe::Result {
    #[cfg(target_os = "macos")]
    thermalprint::macos::add_homebrew_to_path();
    // File managers start `thermalprint --thumbnail IN OUT SIZE`: no window, no logging setup.
    let args: Vec<String> = std::env::args().collect();
    if let Some(code) = thermalprint::thumbnail::run_from_args(&args) {
        std::process::exit(code);
    }
    // The return window starts `thermalprint --amazon-window STORE` to show Amazon's website.
    if let Some(code) = thermalprint::amazon_window::run_from_args(&args) {
        std::process::exit(code);
    }
    // `thermalprint COMMAND …` runs a command (or the MCP server) without opening a window.
    if let Some(code) = thermalprint::cli::run_from_args(&std::env::args_os().collect::<Vec<_>>()) {
        std::process::exit(code);
    }
    let _instance = if std::env::var_os("THERMALPRINT_SCREENSHOTS").is_none() {
        match thermalprint::background::acquire() {
            Ok(Some(lock)) => Some(lock),
            Ok(None) => return Ok(()),
            Err(error) => {
                eprintln!("Cannot start ThermalPrint: {error:#}");
                return Ok(());
            }
        }
    } else {
        None
    };
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "thermalprint=info".into()),
        )
        .init();
    let icon = image::load_from_memory(include_bytes!("../data/org.thermalprint.ThermalPrint.png"))
        .expect("bundled icon must decode")
        .to_rgba8();
    let icon = image::imageops::resize(&icon, 64, 64, image::imageops::FilterType::Lanczos3);
    let icon = eframe::egui::IconData {
        rgba: icon.into_raw(),
        width: 64,
        height: 64,
    };
    // Match snapd's exported desktop filename for Wayland and X11 grouping.
    let app_id = if std::env::var("SNAP_NAME").is_ok_and(|name| name == "thermalprint") {
        format!(
            "{}_thermalprint",
            std::env::var("SNAP_INSTANCE_NAME").unwrap_or_else(|_| "thermalprint".into())
        )
    } else {
        "org.thermalprint.ThermalPrint".into()
    };
    // Documentation captures may need a taller window to show a whole screen.
    let size = std::env::var("THERMALPRINT_SCREENSHOTS_SIZE")
        .ok()
        .and_then(|value| {
            let (w, h) = value.split_once('x')?;
            Some([w.parse::<f32>().ok()?, h.parse::<f32>().ok()?])
        })
        .filter(|[w, h]| (400. ..=3000.).contains(w) && (400. ..=3000.).contains(h))
        .unwrap_or([1240., 840.]);
    let viewport = eframe::egui::ViewportBuilder::default()
        .with_app_id(app_id)
        .with_inner_size(size)
        .with_min_inner_size([760.0, 560.0])
        .with_icon(icon);
    // ThermalPrint draws its own title bar. macOS keeps the native frame, with the content
    // drawn under a transparent title bar, so its own window buttons stay at the left.
    let viewport = if cfg!(target_os = "macos") {
        viewport
            .with_fullsize_content_view(true)
            .with_titlebar_shown(false)
            .with_title_shown(false)
    } else {
        viewport.with_decorations(false)
    };
    let options = eframe::NativeOptions {
        persist_window: std::env::var_os("THERMALPRINT_SCREENSHOTS").is_none(),
        viewport,
        #[cfg(target_os = "macos")]
        event_loop_builder: Some(Box::new(|builder| {
            use winit::platform::macos::EventLoopBuilderExtMacOS;
            // The default menu's Quit ends the process at once, skipping the prompt to
            // save a changed design. ⌘Q is handled by the app instead.
            builder.with_default_menu(false);
            thermalprint::macos::install();
        })),
        #[cfg(target_os = "linux")]
        event_loop_builder: (std::env::var_os("THERMALPRINT_SCREENSHOTS").is_none()
            && thermalprint::background::prefers_x11())
        .then(|| -> eframe::EventLoopBuilderHook {
            Box::new(|builder| {
                use winit::platform::x11::EventLoopBuilderExtX11;
                builder.with_x11();
            })
        }),
        ..Default::default()
    };
    eframe::run_native(
        "ThermalPrint",
        options,
        Box::new(|cc| Ok(Box::new(ThermalPrint::new(cc)))),
    )
}
