//! Sparse desktop icons. Only occupied cells receive pointer input.
use super::*;
use ferron_themes::assets;
use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::LazyLock,
};

const CELL_W: i32 = 108;
const CELL_H: i32 = 94;
const EDGE: i32 = 12;
const FOLDER: &[u8] = include_bytes!("desktop-folder.svg");

pub(super) struct Entry {
    path: PathBuf,
    label: String,
    folder: bool,
}

pub(super) fn directory() -> Option<PathBuf> {
    let home = PathBuf::from(std::env::var_os("HOME")?);
    let dir = Command::new("xdg-user-dir")
        .arg("DESKTOP")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|path| PathBuf::from(path.trim_end()))
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| home.join("Desktop"));
    // XDG uses HOME to indicate a disabled desktop directory.
    (dir != home).then_some(dir)
}

pub(super) fn scan(dir: &Path) -> Vec<Entry> {
    let mut entries = Vec::new();
    if let Ok(list) = std::fs::read_dir(dir) {
        for file in list.flatten() {
            let label = file.file_name().to_string_lossy().into_owned();
            if label.starts_with('.') {
                continue;
            }
            let path = file.path();
            entries.push(Entry {
                folder: path.is_dir(),
                path,
                label,
            });
        }
    }
    entries.sort_by_cached_key(|e| (!e.folder, e.label.to_lowercase()));
    entries
}

pub(super) static MENU: LazyLock<Vec<MenuItem>> = LazyLock::new(|| {
    ["Open", "Show in Ferron Files", "Copy Path"]
        .into_iter()
        .enumerate()
        .map(|(id, label)| MenuItem {
            id: id as i32,
            label: label.into(),
            shortcut: String::new(),
            enabled: true,
            separator: false,
            checked: None,
            children: vec![],
            action: None,
        })
        .collect()
});

pub(super) fn run(path: PathBuf, action: usize) {
    std::thread::spawn(move || {
        let mut cmd = match action {
            0 if path.is_dir() => Command::new("rustyfiles"),
            0 => Command::new("xdg-open"),
            1 => Command::new("rustyfiles"),
            2 => Command::new("wl-copy"),
            _ => return,
        };
        let arg = if action == 1 {
            path.parent().unwrap_or(&path)
        } else {
            &path
        };
        if let Err(err) = cmd.arg(arg).status() {
            eprintln!("Desktop file action failed: {err}");
        }
    });
}

#[derive(Clone, Copy, PartialEq)]
struct Grid {
    rows: usize,
    cols: usize,
}
impl Grid {
    fn new(w: i32, h: i32) -> Self {
        let rows = ((h - 116) / CELL_H).max(1) as usize;
        let cols = ((w - 2 * EDGE) / CELL_W).max(1) as usize;
        Self { rows, cols }
    }
    fn size(self) -> (i32, i32) {
        (self.cols as i32 * CELL_W, self.rows as i32 * CELL_H)
    }
    fn capacity(self) -> usize {
        self.rows * self.cols
    }
    fn cell(self, i: usize) -> (i32, i32) {
        (
            ((self.cols - 1) - i / self.rows) as i32 * CELL_W,
            (i % self.rows) as i32 * CELL_H,
        )
    }
    fn hit(self, x: i32, y: i32) -> Option<usize> {
        let (w, h) = self.size();
        if !(0..w).contains(&x) || !(0..h).contains(&y) {
            return None;
        }
        Some((self.cols - 1 - (x / CELL_W) as usize) * self.rows + (y / CELL_H) as usize)
    }
}

type Positions = HashMap<String, (usize, usize)>;

fn layout(grid: Grid, items: &[Entry], saved: &Positions) -> Vec<usize> {
    let mut cells = vec![usize::MAX; items.len()];
    let pages = items.len().div_ceil(grid.capacity());
    let mut free = vec![true; pages * grid.capacity()];
    for (i, item) in items.iter().enumerate() {
        if let Some(&(col, row)) = saved.get(&item.label) {
            if col < pages * grid.cols && row < grid.rows {
                let slot = col * grid.rows + row;
                if free[slot] {
                    cells[i] = slot;
                    free[slot] = false;
                }
            }
        }
    }
    let mut remaining = (0..free.len()).filter(|&slot| free[slot]);
    for slot in &mut cells {
        if *slot == usize::MAX {
            *slot = remaining.next().unwrap();
        }
    }
    cells
}

struct Tile {
    index: usize,
    cell: usize,
    child: wayland_client::protocol::wl_subsurface::WlSubsurface,
    image: wl_surface::WlSurface,
}
impl Drop for Tile {
    fn drop(&mut self) {
        self.child.destroy();
        self.image.destroy();
    }
}
struct Grab {
    tile: usize,
    start: (f64, f64),
    moved: bool,
}
pub(super) struct Icons {
    pub layer: LayerSurface,
    grid: Grid,
    scale: i32,
    pub configured: bool,
    pub dirty: bool,
    page: usize,
    positions: Positions,
    file: PathBuf,
    tiles: Vec<Tile>,
    grab: Option<Grab>,
    viewport: Option<WpViewport>,
}

impl Drop for Icons {
    fn drop(&mut self) {
        self.tiles.clear();
        if let Some(viewport) = &self.viewport {
            viewport.destroy();
        }
    }
}

impl Icons {
    fn draw(
        &mut self,
        items: &[Entry],
        fonts: &mut Fonts,
        svgs: &mut SvgCache,
        shm: &Shm,
        compositor: &CompositorState,
        subsurfaces: &smithay_client_toolkit::subcompositor::SubcompositorState,
        qh: &QueueHandle<ShellApp>,
    ) {
        if !self.configured || !self.dirty {
            return;
        }
        let grid = self.grid;
        let s = self.scale;
        let (w, h) = grid.size();
        let parent = self.layer.wl_surface();
        let (bw, bh) = if let Some(vp) = &self.viewport {
            vp.set_destination(w, h);
            (1, 1)
        } else {
            (w, h)
        };
        let (pw, ph) = (CELL_W * s, CELL_H * s);
        let Ok(region) = Region::new(compositor) else {
            return;
        };
        let Ok(empty) = Region::new(compositor) else {
            return;
        };
        let bytes_needed =
            (bw * bh * 4) as usize + 64 + (pw * ph * 4) as usize * items.len().min(grid.capacity());
        let Ok(mut pool) = SlotPool::new(bytes_needed, shm) else {
            return;
        };
        let Ok((blank, bytes)) = pool.create_buffer(bw, bh, bw * 4, wl_shm::Format::Argb8888)
        else {
            return;
        };
        bytes.fill(0);
        let mut tiles = Vec::new();
        for (index, slot) in layout(grid, items, &self.positions).into_iter().enumerate() {
            if slot / grid.capacity() != self.page {
                continue;
            }
            let item = &items[index];
            let cell = slot % grid.capacity();
            let (tx, ty) = grid.cell(cell);
            region.add(tx + 3, ty + 2, CELL_W - 6, CELL_H - 4);
            let Ok((buffer, bytes)) = pool.create_buffer(pw, ph, pw * 4, wl_shm::Format::Argb8888)
            else {
                return;
            };
            // SAFETY: SlotPool returns aligned ARGB8888 pixels with four bytes per pixel.
            let pixels = unsafe {
                std::slice::from_raw_parts_mut(bytes.as_mut_ptr().cast::<u32>(), bytes.len() / 4)
            };
            let mut cv = Canvas::with_scale(pixels, pw, ph, s as f32);
            cv.clear(Color::TRANSPARENT);
            let font = (12 * s) as u16;
            let cx = CELL_W / 2 * s;
            let side = 54 * s;
            let top = s;
            if !item.folder {
                cv.fill_rounded_rect(
                    Rect::new(cx - 20 * s, top + 4 * s, 40 * s, 46 * s),
                    7. * s as f32,
                    Color::rgba(22, 27, 36, 210),
                );
            }
            let (key, data, size) = if item.folder {
                ("desktop-blue-folder", FOLDER, side)
            } else {
                (
                    assets::MEDIA_FILE,
                    assets::svg_data(assets::MEDIA_FILE),
                    36 * s,
                )
            };
            if let Some(icon) = svgs.get_or_render(key, data, size as u32, size as u32) {
                cv.blit_premul(cx - size / 2, top + (side - size) / 2, size, size, icon);
            }
            let mut rest = item.label.as_str();
            for row in 0..2 {
                if rest.is_empty() {
                    break;
                }
                let mut end = 0;
                for (i, c) in rest.char_indices() {
                    let next = i + c.len_utf8();
                    if fonts.measure_styled(true, font, &rest[..next]).0 > (CELL_W - 12) * s {
                        break;
                    }
                    end = next;
                }
                let mut line = rest[..end].to_owned();
                rest = &rest[end..];
                if row == 1 && !rest.is_empty() {
                    while !line.is_empty()
                        && fonts.measure_styled(true, font, &line).0 > (CELL_W - 25) * s
                    {
                        line.pop();
                    }
                    line.push('…');
                }
                let left = cx - fonts.measure_styled(true, font, &line).0 / 2;
                let base = (69 + row * 15) * s;
                for (dx, dy) in [(0, 1), (1, 0), (-1, 0), (0, -1)] {
                    fonts.draw_styled(
                        &mut cv,
                        left + dx * s,
                        base + dy * s,
                        true,
                        font,
                        Color::rgba(0, 0, 0, 155),
                        &line,
                    );
                }
                fonts.draw_styled(&mut cv, left, base, true, font, Color::WHITE, &line);
            }
            let (child, image) = subsurfaces.create_subsurface(parent.clone(), qh);
            let tile = Tile {
                child,
                image,
                index,
                cell,
            };
            tile.child.set_position(tx, ty);
            tile.image.set_input_region(Some(empty.wl_region()));
            tile.image.set_buffer_scale(s);
            tile.image.damage_buffer(0, 0, pw, ph);
            if buffer.attach_to(&tile.image).is_err() {
                return;
            }
            tile.image.commit();
            tiles.push(tile);
        }
        if blank.attach_to(parent).is_err() {
            return;
        }
        parent.damage_buffer(0, 0, bw, bh);
        parent.set_input_region(Some(region.wl_region()));
        self.grab = None;
        self.tiles = tiles;
        self.layer.commit();
        self.dirty = false;
    }
}

impl ShellApp {
    pub(super) fn sync_files(&mut self) {
        if self.desktop_entries.is_empty() || !self.dock_settings.show_desktop_files {
            if self
                .popup
                .as_ref()
                .is_some_and(|p| p.kind == PopupKind::Desktop)
            {
                self.close_popup();
                self.selected_file = None;
            }
            self.file_layers.clear();
            return;
        }
        for (&id, bar) in &self.bars {
            if !bar.configured {
                continue;
            }
            let Some((w, h)) = self
                .outputs
                .info(&bar.output)
                .and_then(|info| info.logical_size)
            else {
                continue;
            };
            let grid = Grid::new(w, h - bar.h);
            let scale = bar.scale.ceil().clamp(1., 4.) as i32;
            let icons = self.file_layers.entry(id).or_insert_with(|| {
                let layer = self.layer_shell.create_layer_surface(
                    &self.qh,
                    self.compositor.create_surface(&self.qh),
                    Layer::Bottom,
                    Some("ferron-desktop-files"),
                    Some(&bar.output),
                );
                layer.set_anchor(Anchor::TOP | Anchor::RIGHT);
                layer.set_margin(EDGE, EDGE, 0, 0);
                layer.set_keyboard_interactivity(KeyboardInteractivity::None);
                let (w, h) = grid.size();
                layer.set_size(w as u32, h as u32);
                layer.commit();
                let viewport = self
                    .viewporter
                    .as_ref()
                    .map(|v| v.get_viewport(layer.wl_surface(), &self.qh, ()));
                let name = self
                    .outputs
                    .info(&bar.output)
                    .and_then(|o| o.name)
                    .unwrap_or_else(|| id.to_string())
                    .replace('/', "_");
                let file =
                    dock_settings::config_path().with_file_name(format!("desktop-{name}.json"));
                let positions = std::fs::read(&file)
                    .ok()
                    .and_then(|data| serde_json::from_slice(&data).ok())
                    .unwrap_or_default();
                Icons {
                    viewport,
                    positions,
                    file,
                    tiles: Vec::new(),
                    grab: None,
                    layer,
                    grid,
                    scale,
                    configured: false,
                    dirty: true,
                    page: 0,
                }
            });
            if icons.grid != grid || icons.scale != scale {
                icons.grid = grid;
                icons.scale = scale;
                let (w, h) = grid.size();
                icons.layer.set_size(w as u32, h as u32);
                icons.dirty = true;
            }
            icons.page = icons
                .page
                .min((self.desktop_entries.len() - 1) / grid.capacity());
            icons.draw(
                &self.desktop_entries,
                &mut self.fonts,
                &mut self.svgs,
                &self.shm,
                &self.compositor,
                &self.subsurfaces,
                &self.qh,
            );
        }
    }

    pub(super) fn file_pointer(&mut self, event: &PointerEvent) -> bool {
        let Some((&id, icons)) = self
            .file_layers
            .iter_mut()
            .find(|(_, i)| i.layer.wl_surface() == &event.surface)
        else {
            return false;
        };
        if icons.dirty {
            return true;
        }
        let capacity = icons.grid.capacity();
        let (x, y) = (event.position.0 as i32, event.position.1 as i32);
        match &event.kind {
            PointerEventKind::Axis { vertical, .. } => {
                if icons.grab.is_some() {
                    return true;
                }
                let delta = if vertical.value120 != 0 {
                    vertical.value120 as f64
                } else {
                    vertical.absolute
                };
                if delta == 0. {
                    return true;
                }
                let max = self.desktop_entries.len().saturating_sub(1) / capacity;
                icons.page = if delta > 0. {
                    (icons.page + 1).min(max)
                } else {
                    icons.page.saturating_sub(1)
                };
                icons.dirty = true;
                self.sync_files();
            }
            PointerEventKind::Press {
                button: BTN_LEFT, ..
            } => {
                if let Some(tile) = icons
                    .grid
                    .hit(x, y)
                    .and_then(|cell| icons.tiles.iter().position(|t| t.cell == cell))
                {
                    icons.grab = Some(Grab {
                        tile,
                        start: event.position,
                        moved: false,
                    });
                }
            }
            PointerEventKind::Motion { .. } if icons.grab.is_some() => {
                let grab = icons.grab.as_mut().unwrap();
                let dx = (event.position.0 - grab.start.0).round() as i32;
                let dy = (event.position.1 - grab.start.1).round() as i32;
                let tile = &icons.tiles[grab.tile];
                if !grab.moved {
                    if dx.abs().max(dy.abs()) < 5 {
                        return true;
                    }
                    grab.moved = true;
                    if let Some(last) = icons.tiles.last().filter(|last| last.index != tile.index) {
                        tile.child.place_above(&last.image);
                    }
                }
                let (a, b) = icons.grid.cell(tile.cell);
                let (w, h) = icons.grid.size();
                tile.child
                    .set_position((a + dx).clamp(0, w - CELL_W), (b + dy).clamp(0, h - CELL_H));
                icons.layer.commit();
            }
            PointerEventKind::Release {
                button: BTN_LEFT, ..
            }
            | PointerEventKind::Press {
                button: BTN_RIGHT, ..
            } => {
                let index = if matches!(&event.kind, PointerEventKind::Release { .. }) {
                    let Some(grab) = icons.grab.take() else {
                        return true;
                    };
                    let tile = &icons.tiles[grab.tile];
                    if grab.moved {
                        let grid = icons.grid;
                        let (w, h) = grid.size();
                        let (a, b) = grid.cell(tile.cell);
                        let cx = (a + CELL_W / 2 + x - grab.start.0 as i32).clamp(0, w - 1);
                        let cy = (b + CELL_H / 2 + y - grab.start.1 as i32).clamp(0, h - 1);
                        let target = grid.hit(cx, cy).unwrap();
                        let mut slots = layout(grid, &self.desktop_entries, &icons.positions);
                        let dest = icons.page * capacity + target;
                        if let Some(other) = slots.iter().position(|&cell| cell == dest) {
                            slots.swap(tile.index, other);
                        } else {
                            slots[tile.index] = dest;
                        }
                        icons.positions = self
                            .desktop_entries
                            .iter()
                            .zip(slots)
                            .map(|(e, cell)| {
                                (e.label.clone(), (cell / grid.rows, cell % grid.rows))
                            })
                            .collect();
                        if let Err(err) = save_positions(&icons.file, &icons.positions) {
                            eprintln!("Cannot save desktop layout: {err}");
                        }
                        icons.dirty = true;
                        self.sync_files();
                        return true;
                    }
                    tile.index
                } else {
                    let Some(tile) = icons
                        .grid
                        .hit(x, y)
                        .and_then(|cell| icons.tiles.iter().find(|t| t.cell == cell))
                    else {
                        return true;
                    };
                    tile.index
                };
                let Some(entry) = self.desktop_entries.get(index) else {
                    return true;
                };
                let Some(bar) = self.bars.get(&id) else {
                    return true;
                };
                let size = menu_popup::logical_size(&mut self.fonts, &MENU, false, 1.);
                let left =
                    (bar.w - EDGE - icons.grid.size().0 + x).clamp(0, (bar.w - size.0).max(0));
                let height = self
                    .outputs
                    .info(&bar.output)
                    .and_then(|o| o.logical_size)
                    .map_or(icons.grid.size().1, |(_, h)| h - bar.h);
                let top = (y + EDGE).min((height - size.1 - 4).max(0));
                self.selected_file = Some((entry.path.clone(), top));
                self.show_popup(id, 0, PopupKind::Desktop, size, left, 1.);
            }
            _ => {}
        }
        true
    }
}

#[test]
fn grid_hits_follow_right_to_left_columns() {
    let grid = Grid::new(800, 600);
    for i in 0..grid.capacity() {
        let (x, y) = grid.cell(i);
        assert_eq!(grid.hit(x + 50, y + 50), Some(i));
    }
    assert_eq!(grid.hit(-1, 0), None);
}

fn save_positions(path: &Path, positions: &Positions) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let temp = path.with_extension("json.tmp");
    std::fs::write(&temp, serde_json::to_vec(positions)?)?;
    std::fs::rename(temp, path)
}

#[test]
fn saved_slots_survive_paging_and_conflicts() {
    let grid = Grid { cols: 2, rows: 2 };
    let items: Vec<_> = ["a", "b", "c", "d", "e"]
        .into_iter()
        .map(|name| Entry {
            path: name.into(),
            label: name.into(),
            folder: false,
        })
        .collect();
    let saved = Positions::from([
        ("a".into(), (2, 1)),
        ("b".into(), (2, 1)),
        ("d".into(), (99, 1)),
    ]);
    assert_eq!(layout(grid, &items, &saved), vec![5, 0, 1, 2, 3]);
    assert_eq!(layout(grid, &items[..4], &saved), vec![0, 1, 2, 3]);
}
