use embed_manifest::manifest::{DpiAwareness, SupportedOS::{Windows10, Windows8}};
use embed_manifest::{embed_manifest, new_manifest};

fn main() {
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        // Per-monitor DPI and Windows 8+ compatibility (needed for layered child windows).
        embed_manifest(
            new_manifest("Mote")
                .supported_os(Windows8..=Windows10)
                .dpi_awareness(DpiAwareness::PerMonitorV2),
        )
        .expect("unable to embed manifest");
    }
    println!("cargo:rerun-if-changed=build.rs");
}
