mod alerts;
mod daemon;

#[tokio::main(worker_threads = 2)]
async fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    daemon::start().await
}
// eval "$(dbus-launch --sh-syntax)"
// export XDG_CURRENT_DESKTOP=ferron XDG_SESSION_TYPE=wayland
// dbus-update-activation-environment XDG_CURRENT_DESKTOP=ferron XDG_SESSION_TYPE=wayland WAYLAND_DISPLAY="$WAYLAND_DISPLAY"
// pkill -f xdg-desktop-portal
// cargo run -p ferron-services &
// cargo run -p ferron-settings
