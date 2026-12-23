//! The background surface belongs to the graphical session, independently
//! of the Settings window and the D-Bus settings service.
fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    ferron_services::services::display::wallpaper::run()
}
