use cpui::{App, Bitmap, Color, Options, Style, Ui};
use futures::StreamExt;
use std::{
    io::{BufRead, BufReader},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

struct Prompt {
    icon: Bitmap,
    password: bool,
    start: Instant,
}
impl App for Prompt {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        let remaining = Duration::from_secs(35).saturating_sub(self.start.elapsed());
        if remaining.is_zero() {
            ui.close_window();
            return;
        }
        ui.request_repaint_after(remaining);
        let bg = if ui.theme().is_dark() {
            0x1d2330
        } else {
            0xf6f8ff
        };
        ui.container(
            Style::column()
                .fill()
                .p(20)
                .gap(10)
                .items_center()
                .rounded(20)
                .bg(Color::hex(bg)),
        )
        .children(|ui| {
            ui.image(&self.icon).size(64, 64).alt("Fingerprint");
            ui.heading(if self.password {
                "Use your password"
            } else {
                "Verify your fingerprint"
            })
            .text_size(19);
            if self.password {
                ui.text("Wait for the reader to time out.");
                ui.text("Enter your password in the original prompt.")
                    .muted();
            } else {
                ui.text("Touch the fingerprint reader to continue.");
                ui.text("Cancel dismisses this reminder.").muted();
            }
            ui.spacer();
            ui.container(Style::row().w_fill().gap(12)).children(|ui| {
                if ui
                    .button(if self.password { "Close" } else { "Cancel" })
                    .outline()
                    .w_fill()
                    .clicked()
                {
                    ui.close_window()
                }
                if !self.password && ui.button("Use Password").w_fill().clicked() {
                    self.password = true
                }
            });
        });
    }
}
pub fn popup() -> Result<(), cpui::Error> {
    use resvg::{tiny_skia::*, usvg};
    let tree = usvg::Tree::from_data(
        include_bytes!("../../ferron-themes/assets/icons/media/fingerprint.svg"),
        &Default::default(),
    )
    .unwrap();
    let mut pixels = Pixmap::new(96, 96).unwrap();
    resvg::render(&tree, Transform::identity(), &mut pixels.as_mut());
    for px in pixels.data_mut().chunks_exact_mut(4) {
        px[..3].copy_from_slice(&[60, 136, 255])
    }
    cpui::run(
        Options::new("Fingerprint")
            .app_id("ferron-auth")
            .size(370, 250)
            .centered()
            .always_on_top(true)
            .resizable(false)
            .decorations(false)
            .transparent(true),
        Prompt {
            icon: Bitmap::from_rgba(96, 96, pixels.take()).unwrap(),
            password: false,
            start: Instant::now(),
        },
    )
}

async fn reader() -> zbus::Result<()> {
    let bus = zbus::Connection::system().await?;
    let mut signals = zbus::MessageStream::for_match_rule(
        "type='signal',sender='net.reactivated.Fprint',interface='net.reactivated.Fprint.Device'",
        &bus,
        None,
    )
    .await?;
    let mut child: Option<std::process::Child> = None;
    loop {
        let next = if child.is_some() {
            match futures::future::select(
                signals.next(),
                futures_timer::Delay::new(Duration::from_millis(500)),
            )
            .await
            {
                futures::future::Either::Left((msg, _)) => msg,
                futures::future::Either::Right(_) => {
                    if let Some(p) = child.as_mut() {
                        if p.try_wait()?.is_some() {
                            child = None
                        }
                    }
                    continue;
                }
            }
        } else {
            signals.next().await
        };
        let Some(msg) = next else { break };
        let msg = msg?;
        match msg.header().member().map(|m| m.as_str()) {
            Some("VerifyFingerSelected") => {
                if child
                    .as_mut()
                    .is_none_or(|p| p.try_wait().ok().flatten().is_some())
                {
                    child = Command::new(std::env::current_exe()?)
                        .arg("--fingerprint")
                        .spawn()
                        .ok();
                }
            }
            Some("VerifyStatus") if msg.body().deserialize::<(String, bool)>()?.1 => {
                if let Some(mut p) = child.take() {
                    let _ = p.kill();
                    let _ = p.wait();
                }
            }
            _ => (),
        }
    }
    Ok(())
}
#[derive(Default)]
struct Exits {
    pending: Option<(u32, String)>,
}
impl Exits {
    fn parse(&mut self, line: &str) -> Option<String> {
        if let Some(rest) = line.strip_prefix("[bustd-closed] ") {
            let (pid, name) = rest.split_once(' ')?;
            pid.parse::<u32>().ok()?;
            return Some(name.to_owned());
        }
        // Support the previous daemon until the system service is upgraded.
        if let Some(rest) = line.strip_prefix("[LOG] Victim => pid: ") {
            let (pid, name) = rest.split_once(", comm: ")?;
            self.pending = Some((pid.parse().ok()?, name.split_once(", oom_score:")?.0.into()));
        }
        let pid = line
            .strip_prefix("[LOG] Process with PID ")?
            .strip_suffix(" has exited.")?
            .parse::<u32>()
            .ok()?;
        if self.pending.as_ref()?.0 == pid {
            return self.pending.take().map(|p| p.1);
        }
        None
    }
}
fn journal() -> std::io::Result<()> {
    let mut proc = Command::new("journalctl")
        .args([
            "-u",
            "bustd.service",
            "-n0",
            "-f",
            "-o",
            "cat",
            "--no-pager",
        ])
        .stdout(Stdio::piped())
        .spawn()?;
    let mut exits = Exits::default();
    for line in BufReader::new(proc.stdout.take().unwrap())
        .lines()
        .map_while(Result::ok)
    {
        if let Some(name) = exits.parse(&line) {
            let safe: String = name
                .chars()
                .filter(|c| !c.is_control() && !matches!(c, '<' | '>' | '&'))
                .take(48)
                .collect();
            let _ = Command::new("notify-send")
                .args([
                    "-a",
                    "Ferron",
                    "-i",
                    "dialog-warning",
                    "-t",
                    "8000",
                    "--",
                    "Low memory",
                    &format!("bustd closed {safe} to free memory."),
                ])
                .status();
        }
    }
    let _ = proc.kill();
    proc.wait()?;
    Ok(())
}
pub fn watch() -> ! {
    std::thread::spawn(|| {
        loop {
            if let Err(e) = journal() {
                eprintln!("{e}")
            }
            std::thread::sleep(Duration::from_secs(5))
        }
    });
    loop {
        if let Err(e) = futures::executor::block_on(reader()) {
            eprintln!("{e}")
        }
        std::thread::sleep(Duration::from_secs(5))
    }
}
#[test]
fn only_confirmed_exits() {
    let mut e = Exits::default();
    assert_eq!(
        e.parse("[LOG] Victim => pid: 10, comm: code, oom_score: 120"),
        None
    );
    assert_eq!(e.parse("[LOG] Process with PID 11 has exited."), None);
    assert_eq!(
        e.parse("[LOG] Process with PID 10 has exited.").as_deref(),
        Some("code")
    );
    assert_eq!(
        e.parse("[bustd-closed] 123 Web Content").as_deref(),
        Some("Web Content")
    );
}
