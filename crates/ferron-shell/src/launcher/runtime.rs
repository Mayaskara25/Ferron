use super::calculator::{self, Calculation};
use std::time::{Duration, Instant};

use super::icons::AppIconCache;
use super::search::{LauncherItem, SearchUpdate, SearchWorker};
use super::{
    launcher::{ClipboardThumbCache, ClipboardView, Hit, hit_at, layout},
    search::LauncherEntryKind as Kind,
};
use crate::clipboard::{ClipboardClient, ClipboardKind, ClipboardSummary, store::unix_time};
use calloop::EventLoop;
use calloop_wayland_source::WaylandSource;
use ferron_themes::ThemeKind;
use ferron_ui::{
    font::Fonts,
    gfx::{Canvas, Color, Rect, SvgCache},
};
use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState, Region},
    delegate_compositor, delegate_keyboard, delegate_layer, delegate_output, delegate_pointer,
    delegate_registry, delegate_seat, delegate_shm,
    output::{OutputHandler, OutputState},
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::{
        Capability, SeatHandler, SeatState,
        keyboard::{KeyEvent, KeyboardHandler, Keysym, Modifiers, RawModifiers},
        pointer::{PointerEvent, PointerEventKind, PointerHandler},
    },
    shell::{
        WaylandSurface,
        wlr_layer::{
            Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface,
            LayerSurfaceConfigure,
        },
    },
    shm::{Shm, ShmHandler, slot::SlotPool},
};
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle,
    globals::registry_queue_init,
    protocol::{wl_keyboard, wl_pointer, wl_seat, wl_shm, wl_surface},
};
use wayland_protocols::ext::background_effect::v1::client::{
    ext_background_effect_manager_v1::ExtBackgroundEffectManagerV1,
    ext_background_effect_surface_v1::ExtBackgroundEffectSurfaceV1,
};
use wayland_protocols::wp::fractional_scale::v1::client::{
    wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1,
    wp_fractional_scale_v1::{self, WpFractionalScaleV1},
};
use wayland_protocols::wp::viewporter::client::{
    wp_viewport::WpViewport, wp_viewporter::WpViewporter,
};

fn previous_char_boundary(text: &str, cursor: usize) -> usize {
    text[..cursor]
        .char_indices()
        .next_back()
        .map_or(0, |(index, _)| index)
}

fn next_char_boundary(text: &str, cursor: usize) -> usize {
    text[cursor..]
        .chars()
        .next()
        .map_or(text.len(), |character| cursor + character.len_utf8())
}

fn is_word_character(character: char) -> bool {
    character.is_alphanumeric() || character == '_'
}

fn previous_word_boundary(text: &str, cursor: usize) -> usize {
    let mut index = cursor;
    while index > 0 {
        let previous = previous_char_boundary(text, index);
        if text[previous..index]
            .chars()
            .next()
            .is_some_and(|character| is_word_character(character))
        {
            break;
        }
        index = previous;
    }
    while index > 0 {
        let previous = previous_char_boundary(text, index);
        if !text[previous..index]
            .chars()
            .next()
            .is_some_and(is_word_character)
        {
            break;
        }
        index = previous;
    }
    index
}

fn next_word_boundary(text: &str, cursor: usize) -> usize {
    let mut index = cursor;
    if index == text.len() {
        return index;
    }

    if text[index..].chars().next().is_some_and(is_word_character) {
        while index < text.len() && text[index..].chars().next().is_some_and(is_word_character) {
            index = next_char_boundary(text, index);
        }
    }
    while index < text.len() && !text[index..].chars().next().is_some_and(is_word_character) {
        index = next_char_boundary(text, index);
    }
    index
}

fn delete_previous_character(text: &mut String, cursor: &mut usize) -> bool {
    if *cursor == 0 {
        return false;
    }
    let start = previous_char_boundary(text, *cursor);
    text.replace_range(start..*cursor, "");
    *cursor = start;
    true
}

fn delete_next_character(text: &mut String, cursor: &mut usize) -> bool {
    if *cursor == text.len() {
        return false;
    }
    let end = next_char_boundary(text, *cursor);
    text.replace_range(*cursor..end, "");
    true
}

fn delete_previous_word(text: &mut String, cursor: &mut usize) -> bool {
    if *cursor == 0 {
        return false;
    }
    let start = previous_word_boundary(text, *cursor);
    text.replace_range(start..*cursor, "");
    *cursor = start;
    true
}

fn delete_next_word(text: &mut String, cursor: &mut usize) -> bool {
    if *cursor == text.len() {
        return false;
    }
    let mut end = *cursor;
    while end < text.len() && !text[end..].chars().next().is_some_and(is_word_character) {
        end = next_char_boundary(text, end);
    }
    while end < text.len() && text[end..].chars().next().is_some_and(is_word_character) {
        end = next_char_boundary(text, end);
    }
    text.replace_range(*cursor..end, "");
    true
}

struct LauncherApp {
    registry: RegistryState,
    compositor: CompositorState,
    outputs: OutputState,
    seats: SeatState,
    shm: Shm,
    layer: LayerSurface,
    viewport: Option<WpViewport>,
    _frac_scale: Option<WpFractionalScaleV1>,
    effect: Option<ExtBackgroundEffectSurfaceV1>,
    pool: Option<SlotPool>,
    width: i32,
    height: i32,
    scale: f64,
    fonts: Fonts,
    svgs: SvgCache,
    app_icons: AppIconCache,
    theme: ThemeKind,
    glass_backdrop: ferron_ui::GlassBackdrop,
    query: String,
    cursor: usize,
    modifiers: Modifiers,
    keyboard: Option<wl_keyboard::WlKeyboard>,
    pointer: Option<wl_pointer::WlPointer>,
    pointer_position: Option<(f64, f64)>,
    actions_progress: f32,
    actions_animation: Option<(Instant, f32, f32)>,
    calculation: Option<Calculation>,
    accept_pending: bool,
    panel: super::launcher::PanelAnimation,
    search: SearchWorker,
    mode: Option<Kind>,
    hover: Option<Kind>,
    hovered_hit: Option<Hit>,
    hits: Vec<(Rect, Hit)>,
    apps: Vec<LauncherItem>,
    recents: Option<Vec<LauncherItem>>,
    clipboard: ClipboardClient,
    clipboard_entries: Vec<ClipboardSummary>,
    clipboard_filtered: Vec<usize>,
    clipboard_thumbs: ClipboardThumbCache,
    clipboard_error: Option<String>,
    start: usize,
    items: Vec<LauncherItem>,
    selected_index: usize,
    index_ready: bool,
    search_pending: bool,
    search_error: Option<String>,
    launch_pending: bool,
    blur_set: Vec<Rect>,
    dirty: bool,
    closed: bool,
}

impl LauncherApp {
    fn launch_selected(&mut self) -> bool {
        if self.launch_pending || self.search_pending {
            return false;
        }
        if let Some(item) = self.items.get(self.selected_index).cloned() {
            match self.search.launch(item) {
                Ok(()) => {
                    self.launch_pending = true;
                    self.search_error = None;
                }
                Err(error) => self.search_error = Some(error),
            }
            true
        } else {
            false
        }
    }
    fn active_item_len(&self) -> usize {
        if self.mode == Some(Kind::Clipboard) {
            self.clipboard_filtered.len()
        } else {
            self.items.len()
        }
    }

    fn reload_clipboard(&mut self) {
        match self.clipboard.list() {
            Ok(entries) => {
                self.clipboard_entries = entries;
                self.clipboard_error = None;
            }
            Err(error) => {
                self.clipboard_error = Some(error);
            }
        }
        let entries = &self.clipboard_entries;
        self.clipboard_thumbs
            .retain(|id| entries.iter().any(|entry| entry.id == id));
        self.refilter_clipboard();
        self.dirty = true;
    }

    fn refilter_clipboard(&mut self) {
        self.clipboard_filtered = filter_clipboard_indices(&self.clipboard_entries, &self.query);
        let len = self.clipboard_filtered.len();
        if len == 0 {
            self.selected_index = 0;
            self.start = 0;
        } else {
            self.selected_index = self.selected_index.min(len - 1);
            let (_, rows) = layout(Some(Kind::Clipboard));
            self.start = self.start.min(len.saturating_sub(rows));
        }
    }

    fn clipboard_id_at(&self, filtered_index: usize) -> Option<u64> {
        self.clipboard_filtered
            .get(filtered_index)
            .and_then(|&idx| self.clipboard_entries.get(idx))
            .map(|entry| entry.id)
    }

    fn copy_clipboard_entry(&mut self, filtered_index: usize) {
        let Some(id) = self.clipboard_id_at(filtered_index) else {
            return;
        };
        match self.clipboard.copy(id) {
            Ok(()) => self.closed = true,
            Err(error) => {
                self.clipboard_error = Some(error);
                self.dirty = true;
            }
        }
    }

    fn toggle_pin_clipboard_entry(&mut self, filtered_index: usize) {
        let Some(id) = self.clipboard_id_at(filtered_index) else {
            return;
        };
        match self.clipboard.toggle_pin(id) {
            Ok(()) => self.reload_clipboard(),
            Err(error) => {
                self.clipboard_error = Some(error);
                self.dirty = true;
            }
        }
    }

    fn delete_clipboard_entry(&mut self, filtered_index: usize) {
        let Some(id) = self.clipboard_id_at(filtered_index) else {
            return;
        };
        match self.clipboard.delete(id) {
            Ok(()) => self.reload_clipboard(),
            Err(error) => {
                self.clipboard_error = Some(error);
                self.dirty = true;
            }
        }
    }

    fn clear_unpinned_clipboard(&mut self) {
        if !self.clipboard_entries.iter().any(|entry| !entry.pinned) {
            return;
        }
        match self.clipboard.clear_unpinned() {
            Ok(()) => self.reload_clipboard(),
            Err(error) => {
                self.clipboard_error = Some(error);
                self.dirty = true;
            }
        }
    }

    fn browse(&mut self, mode: Option<Kind>) {
        self.mode = mode;
        self.selected_index = 0;
        self.start = 0;
        if mode == Some(Kind::Clipboard) {
            self.items.clear();
            self.search_pending = false;
            self.reload_clipboard();
            return;
        }
        self.clipboard_error = None;
        self.items = match mode {
            Some(Kind::Application) => self.apps.clone(),
            Some(kind) => self
                .recents
                .iter()
                .flatten()
                .filter(|item| item.kind == kind)
                .cloned()
                .collect(),
            None => vec![],
        };
        self.search_pending = match mode {
            Some(Kind::Application) => !self.index_ready,
            Some(_) => self.recents.is_none(),
            None => false,
        };
        self.dirty = true;
    }
    fn hit(&self, (x, y): (f64, f64)) -> Option<Hit> {
        let scale = self.scale.max(1.);
        let (x, y) = ((x * scale) as i32, (y * scale) as i32);
        hit_at(&self.hits, x, y)
    }
    fn update_hover(&mut self) {
        let hovered_hit = self.pointer_position.and_then(|p| self.hit(p));
        let hover = match hovered_hit {
            Some(Hit::Action(kind)) if self.mode.is_none() => Some(kind),
            _ => None,
        };
        self.dirty |= self.hover != hover || self.hovered_hit != hovered_hit;
        self.hover = hover;
        self.hovered_hit = hovered_hit;
    }
    fn handle_clipboard_key_event(&mut self, event: KeyEvent) {
        let previous_query = self.query.clone();
        let changed = match event.keysym {
            Keysym::Escape => {
                self.closed = true;
                false
            }
            Keysym::Return | Keysym::KP_Enter => {
                self.copy_clipboard_entry(self.selected_index);
                false
            }
            Keysym::p | Keysym::P if self.modifiers.ctrl => {
                self.toggle_pin_clipboard_entry(self.selected_index);
                false
            }
            Keysym::Delete if self.modifiers.ctrl && self.modifiers.shift => {
                self.clear_unpinned_clipboard();
                false
            }
            Keysym::Delete if self.modifiers.shift || self.query.is_empty() => {
                self.delete_clipboard_entry(self.selected_index);
                false
            }
            Keysym::BackSpace if self.query.is_empty() => {
                self.browse(None);
                self.animate_actions_to(1.0);
                true
            }
            Keysym::BackSpace if self.modifiers.ctrl => {
                delete_previous_word(&mut self.query, &mut self.cursor)
            }
            Keysym::BackSpace => delete_previous_character(&mut self.query, &mut self.cursor),
            Keysym::Delete if self.modifiers.ctrl => {
                delete_next_word(&mut self.query, &mut self.cursor)
            }
            Keysym::Delete => delete_next_character(&mut self.query, &mut self.cursor),
            Keysym::Up | Keysym::Down if !self.clipboard_filtered.is_empty() => {
                let len = self.clipboard_filtered.len();
                self.selected_index = if event.keysym == Keysym::Up {
                    if self.selected_index == 0 {
                        len - 1
                    } else {
                        self.selected_index - 1
                    }
                } else {
                    (self.selected_index + 1) % len
                };
                true
            }
            Keysym::Left if self.modifiers.ctrl => {
                self.cursor = previous_word_boundary(&self.query, self.cursor);
                true
            }
            Keysym::Left => {
                self.cursor = previous_char_boundary(&self.query, self.cursor);
                true
            }
            Keysym::Right if self.modifiers.ctrl => {
                self.cursor = next_word_boundary(&self.query, self.cursor);
                true
            }
            Keysym::Right => {
                self.cursor = next_char_boundary(&self.query, self.cursor);
                true
            }
            _ if !self.modifiers.ctrl || self.modifiers.alt => {
                if let Some(text) = event.utf8.filter(|text| !text.is_empty()) {
                    self.query.insert_str(self.cursor, &text);
                    self.cursor += text.len();
                    true
                } else {
                    false
                }
            }
            _ => false,
        };
        if self.query != previous_query && self.mode == Some(Kind::Clipboard) {
            self.selected_index = 0;
            self.start = 0;
            self.refilter_clipboard();
        }
        self.dirty |= changed || self.query != previous_query;
    }
    fn handle_key_event(&mut self, event: KeyEvent) {
        if self.mode == Some(Kind::Clipboard) {
            self.handle_clipboard_key_event(event);
            return;
        }
        let previous_query = self.query.clone();
        let changed = match event.keysym {
            Keysym::BackSpace if self.mode.is_some() => {
                self.browse(None);
                self.animate_actions_to(1.0);
                true
            }
            Keysym::Escape => {
                self.closed = true;
                false
            }
            Keysym::Return | Keysym::KP_Enter => {
                if let Some(Calculation::Answer(answer)) = &self.calculation {
                    self.query = format!("={answer}");
                    self.cursor = self.query.len();
                    true
                } else if self.search_pending && self.mode.is_none() && self.calculation.is_none() {
                    self.accept_pending = true;
                    false
                } else {
                    self.launch_selected()
                }
            }
            Keysym::Up | Keysym::Down if !self.items.is_empty() => {
                let (cols, _) = layout(self.mode);
                let len = self.items.len();
                self.selected_index = if event.keysym == Keysym::Up {
                    if self.selected_index < cols {
                        len - 1
                    } else {
                        self.selected_index - cols
                    }
                } else if self.selected_index / cols == (len - 1) / cols {
                    0
                } else {
                    (self.selected_index + cols).min(len - 1)
                };
                true
            }
            Keysym::Left | Keysym::Right
                if self.mode == Some(Kind::Application) && !self.items.is_empty() =>
            {
                let len = self.items.len();
                self.selected_index = (self.selected_index
                    + if event.keysym == Keysym::Left {
                        len - 1
                    } else {
                        1
                    })
                    % len;
                true
            }
            Keysym::BackSpace if self.modifiers.ctrl => {
                delete_previous_word(&mut self.query, &mut self.cursor)
            }
            Keysym::BackSpace => delete_previous_character(&mut self.query, &mut self.cursor),
            Keysym::Delete if self.modifiers.ctrl => {
                delete_next_word(&mut self.query, &mut self.cursor)
            }
            Keysym::Delete => delete_next_character(&mut self.query, &mut self.cursor),
            Keysym::Left if self.modifiers.ctrl => {
                self.cursor = previous_word_boundary(&self.query, self.cursor);
                true
            }
            Keysym::Left => {
                self.cursor = previous_char_boundary(&self.query, self.cursor);
                true
            }
            Keysym::Right if self.modifiers.ctrl => {
                self.cursor = next_word_boundary(&self.query, self.cursor);
                true
            }
            Keysym::Right => {
                self.cursor = next_char_boundary(&self.query, self.cursor);
                true
            }
            _ if !self.modifiers.ctrl || self.modifiers.alt => {
                if let Some(text) = event.utf8.filter(|text| !text.is_empty()) {
                    self.query.insert_str(self.cursor, &text);
                    self.cursor += text.len();
                    true
                } else {
                    false
                }
            }
            _ => false,
        };
        if self.query != previous_query {
            self.accept_pending = false;
            self.calculation = calculator::evaluate(&self.query);
            let searching = self.calculation.is_none() && !self.query.trim().is_empty();
            // Retain the previous search frame while the worker ranks the next query.
            if self.mode.is_some() || !searching {
                self.browse(None);
            }
            self.hover = None;
            self.animate_actions_to(0.0);
            self.search_error = None;
            self.search_pending = searching;
            let query = if searching {
                self.query.clone()
            } else {
                String::new()
            };
            if let Err(error) = self.search.set_query(query) {
                self.search_pending = false;
                self.search_error = Some(error);
                self.items.clear();
            }
        }
        self.dirty |= changed || self.query != previous_query;
    }

    fn animate_actions_to(&mut self, target: f32) {
        let target = target.clamp(0.0, 1.0);
        if self
            .actions_animation
            .is_some_and(|(_, _, animation_target)| {
                (animation_target - target).abs() < f32::EPSILON
            })
        {
            return;
        }
        if (self.actions_progress - target).abs() < f32::EPSILON {
            self.actions_animation = None;
            return;
        }
        self.actions_animation = Some((Instant::now(), self.actions_progress, target));
    }

    fn poll_search_updates(&mut self) {
        loop {
            let update = match self.search.try_recv() {
                Ok(update) => update,
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    if self.search_pending || self.launch_pending {
                        self.search_pending = false;
                        self.launch_pending = false;
                        self.items.clear();
                        self.start = 0;
                        self.selected_index = 0;
                        self.search_error =
                            Some("Launcher search worker has stopped unexpectedly".to_owned());
                        self.dirty = true;
                    }
                    break;
                }
            };
            match update {
                SearchUpdate::Recents(items) => {
                    self.recents = Some(items);
                    if matches!(self.mode, Some(Kind::Folder | Kind::File)) {
                        self.browse(self.mode);
                    }
                }
                SearchUpdate::IndexReady(apps) => {
                    self.apps = apps;
                    self.index_ready = true;
                    if self.mode == Some(Kind::Application) {
                        self.browse(self.mode);
                    }
                    self.search_error = None;
                    self.dirty = true;
                }
                SearchUpdate::Results { query, items }
                    if self.mode.is_none()
                        && self.calculation.is_none()
                        && query.trim() == self.query.trim() =>
                {
                    if !self.search_pending && self.items == items && self.search_error.is_none() {
                        continue;
                    }
                    if self.search_pending || self.items != items {
                        self.items = items;
                        self.start = 0;
                        self.selected_index = 0;
                    }
                    self.search_pending = false;
                    self.search_error = None;
                    if std::mem::take(&mut self.accept_pending) {
                        self.launch_selected();
                    }
                    self.dirty = true;
                }
                SearchUpdate::Results { .. } => {}
                SearchUpdate::Error { message, retrying } => {
                    if self.search_pending && self.mode.is_none() {
                        self.items.clear();
                        self.start = 0;
                        self.selected_index = 0;
                        self.accept_pending = false;
                    }
                    self.search_error = Some(message);
                    self.search_pending = retrying;
                    self.dirty = true;
                }
                SearchUpdate::LaunchResult(Ok(())) => {
                    self.closed = true;
                }
                SearchUpdate::LaunchResult(Err(error)) => {
                    self.launch_pending = false;
                    self.search_error = Some(error);
                    self.dirty = true;
                }
            }
        }
    }

    fn draw(&mut self) {
        if !self.dirty || self.width <= 0 || self.height <= 0 {
            return;
        }
        self.dirty = false;

        let width = self.width;
        let height = self.height;
        let scale = self.scale.max(1.0);
        let pw = ((width as f64) * scale).round().max(1.0) as i32;
        let ph = ((height as f64) * scale).round().max(1.0) as i32;
        let size = (pw * ph * 4) as usize;
        if self.pool.as_ref().is_none_or(|pool| pool.len() < size) {
            self.pool = SlotPool::new(size * 2, &self.shm).ok();
        }
        let Some(pool) = self.pool.as_mut() else {
            eprintln!("Ferron Launcher: failed to allocate a shared-memory buffer");
            return;
        };
        let Ok((buffer, bytes)) = pool.create_buffer(pw, ph, pw * 4, wl_shm::Format::Argb8888)
        else {
            eprintln!("Ferron Launcher: failed to create a shared-memory buffer");
            return;
        };

        let pixels = unsafe {
            std::slice::from_raw_parts_mut(bytes.as_mut_ptr() as *mut u32, bytes.len() / 4)
        };
        let blur_rects = {
            let mut canvas = Canvas::with_scale(pixels, pw, ph, scale as f32);
            canvas.set_glass_backdrop(self.glass_backdrop);
            canvas.clear(Color::TRANSPARENT);
            let (cols, rows) = layout(self.mode);
            let row = self.selected_index / cols;
            self.start = (self.start / cols).clamp((row + 1).saturating_sub(rows), row) * cols;
            let search_status = if self.mode == Some(Kind::Clipboard) {
                self.clipboard_error.as_deref()
            } else {
                self.search_error
                    .as_deref()
                    .or_else(|| (!self.index_ready).then_some("Loading applications..."))
                    .or_else(|| {
                        (self.search_pending && self.items.is_empty()).then_some("Searching...")
                    })
                    .or_else(|| self.launch_pending.then_some("Opening..."))
            };
            let has_unpinned = self.clipboard_entries.iter().any(|entry| !entry.pinned);
            let clipboard_view = (self.mode == Some(Kind::Clipboard)).then(|| ClipboardView {
                entries: &self.clipboard_entries,
                filtered: &self.clipboard_filtered,
                has_unpinned,
                thumbnails: &mut self.clipboard_thumbs,
                hovered_hit: self.hovered_hit,
                now_secs: unix_time(),
            });
            super::launcher::draw(
                &mut canvas,
                &mut self.fonts,
                &mut self.svgs,
                &mut self.app_icons,
                self.theme.clone(),
                &self.query,
                self.cursor,
                true,
                self.actions_progress,
                &self.items,
                self.selected_index,
                search_status,
                self.mode != Some(Kind::Clipboard)
                    && self.search_pending
                    && self.search_error.is_none(),
                self.calculation.as_ref(),
                Some(&mut self.panel),
                self.mode,
                self.hover,
                self.start,
                &mut self.hits,
                scale as f32,
                clipboard_view,
            );
            self.dirty |= self.panel.running();
            std::mem::take(&mut canvas.blur_rects)
        };

        if let Some(vp) = &self.viewport {
            vp.set_destination(width.max(1), height.max(1));
        }

        if blur_rects != self.blur_set {
            if let Some(effect) = &self.effect {
                if blur_rects.is_empty() {
                    effect.set_blur_region(None);
                } else if let Ok(region) = Region::new(&self.compositor) {
                    for rect in &blur_rects {
                        region.add(rect.x, rect.y, rect.w, rect.h);
                    }
                    effect.set_blur_region(Some(region.wl_region()));
                }
            }
            self.blur_set = blur_rects;
        }

        let surface = self.layer.wl_surface();
        surface.damage_buffer(0, 0, pw, ph);
        if let Err(error) = buffer.attach_to(surface) {
            eprintln!("Ferron Launcher: failed to attach its buffer: {error}");
            return;
        }
        self.layer.commit();
        self.update_hover();
    }

    fn advance_actions_animation(&mut self) {
        let Some((started, from, to)) = self.actions_animation else {
            return;
        };

        let duration = 0.24 * (to - from).abs();
        let progress = (started.elapsed().as_secs_f32() / duration).clamp(0.0, 1.0);
        let eased = progress * progress * (3.0 - 2.0 * progress);
        self.actions_progress = from + (to - from) * eased;
        self.dirty = true;
        if progress >= 1.0 {
            self.actions_progress = to;
            self.actions_animation = None;
        }
    }
}

impl CompositorHandler for LauncherApp {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: i32,
    ) {
        self.dirty = true;
    }

    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: wayland_client::protocol::wl_output::Transform,
    ) {
        self.dirty = true;
    }

    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: u32) {}

    fn surface_enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wayland_client::protocol::wl_output::WlOutput,
    ) {
    }

    fn surface_leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wayland_client::protocol::wl_output::WlOutput,
    ) {
    }
}

impl OutputHandler for LauncherApp {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }

    fn new_output(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: wayland_client::protocol::wl_output::WlOutput,
    ) {
    }

    fn update_output(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: wayland_client::protocol::wl_output::WlOutput,
    ) {
    }

    fn output_destroyed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: wayland_client::protocol::wl_output::WlOutput,
    ) {
    }
}

impl LayerShellHandler for LauncherApp {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &LayerSurface) {
        self.closed = true;
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _: u32,
    ) {
        let (width, height) = configure.new_size;
        if width > 0 {
            self.width = width as i32;
        }
        if height > 0 {
            self.height = height as i32;
        }
        self.dirty = true;
    }
}

impl ShmHandler for LauncherApp {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for LauncherApp {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }

    registry_handlers![OutputState, SeatState];
}

impl SeatHandler for LauncherApp {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seats
    }

    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}

    fn new_capability(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        seat: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Keyboard && self.keyboard.is_none() {
            self.keyboard = self.seats.get_keyboard(qh, &seat, None).ok();
        } else if capability == Capability::Pointer && self.pointer.is_none() {
            self.pointer = self.seats.get_pointer(qh, &seat).ok();
        }
    }

    fn remove_capability(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Keyboard {
            if let Some(keyboard) = self.keyboard.take() {
                keyboard.release();
            }
        } else if capability == Capability::Pointer {
            if let Some(pointer) = self.pointer.take() {
                pointer.release();
            }
        }
    }

    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
}

impl KeyboardHandler for LauncherApp {
    fn enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: &wl_surface::WlSurface,
        _: u32,
        _: &[u32],
        _: &[Keysym],
    ) {
    }

    fn leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: &wl_surface::WlSurface,
        _: u32,
    ) {
    }

    fn press_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        event: KeyEvent,
    ) {
        self.handle_key_event(event);
    }

    fn release_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        _: KeyEvent,
    ) {
    }

    fn repeat_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        event: KeyEvent,
    ) {
        self.handle_key_event(event);
    }

    fn update_modifiers(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        modifiers: Modifiers,
        _: RawModifiers,
        _: u32,
    ) {
        self.modifiers = modifiers;
    }
}

impl PointerHandler for LauncherApp {
    fn pointer_frame(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_pointer::WlPointer,
        events: &[PointerEvent],
    ) {
        let mut moved = false;
        for event in events {
            match &event.kind {
                PointerEventKind::Enter { .. } => self.pointer_position = Some(event.position),
                PointerEventKind::Leave { .. } => self.pointer_position = None,
                PointerEventKind::Motion { .. } => {
                    moved |= self
                        .pointer_position
                        .is_none_or(|position| position != event.position);
                    self.pointer_position = Some(event.position);
                }
                PointerEventKind::Press { button: 0x110, .. } => match self.hit(event.position) {
                    Some(Hit::ClipboardPin(i)) if self.mode == Some(Kind::Clipboard) => {
                        self.toggle_pin_clipboard_entry(i);
                    }
                    Some(Hit::ClipboardDelete(i)) if self.mode == Some(Kind::Clipboard) => {
                        self.delete_clipboard_entry(i);
                    }
                    Some(Hit::ClipboardClear) if self.mode == Some(Kind::Clipboard) => {
                        self.clear_unpinned_clipboard();
                    }
                    Some(Hit::Item(i))
                        if self.mode == Some(Kind::Clipboard)
                            && i < self.clipboard_filtered.len() =>
                    {
                        self.selected_index = i;
                        self.copy_clipboard_entry(i);
                    }
                    Some(Hit::Action(kind)) if self.query.is_empty() && self.mode.is_none() => {
                        self.browse(Some(kind));
                        self.animate_actions_to(0.0);
                    }
                    Some(Hit::Item(i))
                        if self.mode != Some(Kind::Clipboard) && i < self.items.len() =>
                    {
                        self.selected_index = i;
                        self.launch_selected();
                        self.dirty = true;
                    }
                    _ => {}
                },
                PointerEventKind::Axis { vertical, .. }
                    if vertical.absolute != 0. && self.active_item_len() > 0 =>
                {
                    let (cols, rows) = layout(self.mode);
                    let len = self.active_item_len();
                    let max = len.div_ceil(cols).saturating_sub(rows) * cols;
                    self.start = if vertical.absolute > 0. {
                        (self.start + cols).min(max)
                    } else {
                        self.start.saturating_sub(cols)
                    };
                    self.selected_index = self
                        .selected_index
                        .clamp(self.start, (self.start + cols * rows - 1).min(len - 1));
                    self.dirty = true;
                }
                _ => {}
            }
            let hit = self.pointer_position.and_then(|p| self.hit(p));
            self.update_hover();
            if matches!(event.kind, PointerEventKind::Motion { .. }) {
                if let Some(Hit::Item(i) | Hit::ClipboardPin(i) | Hit::ClipboardDelete(i)) = hit {
                    if i < self.active_item_len() && i != self.selected_index {
                        self.selected_index = i;
                        self.dirty = true;
                    }
                }
            }
        }
        if moved && self.mode.is_none() && self.query.is_empty() && self.actions_progress < 1.0 {
            self.animate_actions_to(1.0);
            self.dirty = true;
        }
    }
}

pub fn run() {
    run_with_mode(None);
}

pub fn run_applications() {
    run_with_mode(Some(Kind::Application));
}

pub fn run_clipboard() {
    run_with_mode(Some(Kind::Clipboard));
}

fn run_with_mode(initial_mode: Option<Kind>) {
    let conn = Connection::connect_to_env().expect("failed to connect to Wayland display");
    let (globals, event_queue) =
        registry_queue_init::<LauncherApp>(&conn).expect("failed to initialize Wayland registry");
    let qh = event_queue.handle();
    let registry = RegistryState::new(&globals);
    let compositor = CompositorState::bind(&globals, &qh).expect("wl_compositor is unavailable");
    let outputs = OutputState::new(&globals, &qh);
    let shm = Shm::bind(&globals, &qh).expect("wl_shm is unavailable");
    let layer_shell = LayerShell::bind(&globals, &qh).expect("zwlr_layer_shell_v1 is unavailable");
    let seats = SeatState::new(&globals, &qh);
    let viewporter = globals.bind::<WpViewporter, _, _>(&qh, 1..=1, ()).ok();
    let frac_mgr = globals
        .bind::<WpFractionalScaleManagerV1, _, _>(&qh, 1..=1, ())
        .ok();
    let effect_manager = globals
        .bind::<ExtBackgroundEffectManagerV1, _, _>(&qh, 1..=1, ())
        .ok();

    let surface = compositor.create_surface(&qh);
    let layer = layer_shell.create_layer_surface(
        &qh,
        surface,
        Layer::Overlay,
        Some("ferron-launcher"),
        None,
    );
    layer.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
    layer.set_size(0, 0);
    layer.set_exclusive_zone(-1);
    layer.set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
    layer.commit();

    let surf = layer.wl_surface();
    let viewport = viewporter.as_ref().map(|vp| vp.get_viewport(surf, &qh, ()));
    let frac_scale = frac_mgr
        .as_ref()
        .map(|fm| fm.get_fractional_scale(surf, &qh, ()));
    let effect = effect_manager
        .as_ref()
        .map(|manager| manager.get_background_effect(surf, &qh, ()));
    let theme = ThemeKind::load_saved().unwrap_or_else(|error| {
        eprintln!("Ferron Launcher: failed to load saved theme: {error}");
        ThemeKind::default()
    });
    let mut app = LauncherApp {
        registry,
        compositor,
        outputs,
        seats,
        shm,
        layer,
        viewport,
        _frac_scale: frac_scale,
        effect,
        pool: None,
        width: 0,
        height: 0,
        scale: 1.0,
        fonts: Fonts::new(),
        svgs: SvgCache::default(),
        app_icons: AppIconCache::default(),
        theme,
        glass_backdrop: detect_glass_backdrop(),
        query: String::new(),
        cursor: 0,
        modifiers: Modifiers::default(),
        keyboard: None,
        pointer: None,
        pointer_position: None,
        actions_progress: 0.0,
        actions_animation: None,
        calculation: None,
        accept_pending: false,
        panel: Default::default(),
        search: SearchWorker::start(),
        mode: None,
        hover: None,
        hovered_hit: None,
        hits: vec![],
        apps: vec![],
        recents: None,
        clipboard: ClipboardClient::default_client(),
        clipboard_entries: Vec::new(),
        clipboard_filtered: Vec::new(),
        clipboard_thumbs: ClipboardThumbCache::default(),
        clipboard_error: None,
        start: 0,
        items: Vec::new(),
        selected_index: 0,
        index_ready: false,
        search_pending: false,
        search_error: None,
        launch_pending: false,
        blur_set: Vec::new(),
        dirty: true,
        closed: false,
    };
    if let Some(mode) = initial_mode {
        app.browse(Some(mode));
    }

    let mut event_loop: EventLoop<LauncherApp> =
        EventLoop::try_new().expect("failed to create launcher event loop");
    WaylandSource::new(conn, event_queue)
        .insert(event_loop.handle())
        .expect("failed to insert Wayland source");

    let mut release_at = None;
    while !app.closed {
        app.poll_search_updates();
        app.advance_actions_animation();
        if app.dirty {
            release_at = Some(Instant::now() + Duration::from_millis(250));
        }
        app.draw();
        // Reuse buffers during typing and animation. Wayland keeps the committed
        // buffer alive independently of our local mapping while the panel is idle.
        if release_at.is_some_and(|deadline| Instant::now() >= deadline) {
            app.pool = None;
            release_at = None;
        }
        let timeout = if app.dirty
            || app.actions_animation.is_some()
            || app.search_pending
            || app.launch_pending
        {
            Some(Duration::from_millis(16))
        } else {
            release_at.map(|deadline| deadline.saturating_duration_since(Instant::now()))
        };
        event_loop
            .dispatch(timeout, &mut app)
            .expect("launcher event loop dispatch failed");
    }
}

impl Dispatch<ExtBackgroundEffectManagerV1, ()> for LauncherApp {
    fn event(
        _: &mut Self,
        _: &ExtBackgroundEffectManagerV1,
        _: <ExtBackgroundEffectManagerV1 as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ExtBackgroundEffectSurfaceV1, ()> for LauncherApp {
    fn event(
        _: &mut Self,
        _: &ExtBackgroundEffectSurfaceV1,
        _: <ExtBackgroundEffectSurfaceV1 as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WpViewporter, ()> for LauncherApp {
    fn event(
        _: &mut Self,
        _: &WpViewporter,
        _: <WpViewporter as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WpViewport, ()> for LauncherApp {
    fn event(
        _: &mut Self,
        _: &WpViewport,
        _: <WpViewport as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WpFractionalScaleManagerV1, ()> for LauncherApp {
    fn event(
        _: &mut Self,
        _: &WpFractionalScaleManagerV1,
        _: <WpFractionalScaleManagerV1 as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WpFractionalScaleV1, ()> for LauncherApp {
    fn event(
        app: &mut Self,
        _: &WpFractionalScaleV1,
        event: wp_fractional_scale_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wp_fractional_scale_v1::Event::PreferredScale { scale } = event {
            let s = (scale as f64) / 120.0;
            if (app.scale - s).abs() > 1e-4 {
                app.scale = s;
                app.dirty = true;
            }
        }
    }
}

delegate_compositor!(LauncherApp);
delegate_output!(LauncherApp);
delegate_layer!(LauncherApp);
delegate_seat!(LauncherApp);
delegate_keyboard!(LauncherApp);
delegate_pointer!(LauncherApp);
delegate_shm!(LauncherApp);
delegate_registry!(LauncherApp);

fn filter_clipboard_indices(entries: &[ClipboardSummary], query: &str) -> Vec<usize> {
    let tokens: Vec<String> = query
        .split_whitespace()
        .map(|token| token.to_lowercase())
        .collect();
    if tokens.is_empty() {
        return (0..entries.len()).collect();
    }
    entries
        .iter()
        .enumerate()
        .filter_map(|(idx, entry)| {
            let mut haystack = format!("{} {}", entry.preview, entry.mime).to_lowercase();
            if entry.kind == ClipboardKind::Image {
                haystack.push_str(" image");
                if let (Some(w), Some(h)) = (entry.width, entry.height) {
                    haystack.push_str(&format!(" {w}x{h} {w}×{h}"));
                }
            }
            tokens
                .iter()
                .all(|token| haystack.contains(token.as_str()))
                .then_some(idx)
        })
        .collect()
}

fn focused_workspace_has_window(json: &str) -> bool {
    let Ok(workspaces) = serde_json::from_str::<serde_json::Value>(json) else {
        return false;
    };
    workspaces.as_array().is_some_and(|list| {
        list.iter()
            .any(|ws| ws["is_focused"].as_bool() == Some(true) && ws["active_window_id"].is_u64())
    })
}

fn detect_glass_backdrop() -> ferron_ui::GlassBackdrop {
    let has_window = std::process::Command::new("ferron")
        .args(["msg", "-j", "workspaces"])
        .output()
        .ok()
        .filter(|out| out.status.success())
        .is_some_and(|out| focused_workspace_has_window(&String::from_utf8_lossy(&out.stdout)));
    if has_window {
        ferron_ui::GlassBackdrop::Window
    } else {
        ferron_ui::GlassBackdrop::Desktop
    }
}

#[cfg(test)]
mod tests {
    use super::focused_workspace_has_window;

    #[test]
    fn detects_active_window_only_on_focused_workspace() {
        let with_window = r#"[{"id":1,"is_focused":true,"active_window_id":10},{"id":2,"is_focused":false,"active_window_id":null}]"#;
        assert!(focused_workspace_has_window(with_window));

        let empty_focused = r#"[{"id":1,"is_focused":true,"active_window_id":null},{"id":2,"is_focused":false,"active_window_id":42}]"#;
        assert!(!focused_workspace_has_window(empty_focused));

        assert!(!focused_workspace_has_window("not-json"));
    }
    use super::*;

    #[test]
    fn control_arrows_move_by_word() {
        let query = "first second";

        assert_eq!(next_word_boundary(query, 0), 6);
        assert_eq!(previous_word_boundary(query, query.len()), 6);
    }

    #[test]
    fn control_backspace_deletes_a_unicode_word() {
        let mut query = String::from("first café");
        let mut cursor = query.len();

        assert!(delete_previous_word(&mut query, &mut cursor));
        assert_eq!(query, "first ");
        assert_eq!(cursor, 6);
    }

    #[test]
    fn clipboard_filter_matches_preview_mime_and_dimensions_preserving_order() {
        let entries = vec![
            ClipboardSummary {
                id: 1,
                kind: ClipboardKind::Text,
                mime: "text/plain;charset=utf-8".to_owned(),
                preview: "Pinned Ferron note".to_owned(),
                image_path: None,
                width: None,
                height: None,
                byte_size: 18,
                pinned: true,
                created_at: 100,
            },
            ClipboardSummary {
                id: 2,
                kind: ClipboardKind::Image,
                mime: "image/png".to_owned(),
                preview: "Image (1920×1080)".to_owned(),
                image_path: None,
                width: Some(1920),
                height: Some(1080),
                byte_size: 4096,
                pinned: false,
                created_at: 90,
            },
            ClipboardSummary {
                id: 3,
                kind: ClipboardKind::Text,
                mime: "text/plain;charset=utf-8".to_owned(),
                preview: "Another ferron snippet".to_owned(),
                image_path: None,
                width: None,
                height: None,
                byte_size: 22,
                pinned: false,
                created_at: 80,
            },
        ];

        assert_eq!(filter_clipboard_indices(&entries, ""), vec![0, 1, 2]);
        assert_eq!(filter_clipboard_indices(&entries, "ferron"), vec![0, 2]);
        assert_eq!(filter_clipboard_indices(&entries, "image png"), vec![1]);
        assert_eq!(filter_clipboard_indices(&entries, "1920x1080"), vec![1]);
        assert_eq!(
            filter_clipboard_indices(&entries, "missing"),
            Vec::<usize>::new()
        );
    }

    #[test]
    fn hit_at_prefers_last_overlapping_entry() {
        let hits = vec![
            (Rect::new(10, 10, 200, 40), Hit::Item(0)),
            (Rect::new(180, 18, 24, 24), Hit::ClipboardDelete(0)),
        ];
        assert_eq!(hit_at(&hits, 50, 25), Some(Hit::Item(0)));
        assert_eq!(hit_at(&hits, 190, 25), Some(Hit::ClipboardDelete(0)));
        assert_eq!(hit_at(&hits, 5, 5), None);
    }
}
