fn main() {
    println!(
        "quickshell-win v{} ({})",
        qs_core::crate_version(),
        qs_render::render_backend()
    );
}
