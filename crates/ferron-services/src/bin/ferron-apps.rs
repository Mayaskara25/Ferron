use ferron_services::services::applications::ApplicationManager;
fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    // Keep GIO's desktop catalog and monitors out of the long-lived service.
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some("--list-applications") => {
            serde_json::to_writer(
                std::io::stdout().lock(),
                &ApplicationManager::new().list_applications()?,
            )?;
            Ok(())
        }
        Some("--launch-application") => {
            ApplicationManager::new()
                .launch_application(&args.next().ok_or("missing desktop ID")?)?;
            Ok(())
        }
        _ => Err("expected an application command".into()),
    }
}
