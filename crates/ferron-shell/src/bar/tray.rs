//! StatusNotifier host. Only decoded icons and menu models cross into the Wayland loop.
use super::global_menu::{MenuAction, MenuItem, clean_mnemonic};
use calloop::channel::Sender;
use ferron_services::services::notifications::icon;
use ferron_ui::gfx::{Canvas, Color, Rect};
use image::{
    RgbaImage,
    imageops::{FilterType, resize},
};
use std::time::Duration;
use system_tray::{
    client::Client,
    item::{IconPixmap, Status, StatusNotifierItem},
    menu::{self, MenuType, ToggleState, ToggleType},
};
use tokio::sync::mpsc::{Receiver, Sender as Requests};
use zbus::{Connection, Proxy};

#[derive(PartialEq)]
pub struct Item {
    pub address: String,
    pub menu_path: Option<String>,
    pub menu_only: bool,
    pub items: Vec<MenuItem>,
    attention: bool,
    image: Option<RgbaImage>,
    initial: String,
}

pub enum Action {
    Activate(i32, i32),
    Secondary(i32, i32),
    Context(i32, i32),
    Scroll(i32, &'static str),
    AboutToShow(String, i32),
}
pub type Request = (String, Action);
pub type Tx = Requests<Request>;

fn pixmap(maps: &[IconPixmap]) -> Option<RgbaImage> {
    let p = maps
        .iter()
        .filter(|p| {
            (1..=1024).contains(&p.width)
                && (1..=1024).contains(&p.height)
                && p.pixels.len() == (p.width * p.height * 4) as usize
        })
        .min_by_key(|p| (p.width - 36).abs())?;
    let mut pixels = p.pixels.clone();
    for px in pixels.chunks_exact_mut(4) {
        // SNI pixmaps use network-order ARGB. Canvas expects premultiplied channels.
        px.rotate_left(1);
        let a = px[3] as u16;
        for c in &mut px[..3] {
            *c = ((*c as u16 * a + 127) / 255) as u8;
        }
    }
    RgbaImage::from_raw(p.width as u32, p.height as u32, pixels)
}

fn image_for(item: &StatusNotifierItem, attention: bool) -> Option<RgbaImage> {
    let named = |name: &str, app: &str| {
        let icon = icon::resolve_app_icon(name, app)?;
        RgbaImage::from_raw(icon.width, icon.height, icon.rgba)
    };
    let mut img = attention
        .then(|| {
            item.attention_icon_pixmap
                .as_deref()
                .and_then(pixmap)
                .or_else(|| named(item.attention_icon_name.as_deref()?, ""))
        })
        .flatten()
        .or_else(|| item.icon_pixmap.as_deref().and_then(pixmap))
        .or_else(|| named(item.icon_name.as_deref().unwrap_or_default(), &item.id))?;
    if let Some(badge) = item
        .overlay_icon_pixmap
        .as_deref()
        .and_then(pixmap)
        .or_else(|| named(item.overlay_icon_name.as_deref()?, ""))
    {
        let size = img.width().min(img.height()).max(2) / 2;
        let badge = resize(&badge, size, size, FilterType::Triangle);
        let (x, y) = (img.width() - size, img.height() - size);
        for (i, j, p) in badge.enumerate_pixels() {
            let dst = img.get_pixel_mut(x + i, y + j);
            for c in 0..4 {
                dst[c] = p[c].saturating_add((dst[c] as u16 * (255 - p[3] as u16) / 255) as u8);
            }
        }
    }
    Some(
        image::DynamicImage::ImageRgba8(img)
            .thumbnail(48, 48)
            .into_rgba8(),
    )
}

fn menu_items(rows: &[menu::MenuItem], address: &str, path: &str) -> Vec<MenuItem> {
    rows.iter()
        .filter(|r| r.visible)
        .map(|row| {
            let separator = matches!(row.menu_type, MenuType::Separator);
            MenuItem {
                id: row.id,
                label: clean_mnemonic(row.label.as_deref().unwrap_or_default()),
                shortcut: row
                    .shortcut
                    .as_ref()
                    .and_then(|v| v.first())
                    .map(|s| s.join("+"))
                    .unwrap_or_default(),
                enabled: row.enabled && !separator,
                separator,
                checked: (!matches!(row.toggle_type, ToggleType::CannotBeToggled))
                    .then(|| matches!(row.toggle_state, ToggleState::On)),
                children: menu_items(&row.submenu, address, path),
                action: (row.enabled && !separator).then(|| MenuAction::Dbus {
                    service: address.into(),
                    path: path.into(),
                    id: row.id,
                }),
            }
        })
        .collect()
}

impl Item {
    pub fn draw(
        &self,
        cv: &mut Canvas<'_>,
        fonts: &mut ferron_ui::font::Fonts,
        rect: Rect,
        scale: f32,
    ) {
        let size = (16. * scale).round() as u32;
        let cx = rect.x + rect.w / 2;
        let cy = rect.h / 2;
        if let Some(image) = &self.image {
            let ratio = size as f32 / image.width().max(image.height()) as f32;
            let w = (image.width() as f32 * ratio).round().max(1.) as u32;
            let h = (image.height() as f32 * ratio).round().max(1.) as u32;
            let img = resize(image, w, h, FilterType::Triangle);
            let pixels: Vec<_> = img
                .pixels()
                .map(|p| u32::from_be_bytes([p[3], p[0], p[1], p[2]]))
                .collect();
            cv.blit_premul(
                cx - w as i32 / 2,
                cy - h as i32 / 2,
                w as i32,
                h as i32,
                &pixels,
            );
        } else {
            let r = size as i32 / 2;
            cv.fill_rounded_rect(
                Rect::new(cx - r, cy - r, r * 2, r * 2),
                r as f32,
                Color::rgb(82, 100, 132),
            );
            let px = (11. * scale) as u16;
            let w = fonts.measure(px, &self.initial).0;
            fonts.draw(
                cv,
                cx - w / 2,
                cy + (4. * scale) as i32,
                px,
                Color::WHITE,
                &self.initial,
            );
        }
        if self.attention {
            let d = (5. * scale).round() as i32;
            cv.fill_rounded_rect(
                Rect::new(cx + d, cy - d * 2, d, d),
                d as f32 / 2.,
                Color::rgb(255, 77, 80),
            );
        }
    }
}

async fn dispatch(conn: &Connection, (address, action): Request) -> zbus::Result<()> {
    if let Action::AboutToShow(path, id) = action {
        Proxy::new(
            conn,
            address.as_str(),
            path.as_str(),
            "com.canonical.dbusmenu",
        )
        .await?
        .call_method("AboutToShow", &(id,))
        .await?;
        return Ok(());
    }
    // The tray client keys items by bus name. Recover nonstandard registered object paths.
    let watcher = "org.kde.StatusNotifierWatcher";
    let registrations: Vec<String> = Proxy::new(conn, watcher, "/StatusNotifierWatcher", watcher)
        .await?
        .get_property("RegisteredStatusNotifierItems")
        .await?;
    let path = registrations
        .iter()
        .find_map(|s| s.strip_prefix(&address).filter(|p| p.starts_with('/')))
        .unwrap_or("/StatusNotifierItem");
    let proxy = Proxy::new(conn, address.as_str(), path, "org.kde.StatusNotifierItem").await?;
    match action {
        Action::Activate(x, y) => proxy.call_method("Activate", &(x, y)).await?,
        Action::Context(x, y) => proxy.call_method("ContextMenu", &(x, y)).await?,
        Action::Secondary(x, y) => proxy.call_method("SecondaryActivate", &(x, y)).await?,
        Action::Scroll(delta, direction) => {
            proxy.call_method("Scroll", &(delta, direction)).await?
        }
        Action::AboutToShow(..) => unreachable!(),
    };
    Ok(())
}

pub async fn service(tx: Sender<Vec<Item>>, mut requests: Receiver<Request>) {
    let conn = match Connection::session().await {
        Ok(c) => c,
        Err(e) => {
            eprintln!("Tray bus unavailable: {e}");
            return;
        }
    };
    tokio::spawn(async move {
        while let Some(req) = requests.recv().await {
            match tokio::time::timeout(Duration::from_secs(2), dispatch(&conn, req)).await {
                Ok(Ok(())) => {}
                Ok(Err(e)) => eprintln!("Tray action: {e}"),
                Err(_) => eprintln!("Tray action timed out"),
            }
        }
    });
    loop {
        let client = match Client::new().await {
            Ok(c) => c,
            Err(e) => {
                eprintln!("Tray watcher: {e}");
                tokio::time::sleep(Duration::from_secs(5)).await;
                continue;
            }
        };
        let mut events = client.subscribe();
        loop {
            let data = client.items();
            let snapshot = tokio::task::spawn_blocking(move || {
                let mut rows = data
                    .lock()
                    .ok()?
                    .iter()
                    .filter(|(_, (item, _))| !matches!(item.status, Status::Passive))
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect::<Vec<_>>();
                rows.sort_by(|(a, (x, _)), (b, (y, _))| x.id.cmp(&y.id).then(a.cmp(b)));
                Some(
                    rows.into_iter()
                        .map(|(address, (item, menu))| {
                            let attention = matches!(item.status, Status::NeedsAttention);
                            let menu_path = item
                                .menu
                                .clone()
                                .filter(|p| p.starts_with('/') && p != "/NO_DBUSMENU");
                            let items = menu
                                .as_ref()
                                .zip(menu_path.as_deref())
                                .map(|(m, p)| menu_items(&m.submenus, &address, p))
                                .unwrap_or_default();
                            Item {
                                address,
                                attention,
                                menu_path,
                                items,
                                menu_only: item.item_is_menu,
                                image: image_for(&item, attention),
                                initial: item
                                    .id
                                    .chars()
                                    .next()
                                    .unwrap_or('?')
                                    .to_ascii_uppercase()
                                    .to_string(),
                            }
                        })
                        .collect(),
                )
            })
            .await;
            if let Ok(Some(items)) = snapshot {
                if tx.send(items).is_err() {
                    return;
                }
            }
            if matches!(
                events.recv().await,
                Err(tokio::sync::broadcast::error::RecvError::Closed)
            ) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(24)).await;
            while events.try_recv().is_ok() {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn topbar_preserves_status_notifier_colors_and_attention_badges() {
        use crate::bar::{
            preferences,
            topbar::{self, HoverTarget},
        };
        use ferron_themes::ThemeKind;
        let item = Item {
            address: String::new(),
            menu_path: None,
            menu_only: false,
            items: vec![],
            attention: true,
            image: Some(RgbaImage::from_fn(16, 16, |x, _| {
                image::Rgba(if x < 8 {
                    [20, 90, 215, 255]
                } else {
                    [25, 180, 65, 255]
                })
            })),
            initial: "A".into(),
        };
        let mut fonts = ferron_ui::font::Fonts::new();
        for (theme, black) in [(ThemeKind::Black, false), (ThemeKind::White, true)] {
            let mut pixels = vec![0; 800 * 28];
            topbar::draw(
                &mut Canvas::new(&mut pixels, 800, 28),
                &mut fonts,
                &mut Default::default(),
                &mut Default::default(),
                None,
                false,
                None,
                &Default::default(),
                std::slice::from_ref(&item),
                &[preferences::Item::Tray],
                &[],
                crate::dynamic_island::Placement::Hidden,
                true,
                HoverTarget::None,
                1.,
                HoverTarget::Tray(0),
                false,
                black,
                theme,
            );
            for color in [0xff145ad7, 0xff19b441, 0xffff4d50] {
                assert!(pixels.contains(&color));
            }
        }
    }

    #[test]
    fn validates_and_premultiplies_pixmaps() {
        let bad = IconPixmap {
            width: i32::MAX,
            height: 5,
            pixels: vec![],
        };
        assert!(pixmap(&[bad]).is_none());
        let p = IconPixmap {
            width: 1,
            height: 1,
            pixels: vec![128, 255, 100, 0],
        };
        assert_eq!(pixmap(&[p]).unwrap().into_raw(), [128, 50, 0, 128]);
    }
    #[test]
    fn skips_hidden_actions_and_preserves_checked_state() {
        let rows = [
            menu::MenuItem::default(),
            menu::MenuItem {
                id: 8,
                visible: true,
                enabled: true,
                label: Some("_Show".into()),
                toggle_type: ToggleType::Checkmark,
                toggle_state: ToggleState::On,
                ..Default::default()
            },
        ];
        let items = menu_items(&rows, ":1.42", "/Menu");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].label, "Show");
        assert_eq!(items[0].checked, Some(true));
        assert!(matches!(
            items[0].action,
            Some(MenuAction::Dbus { id: 8, .. })
        ));
    }
}

#[cfg(test)]
mod integration {
    use super::*;
    struct TestItem(
        tokio::sync::mpsc::UnboundedSender<String>,
        std::sync::Arc<std::sync::atomic::AtomicBool>,
    );

    #[zbus::interface(name = "org.kde.StatusNotifierItem")]
    impl TestItem {
        #[zbus(property)]
        fn id(&self) -> &str {
            "FerronTrayTest"
        }
        #[zbus(property)]
        fn category(&self) -> &str {
            "ApplicationStatus"
        }
        #[zbus(property)]
        fn status(&self) -> &str {
            if self.1.load(std::sync::atomic::Ordering::Relaxed) {
                "NeedsAttention"
            } else {
                "Active"
            }
        }
        #[zbus(property)]
        fn icon_pixmap(&self) -> Vec<(i32, i32, Vec<u8>)> {
            vec![(1, 1, vec![255, 31, 120, 45])]
        }
        fn activate(&self, x: i32, y: i32) {
            let _ = self.0.send(format!("activate {x} {y}"));
        }
        fn secondary_activate(&self, x: i32, y: i32) {
            let _ = self.0.send(format!("secondary {x} {y}"));
        }
        fn context_menu(&self, x: i32, y: i32) {
            let _ = self.0.send(format!("menu {x} {y}"));
        }
        fn scroll(&self, d: i32, axis: &str) {
            let _ = self.0.send(format!("scroll {d} {axis}"));
        }
    }

    #[test]
    #[ignore = "registers a temporary StatusNotifierItem on the session bus"]
    fn session_bus_roundtrip() {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                tokio::time::timeout(Duration::from_secs(10), async {
                    let (tx, rx) = calloop::channel::channel();
                    let (actions, requests) = tokio::sync::mpsc::channel(8);
                    let host = tokio::spawn(service(tx, requests));
                    while rx.try_recv().is_err() {
                        tokio::time::sleep(Duration::from_millis(20)).await;
                    }
                    let bus = Connection::session().await.unwrap();
                    let (calls, mut seen) = tokio::sync::mpsc::unbounded_channel();
                    let path = "/FerronTestItem";
                    let attention = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
                    bus.object_server()
                        .at(path, TestItem(calls, attention.clone()))
                        .await
                        .unwrap();
                    let address = bus.unique_name().unwrap().to_string();
                    let watcher = "org.kde.StatusNotifierWatcher";
                    let proxy = Proxy::new(&bus, watcher, "/StatusNotifierWatcher", watcher)
                        .await
                        .unwrap();
                    assert!(
                        proxy
                            .get_property::<bool>("IsStatusNotifierHostRegistered")
                            .await
                            .unwrap()
                    );
                    proxy
                        .call_method("RegisterStatusNotifierItem", &(path,))
                        .await
                        .unwrap();
                    loop {
                        if let Ok(items) = rx.try_recv() {
                            if let Some(item) = items.iter().find(|item| item.address == address) {
                                assert_eq!(
                                    item.image.as_ref().unwrap().get_pixel(0, 0).0,
                                    [31, 120, 45, 255]
                                );
                                break;
                            }
                        }
                        tokio::time::sleep(Duration::from_millis(20)).await;
                    }
                    for (action, expected) in [
                        (Action::Activate(2, 3), "activate 2 3"),
                        (Action::Secondary(1, 2), "secondary 1 2"),
                        (Action::Context(3, 4), "menu 3 4"),
                        (Action::Scroll(120, "vertical"), "scroll 120 vertical"),
                    ] {
                        actions.send((address.clone(), action)).await.unwrap();
                        assert_eq!(seen.recv().await.as_deref(), Some(expected));
                    }
                    attention.store(true, std::sync::atomic::Ordering::Relaxed);
                    bus.emit_signal(
                        None::<&str>,
                        path,
                        "org.kde.StatusNotifierItem",
                        "NewStatus",
                        &("NeedsAttention",),
                    )
                    .await
                    .unwrap();
                    loop {
                        if rx.try_recv().is_ok_and(|items| {
                            items.iter().any(|i| i.address == address && i.attention)
                        }) {
                            break;
                        }
                        tokio::time::sleep(Duration::from_millis(20)).await;
                    }
                    drop(proxy);
                    drop(bus);
                    loop {
                        if let Ok(items) = rx.try_recv() {
                            if items.iter().all(|item| item.address != address) {
                                break;
                            }
                        }
                        tokio::time::sleep(Duration::from_millis(20)).await;
                    }
                    host.abort();
                })
                .await
                .expect("status notifier roundtrip timed out");
            });
    }
}
