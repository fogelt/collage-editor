#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! Collage Editor — arrange a photoshoot on A4 pages and export it for a
//! customer.

mod canvas;
mod collage;
mod i18n;
mod settings;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::LazyLock;

use canvas::CollageCanvas;
use collage::{CollageImage, Corner, GalleryInfo, CANVAS_H, CANVAS_W};
use display_info::DisplayInfo;
use i18n::Language;
use iced::font::Weight;
use iced::futures::channel::mpsc::unbounded;
use iced::keyboard::key::Named;
use iced::keyboard::Key;
use iced::widget::image::Handle as ImageHandle;
use iced::widget::{
    button, column, container, mouse_area, operation, responsive, row, scrollable, text,
    text_input, tooltip, Id, Row, Space,
};
use iced::{
    keyboard, mouse, theme, window, Alignment, Border, Color, Element, Font, Length, Point, Size,
    Subscription, Task, Theme,
};
use iced_font_awesome::fa_icon_solid;

// Tailwind's stone palette, matching the photographer's website: white
// square-cornered cards on a warm light grey, near-black for emphasis.
pub const STONE_50: Color = Color::from_rgb8(250, 250, 249);
pub const STONE_100: Color = Color::from_rgb8(245, 245, 244);
pub const STONE_200: Color = Color::from_rgb8(231, 229, 228);
pub const STONE_300: Color = Color::from_rgb8(214, 211, 209);
pub const STONE_400: Color = Color::from_rgb8(168, 162, 158);
pub const STONE_500: Color = Color::from_rgb8(120, 113, 108);
pub const STONE_800: Color = Color::from_rgb8(41, 37, 36);
pub const STONE_900: Color = Color::from_rgb8(28, 25, 23);
pub const EMERALD: Color = Color::from_rgb8(16, 185, 129);
const EMERALD_50: Color = Color::from_rgb8(236, 253, 245);
const EMERALD_200: Color = Color::from_rgb8(167, 243, 208);
const RED_700: Color = Color::from_rgb8(185, 28, 28);
const RED_50: Color = Color::from_rgb8(254, 242, 242);
const RED_200: Color = Color::from_rgb8(254, 202, 202);

pub const BOLD: Font = Font {
    weight: Weight::Bold,
    ..Font::DEFAULT
};

/// A4 pages are laid out like a photographer's portfolio: around ten photos
/// per page in a tight masonry arrangement. Larger imports are split over
/// several pages automatically.
const PAGE_IMPORT_CAPACITY: usize = 10;

const ZOOM_MIN: f32 = 0.5;
const ZOOM_MAX: f32 = 2.5;
const ZOOM_STEP: f32 = 0.25;
/// Zoom change per wheel line. Smaller than a button step so the wheel feels
/// smooth instead of jumping in large increments.
const ZOOM_WHEEL_STEP: f32 = 0.1;
/// Pixels per wheel line, used to normalise wheel and trackpad deltas.
const WHEEL_LINE_HEIGHT: f32 = 60.0;
/// Stable id for the horizontal page strip, used to scroll it manually.
const PAGES_SCROLL_ID: &str = "collage-pages";

/// Arrow-key nudges, in page fractions. Shift moves ten times as far.
const NUDGE_STEP: f32 = 0.001;
const NUDGE_STEP_LARGE: f32 = 0.01;
/// How many layout changes can be undone.
const UNDO_LIMIT: usize = 100;

const FLAG_EN: &[u8] = include_bytes!("../assets/flags/en.png");
const FLAG_SV: &[u8] = include_bytes!("../assets/flags/sv.png");

static FLAG_EN_HANDLE: LazyLock<ImageHandle> = LazyLock::new(|| flag_handle(FLAG_EN));
static FLAG_SV_HANDLE: LazyLock<ImageHandle> = LazyLock::new(|| flag_handle(FLAG_SV));

/// Decoding photos is memory hungry, so previews are decoded on a small
/// dedicated pool instead of the global rayon pool (which can be one thread
/// per core). This keeps large drops responsive without spiking memory.
static LOAD_POOL: LazyLock<rayon::ThreadPool> = LazyLock::new(|| {
    let threads = std::thread::available_parallelism()
        .map(|threads| threads.get())
        .unwrap_or(2)
        .clamp(1, 3);

    rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .thread_name(|index| format!("collage-load-{index}"))
        .build()
        .expect("the image loading pool must be built")
});

fn main() -> iced::Result {
    iced::application(boot, update, view)
        .title("Collage Editor")
        .theme(app_theme())
        .window(window::Settings {
            size: initial_window_size(),
            min_size: Some(Size::new(860.0, 560.0)),
            position: window::Position::Centered,
            icon: window_icon(),
            ..window::Settings::default()
        })
        .subscription(subscription)
        .style(|_state, _theme| theme::Style {
            background_color: STONE_100,
            text_color: STONE_900,
        })
        .antialiasing(true)
        .run()
}

fn boot() -> (App, Task<Message>) {
    let mut app = App::default();

    // Optional demo folder used while developing the canvas. Loading happens
    // through the normal background pipeline so the window appears instantly.
    let task = match std::env::var("COLLAGE_DEMO") {
        Ok(dir) => app.add_paths(vec![PathBuf::from(dir)]),
        Err(_) => Task::none(),
    };

    (app, task)
}

fn initial_window_size() -> Size {
    let fallback = Size::new(1100.0, 780.0);

    let Ok(displays) = DisplayInfo::all() else {
        return fallback;
    };

    let Some(display) = displays
        .iter()
        .find(|display| display.is_primary)
        .or_else(|| displays.first())
    else {
        return fallback;
    };

    let scale = if display.scale_factor > 0.0 {
        display.scale_factor
    } else {
        1.0
    };

    // A collage editor benefits from more vertical room than 60% gives. The
    // extra height is what makes the A4 pages readable.
    Size::new(
        (display.width as f32 / scale * 0.72).clamp(900.0, 1440.0),
        (display.height as f32 / scale * 0.8).clamp(600.0, 1000.0),
    )
}

fn window_icon() -> Option<window::Icon> {
    let bytes = include_bytes!("../assets/icons/icon-256.png");
    let image = image::load_from_memory(bytes).ok()?.into_rgba8();
    let (width, height) = (image.width(), image.height());
    window::icon::from_rgba(image.into_raw(), width, height).ok()
}

fn flag_handle(bytes: &[u8]) -> ImageHandle {
    let image = image::load_from_memory(bytes)
        .expect("bundled flag images must be valid PNGs")
        .into_rgba8();
    let (width, height) = (image.width(), image.height());
    ImageHandle::from_rgba(width, height, image.into_raw())
}

fn path_key(path: &Path) -> String {
    path.to_string_lossy().to_lowercase()
}

#[derive(Clone)]
struct Page {
    /// Stable identity, so photos that finish loading after pages were added,
    /// removed or reordered still land on the page they were meant for.
    id: u64,
    images: Vec<CollageImage>,
    selected: Option<usize>,
    /// Whether the page still has its automatic masonry layout. New photos
    /// re-flow an automatic page but never move photos the photographer has
    /// arranged by hand.
    auto_layout: bool,
}

impl Page {
    fn new(id: u64) -> Self {
        Self {
            id,
            images: Vec::new(),
            selected: None,
            auto_layout: true,
        }
    }
}

/// The layout at one point in time, for undo and redo.
struct Snapshot {
    pages: Vec<Page>,
    active_page: usize,
}

/// Photos from one import (a file dialog pick or a burst of dropped files)
/// are assigned to pages as they arrive, so dropping forty files fills four
/// pages even though the window reports them one at a time.
struct ImportSession {
    target: u64,
    split: bool,
    count: usize,
}

struct App {
    language: Language,
    pages: Vec<Page>,
    next_page_id: u64,
    active_page: usize,
    dragging: Option<Drag>,
    resizing: Option<Resizing>,
    drop_target: Option<(usize, Point)>,
    snap: bool,
    zoom: f32,
    modifiers: keyboard::Modifiers,
    confirm_clear_all: bool,
    hovered: bool,
    pending_loads: usize,
    pending_paths: HashSet<String>,
    import: Option<ImportSession>,
    cascade_steps: HashMap<u64, usize>,
    next_order: u64,
    load_errors: usize,
    last_load_error: Option<String>,
    exporting: bool,
    notice: Option<Notice>,
    last_output_dir: Option<PathBuf>,
    undo_stack: Vec<Snapshot>,
    redo_stack: Vec<Snapshot>,
    gallery_title: String,
    photographer: String,
}

impl Default for App {
    fn default() -> Self {
        Self {
            language: Language::load(),
            pages: vec![Page::new(0)],
            next_page_id: 1,
            active_page: 0,
            dragging: None,
            resizing: None,
            drop_target: None,
            snap: true,
            zoom: 1.0,
            modifiers: keyboard::Modifiers::default(),
            confirm_clear_all: false,
            hovered: false,
            pending_loads: 0,
            pending_paths: HashSet::new(),
            import: None,
            cascade_steps: HashMap::new(),
            next_order: 0,
            load_errors: 0,
            last_load_error: None,
            exporting: false,
            notice: None,
            last_output_dir: None,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            gallery_title: String::new(),
            photographer: settings::get(settings::PHOTOGRAPHER).unwrap_or_default(),
        }
    }
}

/// A photo in flight between pages. The photo is removed from its page when
/// the drag starts and only inserted again when the drag ends, so crossing a
/// page boundary never invalidates two page layouts at once.
struct Drag {
    /// The page currently under the pointer. The photo is drawn on this page
    /// and dropped here.
    page: usize,
    image: CollageImage,
    offset_x: f32,
    offset_y: f32,
    moved: bool,
    /// Where the photo came from, so a plain click puts it back exactly and a
    /// swap knows where the other photo goes.
    origin_page: usize,
    origin_index: usize,
    origin_bounds: (f32, f32, f32, f32),
    /// The layout before the drag, committed to the undo history only if the
    /// photo actually moved.
    before: Snapshot,
}

struct Resizing {
    page: usize,
    index: usize,
    corner: Corner,
    fixed: Point,
    start_width: f32,
    start_height: f32,
    changed: bool,
    before: Snapshot,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NoticeKind {
    Error,
    Success,
}

struct Notice {
    kind: NoticeKind,
    text: String,
}

impl Notice {
    fn error(text: String) -> Self {
        Self {
            kind: NoticeKind::Error,
            text,
        }
    }

    fn success(text: String) -> Self {
        Self {
            kind: NoticeKind::Success,
            text,
        }
    }
}

#[derive(Debug, Clone)]
enum Message {
    AddPhotos,
    FilesDropped(Vec<PathBuf>),
    HoverChanged(bool),
    ImageLoaded {
        page: u64,
        order: u64,
        path: PathBuf,
        result: Result<CollageImage, String>,
    },
    SetLanguage(Language),
    ToggleSnap,
    ZoomIn,
    ZoomOut,
    ResetZoom,
    WheelScrolled(mouse::ScrollDelta),
    ModifiersChanged(keyboard::Modifiers),
    KeyPressed {
        key: Key,
        modifiers: keyboard::Modifiers,
        repeat: bool,
    },
    Undo,
    Redo,
    RemoveSelected,
    BringToFront,
    SendToBack,
    ClearAllPages,
    AddPage,
    DeletePage(usize),
    MovePage(usize, isize),
    SortPage(usize),
    ActivatePage(usize),
    DragStart {
        page: usize,
        index: usize,
        pointer: Point,
    },
    DragOver {
        page: usize,
        pointer: Point,
    },
    ResizeStart {
        page: usize,
        index: usize,
        corner: Corner,
    },
    ResizeMove {
        page: usize,
        pointer: Point,
    },
    PointerUp,
    GalleryTitleChanged(String),
    PhotographerChanged(String),
    ExportPage(usize),
    ExportAllPages,
    ExportBoth,
    ExportHtml,
    ExportFinished(Result<PathBuf, String>),
    OpenOutput,
    DismissNotice,
}

impl App {
    fn active(&self) -> &Page {
        &self.pages[self.active_page]
    }

    fn new_page(&mut self) -> Page {
        let page = Page::new(self.next_page_id);
        self.next_page_id += 1;
        page
    }

    fn busy(&self) -> bool {
        self.dragging.is_some() || self.resizing.is_some()
    }

    /// The selected photo as `(page, index)`. Only the active page shows a
    /// selection.
    fn selection(&self) -> Option<(usize, usize)> {
        if self.busy() {
            return None;
        }

        let page = self.pages.get(self.active_page)?;
        page.selected
            .filter(|index| *index < page.images.len())
            .map(|index| (self.active_page, index))
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            pages: self.pages.clone(),
            active_page: self.active_page,
        }
    }

    fn push_history(&mut self, snapshot: Snapshot) {
        self.undo_stack.push(snapshot);
        if self.undo_stack.len() > UNDO_LIMIT {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();
    }

    /// Records the current layout before a change so it can be undone.
    fn checkpoint(&mut self) {
        let snapshot = self.snapshot();
        self.push_history(snapshot);
    }

    fn restore(&mut self, snapshot: Snapshot) {
        self.pages = snapshot.pages;
        for page in &mut self.pages {
            page.selected = None;
        }
        if self.pages.is_empty() {
            let page = self.new_page();
            self.pages.push(page);
        }
        self.active_page = snapshot.active_page.min(self.pages.len() - 1);
        self.confirm_clear_all = false;
        self.drop_target = None;
    }

    fn undo(&mut self) {
        if self.busy() || self.exporting {
            return;
        }
        if let Some(snapshot) = self.undo_stack.pop() {
            let current = self.snapshot();
            self.redo_stack.push(current);
            self.restore(snapshot);
        }
    }

    fn redo(&mut self) {
        if self.busy() || self.exporting {
            return;
        }
        if let Some(snapshot) = self.redo_stack.pop() {
            let current = self.snapshot();
            self.undo_stack.push(current);
            self.restore(snapshot);
        }
    }

    fn page_source_directory(&self, page: usize) -> Option<&Path> {
        self.pages
            .get(page)?
            .images
            .first()
            .and_then(|image| image.path.parent())
    }

    fn any_source_directory(&self) -> Option<&Path> {
        self.pages
            .iter()
            .flat_map(|page| page.images.iter())
            .next()
            .and_then(|image| image.path.parent())
    }

    fn gallery_info(&self) -> GalleryInfo {
        GalleryInfo {
            title: self.gallery_title.clone(),
            photographer: self.photographer.clone(),
        }
    }

    fn page_images(&self) -> Vec<Vec<CollageImage>> {
        self.pages.iter().map(|page| page.images.clone()).collect()
    }

    /// The photo a dragged photo would swap with if released now.
    fn swap_target(&self) -> Option<(usize, usize)> {
        let drag = self.dragging.as_ref().filter(|drag| drag.moved)?;

        if self.modifiers.alt() {
            return None;
        }

        let (page, pointer) = self.drop_target.filter(|(page, _)| *page == drag.page)?;
        let index = collage::hit_test(&self.pages.get(page)?.images, pointer.x, pointer.y)?;
        Some((page, index))
    }

    fn add_paths(&mut self, paths: Vec<PathBuf>) -> Task<Message> {
        if self.pages.is_empty() {
            let page = self.new_page();
            self.pages.push(page);
            self.active_page = 0;
        }

        let collected = collage::collect_images(&paths);

        if collected.paths.is_empty() {
            self.notice = Some(Notice::error(
                self.language.no_supported_images().to_owned(),
            ));
            return Task::none();
        }

        // Skip photos that are already somewhere in the collage, in flight,
        // or still loading.
        let mut existing: HashSet<String> = self
            .pages
            .iter()
            .flat_map(|page| page.images.iter())
            .chain(self.dragging.as_ref().map(|drag| &drag.image))
            .map(|image| path_key(&image.path))
            .collect();
        existing.extend(self.pending_paths.iter().cloned());

        let paths: Vec<PathBuf> = collected
            .paths
            .into_iter()
            .filter(|path| !existing.contains(&path_key(path)))
            .collect();

        if paths.is_empty() {
            self.notice = Some(Notice::error(self.language.already_added().to_owned()));
            return Task::none();
        }

        if self.pending_loads == 0 {
            self.load_errors = 0;
            self.last_load_error = None;
            self.import = None;
            self.cascade_steps.clear();
        }

        // One undo step per import, however many drop events it arrives in.
        if self.import.is_none() {
            self.checkpoint();
        }

        let mut session = self.import.take().unwrap_or_else(|| {
            let page = &self.pages[self.active_page.min(self.pages.len() - 1)];
            ImportSession {
                target: page.id,
                split: page.images.is_empty(),
                count: 0,
            }
        });

        let mut assignments = Vec::with_capacity(paths.len());

        for path in paths {
            if session.split && session.count >= PAGE_IMPORT_CAPACITY {
                let page = self.new_page();
                session.target = page.id;
                session.count = 0;
                self.pages.push(page);
            }

            session.count += 1;
            let order = self.next_order;
            self.next_order += 1;
            self.pending_paths.insert(path_key(&path));
            assignments.push((session.target, order, path));
        }

        self.import = Some(session);
        self.pending_loads += assignments.len();
        self.notice = None;

        let (sender, receiver) = unbounded();

        LOAD_POOL.spawn(move || {
            use rayon::prelude::*;

            assignments.par_iter().for_each(|(page, order, path)| {
                let result = collage::load_preview(path);
                let _ = sender.unbounded_send(Message::ImageLoaded {
                    page: *page,
                    order: *order,
                    path: path.clone(),
                    result,
                });
            });
        });

        Task::stream(receiver)
    }

    /// Puts a freshly loaded photo on its page, in import order.
    fn insert_loaded(&mut self, page_id: u64, mut image: CollageImage) {
        if self.pages.is_empty() {
            let page = self.new_page();
            self.pages.push(page);
        }

        // A page deleted while its photos were loading hands them to the
        // active page instead of dropping them.
        let index = self
            .pages
            .iter()
            .position(|page| page.id == page_id)
            .unwrap_or(self.active_page.min(self.pages.len() - 1));
        let page_id = self.pages[index].id;
        let page = &mut self.pages[index];

        let position = page
            .images
            .iter()
            .position(|other| other.order > image.order)
            .unwrap_or(page.images.len());

        if !page.auto_layout {
            let step = self.cascade_steps.entry(page_id).or_insert(0);
            collage::cascade(&mut image, *step);
            *step += 1;
        }

        page.images.insert(position, image);

        if page.auto_layout {
            collage::apply_masonry(&mut page.images);
        }

        // Keep indices that point into this page valid.
        if let Some(selected) = page.selected.as_mut() {
            if position <= *selected {
                *selected += 1;
            }
        }
        if let Some(resizing) = self.resizing.as_mut() {
            if resizing.page == index && position <= resizing.index {
                resizing.index += 1;
            }
        }
        if let Some(drag) = self.dragging.as_mut() {
            if drag.origin_page == index && position <= drag.origin_index {
                drag.origin_index += 1;
            }
        }
    }

    fn finish_export(&mut self, result: Result<PathBuf, String>) {
        self.exporting = false;

        match result {
            Ok(path) => {
                self.last_output_dir = if path.is_dir() {
                    Some(path.clone())
                } else {
                    path.parent().map(Path::to_path_buf)
                };
                self.notice = Some(Notice::success(
                    self.language.exported(&path.display().to_string()),
                ));
            }
            Err(error) => {
                self.notice = Some(Notice::error(self.language.export_failed(&error)));
            }
        }
    }
}

/// Puts a floating photo back exactly where it came from. Used when an action
/// interrupts a drag.
fn cancel_drag(app: &mut App) {
    if let Some(mut drag) = app.dragging.take() {
        if app.pages.is_empty() {
            let page = app.new_page();
            app.pages.push(page);
        }

        let page = drag.origin_page.min(app.pages.len() - 1);
        let page_state = &mut app.pages[page];
        let index = drag.origin_index.min(page_state.images.len());
        drag.image.fit_into(drag.origin_bounds);
        page_state.images.insert(index, drag.image);
        page_state.selected = Some(index);
        app.active_page = page;
    }

    app.drop_target = None;
}

/// Finishes a drag: a plain click leaves everything as it was, a drop on
/// another photo swaps the two, and anything else places the photo where it
/// was released.
fn finish_drag(app: &mut App, drag: Drag, swap: Option<(usize, usize)>) {
    if app.pages.is_empty() {
        let page = app.new_page();
        app.pages.push(page);
    }

    if !drag.moved {
        let page = drag.origin_page.min(app.pages.len() - 1);
        let page_state = &mut app.pages[page];
        let index = drag.origin_index.min(page_state.images.len());
        page_state.images.insert(index, drag.image);
        page_state.selected = Some(index);
        app.active_page = page;
        return;
    }

    let Drag {
        page,
        mut image,
        origin_page,
        origin_index,
        origin_bounds,
        before,
        ..
    } = drag;
    app.push_history(before);

    let page = page.min(app.pages.len() - 1);
    let origin_page = origin_page.min(app.pages.len() - 1);

    if let Some((_, target)) = swap {
        // The two photos trade places: each is fitted into the other's box,
        // and they also trade positions in the stacking and reading order.
        let mut other = app.pages[page].images.remove(target);
        image.fit_into(other.bounds());
        other.fit_into(origin_bounds);

        app.pages[page].images.insert(target, image);
        let origin_index = origin_index.min(app.pages[origin_page].images.len());
        app.pages[origin_page].images.insert(origin_index, other);

        let selected = if origin_page == page && origin_index <= target {
            target + 1
        } else {
            target
        };
        app.pages[page].selected = Some(selected);
    } else {
        let snap = app.snap;
        let page_state = &mut app.pages[page];
        let (x, y) = collage::settle_on_page(
            &image,
            image.x,
            image.y,
            snap,
            &page_state.images,
            page_state.images.len(),
        );
        image.x = x;
        image.y = y;
        page_state.images.push(image);
        page_state.selected = Some(page_state.images.len() - 1);

        // A photo dragged off an automatic page leaves a gap: re-flow that
        // page. Pages arranged by hand are never moved.
        if origin_page != page && app.pages[origin_page].auto_layout {
            collage::apply_masonry(&mut app.pages[origin_page].images);
            app.pages[origin_page].selected = None;
        }
    }

    app.pages[page].auto_layout = false;
    if swap.is_some() {
        app.pages[origin_page].auto_layout = false;
    }
    app.active_page = page;
}

/// Converts a wheel delta into a zoom change. Wheel up (positive `y`) zooms
/// in, wheel down zooms out. Pixel-precision deltas from trackpads are scaled
/// down so they feel as smooth as line-based mouse wheels.
fn wheel_zoom(delta: mouse::ScrollDelta) -> f32 {
    match delta {
        mouse::ScrollDelta::Lines { y, .. } => y * ZOOM_WHEEL_STEP,
        mouse::ScrollDelta::Pixels { y, .. } => y * ZOOM_WHEEL_STEP / WHEEL_LINE_HEIGHT,
    }
}

/// Converts a wheel delta into a scroll offset, matching iced's normal
/// scrollable behaviour: a vertical wheel scrolls vertically and a horizontal
/// trackpad gesture scrolls horizontally. Shift swaps the axes. The wheel must
/// not jump between pages sideways on its own.
fn wheel_scroll(delta: mouse::ScrollDelta, shift: bool) -> (f32, f32) {
    let (x, y) = match delta {
        mouse::ScrollDelta::Lines { x, y } => (x * WHEEL_LINE_HEIGHT, y * WHEEL_LINE_HEIGHT),
        mouse::ScrollDelta::Pixels { x, y } => (x, y),
    };

    if shift {
        (-y, -x)
    } else {
        (-x, -y)
    }
}

/// Keyboard shortcuts. Command means Cmd on macOS and Ctrl elsewhere.
fn key_message(key: &Key, modifiers: keyboard::Modifiers) -> Option<Message> {
    match key.as_ref() {
        Key::Character(character) if modifiers.command() => {
            match character.to_lowercase().as_str() {
                "z" if modifiers.shift() => Some(Message::Redo),
                "z" => Some(Message::Undo),
                "y" => Some(Message::Redo),
                "=" | "+" => Some(Message::ZoomIn),
                "-" => Some(Message::ZoomOut),
                "0" => Some(Message::ResetZoom),
                _ => None,
            }
        }
        Key::Named(Named::Delete | Named::Backspace) => Some(Message::RemoveSelected),
        _ => None,
    }
}

fn update(app: &mut App, message: Message) -> Task<Message> {
    // The clear-all action uses a two-step confirmation. Any other action
    // cancels it so an armed button cannot linger unnoticed. Background
    // events, including the mouse release of the click that armed it, don't.
    if !matches!(
        message,
        Message::ClearAllPages
            | Message::PointerUp
            | Message::ModifiersChanged(_)
            | Message::WheelScrolled(_)
            | Message::HoverChanged(_)
            | Message::ImageLoaded { .. }
            | Message::ExportFinished(_)
    ) && app.confirm_clear_all
    {
        app.confirm_clear_all = false;
        app.notice = None;
    }

    match message {
        Message::AddPhotos => {
            let picked = rfd::FileDialog::new()
                .set_title(app.language.add_photos_title())
                .add_filter(
                    app.language.images_filter(),
                    &[
                        "jpg", "jpeg", "png", "webp", "tif", "tiff", "bmp", "ico", "tga", "qoi",
                        "dds", "hdr", "ff", "pnm", "pbm", "pgm", "ppm", "pam", "gif",
                    ],
                )
                .pick_files();

            if let Some(paths) = picked {
                app.add_paths(paths)
            } else {
                Task::none()
            }
        }
        Message::FilesDropped(paths) => {
            app.hovered = false;
            app.add_paths(paths)
        }
        Message::HoverChanged(hovered) => {
            app.hovered = hovered;
            Task::none()
        }
        Message::ImageLoaded {
            page,
            order,
            path,
            result,
        } => {
            app.pending_loads = app.pending_loads.saturating_sub(1);
            app.pending_paths.remove(&path_key(&path));

            match result {
                Ok(mut image) => {
                    image.order = order;
                    app.insert_loaded(page, image);
                }
                Err(error) => {
                    app.load_errors += 1;
                    let name = path
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_else(|| path.display().to_string());
                    app.last_load_error = Some(app.language.load_failed(&name, &error));
                }
            }

            if app.pending_loads == 0 {
                app.import = None;
                app.cascade_steps.clear();

                if app.load_errors > 0 {
                    let text = if app.load_errors == 1 {
                        app.last_load_error
                            .take()
                            .unwrap_or_else(|| app.language.load_failed_count(1))
                    } else {
                        app.language.load_failed_count(app.load_errors)
                    };
                    app.notice = Some(Notice::error(text));
                }
            }

            Task::none()
        }
        Message::SetLanguage(language) => {
            if app.language != language {
                app.language = language;
                language.save();
            }
            Task::none()
        }
        Message::ToggleSnap => {
            app.snap = !app.snap;
            Task::none()
        }
        Message::ZoomIn => {
            app.zoom = (app.zoom + ZOOM_STEP).min(ZOOM_MAX);
            Task::none()
        }
        Message::ZoomOut => {
            app.zoom = (app.zoom - ZOOM_STEP).max(ZOOM_MIN);
            Task::none()
        }
        Message::ResetZoom => {
            app.zoom = 1.0;
            Task::none()
        }
        Message::ModifiersChanged(modifiers) => {
            app.modifiers = modifiers;
            Task::none()
        }
        Message::KeyPressed {
            key,
            modifiers,
            repeat,
        } => {
            if let Some(message) = key_message(&key, modifiers) {
                return update(app, message);
            }

            match key.as_ref() {
                Key::Named(Named::Escape) => {
                    if let Some(page) = app.pages.get_mut(app.active_page) {
                        page.selected = None;
                    }
                    app.notice = None;
                }
                Key::Named(
                    named @ (Named::ArrowLeft
                    | Named::ArrowRight
                    | Named::ArrowUp
                    | Named::ArrowDown),
                ) => {
                    if let Some((page, index)) = app.selection() {
                        // Holding an arrow key is one undo step.
                        if !repeat {
                            app.checkpoint();
                        }

                        let step = if modifiers.shift() {
                            NUDGE_STEP_LARGE
                        } else {
                            NUDGE_STEP
                        };
                        // Steps are page fractions; scale the horizontal one
                        // so a nudge moves the same distance on both axes.
                        let step_x = step * CANVAS_H / CANVAS_W;
                        let (dx, dy) = match named {
                            Named::ArrowLeft => (-step_x, 0.0),
                            Named::ArrowRight => (step_x, 0.0),
                            Named::ArrowUp => (0.0, -step),
                            _ => (0.0, step),
                        };

                        let page_state = &mut app.pages[page];
                        collage::nudge(&mut page_state.images[index], dx, dy);
                        page_state.auto_layout = false;
                    }
                }
                _ => {}
            }

            Task::none()
        }
        Message::Undo => {
            app.undo();
            Task::none()
        }
        Message::Redo => {
            app.redo();
            Task::none()
        }
        Message::RemoveSelected => {
            if let Some((page, index)) = app.selection() {
                app.checkpoint();
                let page_state = &mut app.pages[page];
                page_state.images.remove(index);
                page_state.selected = None;

                if page_state.auto_layout {
                    collage::apply_masonry(&mut page_state.images);
                }
            }
            Task::none()
        }
        Message::BringToFront => {
            if let Some((page, index)) = app.selection() {
                if index + 1 < app.pages[page].images.len() {
                    app.checkpoint();
                    let page_state = &mut app.pages[page];
                    let image = page_state.images.remove(index);
                    page_state.images.push(image);
                    page_state.selected = Some(page_state.images.len() - 1);
                }
            }
            Task::none()
        }
        Message::SendToBack => {
            if let Some((page, index)) = app.selection() {
                if index > 0 {
                    app.checkpoint();
                    let page_state = &mut app.pages[page];
                    let image = page_state.images.remove(index);
                    page_state.images.insert(0, image);
                    page_state.selected = Some(0);
                }
            }
            Task::none()
        }
        Message::WheelScrolled(delta) => {
            if app.modifiers.command() || app.modifiers.control() {
                if !app.exporting {
                    app.zoom = (app.zoom + wheel_zoom(delta)).clamp(ZOOM_MIN, ZOOM_MAX);
                }
                Task::none()
            } else {
                let (x, y) = wheel_scroll(delta, app.modifiers.shift());

                if x.abs() <= f32::EPSILON && y.abs() <= f32::EPSILON {
                    Task::none()
                } else {
                    operation::scroll_by(
                        Id::new(PAGES_SCROLL_ID),
                        scrollable::AbsoluteOffset { x, y },
                    )
                }
            }
        }
        Message::ClearAllPages => {
            if !app.exporting {
                if app.confirm_clear_all {
                    app.checkpoint();
                    let page = app.new_page();
                    app.pages = vec![page];
                    app.active_page = 0;
                    app.dragging = None;
                    app.resizing = None;
                    app.drop_target = None;
                    app.confirm_clear_all = false;
                    app.notice = None;
                } else {
                    cancel_drag(app);
                    app.confirm_clear_all = true;
                    app.notice = Some(Notice::error(app.language.clear_all_confirm().to_owned()));
                }
            }
            Task::none()
        }
        Message::AddPage => {
            cancel_drag(app);
            app.checkpoint();
            let page = app.new_page();
            app.pages.push(page);
            app.active_page = app.pages.len() - 1;
            app.resizing = None;
            app.notice = None;
            Task::none()
        }
        Message::DeletePage(page) => {
            if !app.exporting && app.pages.len() > 1 && page < app.pages.len() {
                cancel_drag(app);
                app.checkpoint();
                app.pages.remove(page);

                if app.active_page > page {
                    app.active_page -= 1;
                } else if app.active_page >= app.pages.len() {
                    app.active_page = app.pages.len() - 1;
                }

                app.resizing = None;
                app.notice = None;
            }
            Task::none()
        }
        Message::MovePage(page, direction) => {
            let target = page as isize + direction;

            if !app.exporting && page < app.pages.len() && target >= 0 {
                let target = target as usize;

                if target < app.pages.len() {
                    cancel_drag(app);
                    app.checkpoint();
                    app.pages.swap(page, target);
                    app.active_page = target;
                    app.resizing = None;
                }
            }
            Task::none()
        }
        Message::SortPage(page) => {
            cancel_drag(app);

            if page < app.pages.len() {
                app.checkpoint();
                let page_state = &mut app.pages[page];
                collage::apply_masonry(&mut page_state.images);
                page_state.selected = None;
                page_state.auto_layout = true;
                app.active_page = page;
                app.resizing = None;
            }
            Task::none()
        }
        Message::ActivatePage(page) => {
            cancel_drag(app);

            if page < app.pages.len() {
                // Clicking the empty part of a page clears the selection, so
                // Delete never removes a photo the photographer cannot see
                // selected.
                app.pages[page].selected = None;
                app.active_page = page;
                app.resizing = None;
            }
            Task::none()
        }
        Message::DragStart {
            page,
            index,
            pointer,
        } => {
            if app.exporting || app.busy() {
                return Task::none();
            }

            let before = app.snapshot();

            if let Some(page_state) = app.pages.get_mut(page) {
                if index < page_state.images.len() {
                    let image = page_state.images.remove(index);
                    let offset_x = pointer.x - image.x;
                    let offset_y = pointer.y - image.y;
                    let origin_bounds = image.bounds();
                    page_state.selected = None;
                    app.active_page = page;
                    app.dragging = Some(Drag {
                        page,
                        image,
                        offset_x,
                        offset_y,
                        moved: false,
                        origin_page: page,
                        origin_index: index,
                        origin_bounds,
                        before,
                    });
                    app.drop_target = Some((page, pointer));
                    app.resizing = None;
                }
            }
            Task::none()
        }
        Message::DragOver { page, pointer } => {
            if page < app.pages.len() {
                let snap = app.snap;

                if let Some(drag) = app.dragging.as_mut() {
                    let raw_x = pointer.x - drag.offset_x;
                    let raw_y = pointer.y - drag.offset_y;

                    if let Some(target) = app.pages.get(page) {
                        let exclude = target.images.len();
                        let (x, y) = collage::drag_position(
                            &drag.image,
                            raw_x,
                            raw_y,
                            snap,
                            &target.images,
                            exclude,
                        );
                        drag.image.x = x;
                        drag.image.y = y;
                    }

                    drag.page = page;
                    drag.moved = true;
                }

                app.active_page = page;
                app.drop_target = Some((page, pointer));
            }
            Task::none()
        }
        Message::ResizeStart {
            page,
            index,
            corner,
        } => {
            cancel_drag(app);

            if app.exporting {
                return Task::none();
            }

            let before = app.snapshot();

            if let Some(page_state) = app.pages.get_mut(page) {
                if let Some(image) = page_state.images.get(index) {
                    let fixed = corner.fixed_corner(
                        Point::new(image.x, image.y),
                        image.width,
                        image.height,
                    );
                    let start_width = image.width;
                    let start_height = image.height;
                    page_state.selected = Some(index);
                    app.active_page = page;
                    app.resizing = Some(Resizing {
                        page,
                        index,
                        corner,
                        fixed,
                        start_width,
                        start_height,
                        changed: false,
                        before,
                    });
                    app.drop_target = None;
                }
            }
            Task::none()
        }
        Message::ResizeMove { page, pointer } => {
            if let Some(resizing) = app.resizing.as_mut() {
                if resizing.page == page {
                    if let Some(image) = app
                        .pages
                        .get_mut(page)
                        .and_then(|page_state| page_state.images.get_mut(resizing.index))
                    {
                        let (x, y, width, height) = collage::resize_from_corner(
                            resizing.corner,
                            pointer,
                            resizing.fixed,
                            resizing.start_width,
                            resizing.start_height,
                        );
                        image.x = x;
                        image.y = y;
                        image.width = width;
                        image.height = height;
                        resizing.changed = true;
                    }
                }
            }
            Task::none()
        }
        Message::PointerUp => {
            // The floating photo is inserted into its page only now, so the
            // page layouts stay untouched while the pointer crosses between
            // them.
            // Work out the swap target while the drag is still in progress.
            let swap = app.swap_target();
            if let Some(drag) = app.dragging.take() {
                finish_drag(app, drag, swap);
            }

            if let Some(resizing) = app.resizing.take() {
                if resizing.changed {
                    if let Some(page) = app.pages.get_mut(resizing.page) {
                        page.auto_layout = false;
                    }
                    app.push_history(resizing.before);
                }
            }

            app.drop_target = None;
            Task::none()
        }
        Message::GalleryTitleChanged(title) => {
            app.gallery_title = title;
            Task::none()
        }
        Message::PhotographerChanged(name) => {
            settings::set(settings::PHOTOGRAPHER, name.trim());
            app.photographer = name;
            Task::none()
        }
        Message::ExportPage(page) => {
            let Some(page_state) = app.pages.get(page) else {
                return Task::none();
            };

            if page_state.images.is_empty() {
                app.notice = Some(Notice::error(app.language.no_page_images().to_owned()));
                return Task::none();
            }

            if app.exporting {
                return Task::none();
            }

            let mut dialog = rfd::FileDialog::new()
                .set_title(app.language.save_image_title())
                .set_file_name(format!("collage-page-{}.jpg", page + 1))
                .add_filter("JPEG", &["jpg", "jpeg"])
                .add_filter("PNG", &["png"]);

            if let Some(directory) = app.page_source_directory(page) {
                dialog = dialog.set_directory(directory);
            }

            let Some(mut path) = save_file_safely(dialog) else {
                return Task::none();
            };

            let extension = path
                .extension()
                .and_then(|extension| extension.to_str())
                .map(|extension| extension.to_ascii_lowercase());

            if !matches!(extension.as_deref(), Some("png" | "jpg" | "jpeg")) {
                path.set_extension("jpg");
            }

            let images = page_state.images.clone();
            app.active_page = page;
            app.exporting = true;
            app.notice = None;

            Task::perform(
                async move { collage::export_image(&images, &path).map(|_| path) },
                Message::ExportFinished,
            )
        }
        Message::ExportAllPages => {
            if app.pages.iter().all(|page| page.images.is_empty()) {
                app.notice = Some(Notice::error(app.language.no_images().to_owned()));
                return Task::none();
            }

            if app.exporting {
                return Task::none();
            }

            let mut dialog = rfd::FileDialog::new().set_title(app.language.export_all_title());

            if let Some(directory) = app.any_source_directory() {
                dialog = dialog.set_directory(directory);
            }

            let Some(directory) = pick_folder_safely(dialog) else {
                return Task::none();
            };

            let pages = app.page_images();
            app.exporting = true;
            app.notice = None;

            Task::perform(
                async move { collage::export_all_pages(&pages, &directory) },
                Message::ExportFinished,
            )
        }
        Message::ExportBoth => {
            if app.pages.iter().all(|page| page.images.is_empty()) {
                app.notice = Some(Notice::error(app.language.no_images().to_owned()));
                return Task::none();
            }

            if app.exporting {
                return Task::none();
            }

            let mut dialog = rfd::FileDialog::new().set_title(app.language.export_both_title());

            if let Some(directory) = app.any_source_directory() {
                dialog = dialog.set_directory(directory);
            }

            let Some(directory) = pick_folder_safely(dialog) else {
                return Task::none();
            };

            let pages = app.page_images();
            let language = app.language;
            let info = app.gallery_info();
            app.exporting = true;
            app.notice = None;

            Task::perform(
                async move { collage::export_presentation(&pages, &directory, language, &info) },
                Message::ExportFinished,
            )
        }
        Message::ExportHtml => {
            if app.pages.iter().all(|page| page.images.is_empty()) {
                app.notice = Some(Notice::error(app.language.no_images().to_owned()));
                return Task::none();
            }

            if app.exporting {
                return Task::none();
            }

            let mut dialog = rfd::FileDialog::new().set_title(app.language.export_html_title());

            if let Some(directory) = app.any_source_directory() {
                dialog = dialog.set_directory(directory);
            }

            let Some(directory) = pick_folder_safely(dialog) else {
                return Task::none();
            };
            let path = directory.join("index.html");

            let pages = app.page_images();
            let language = app.language;
            let info = app.gallery_info();
            app.exporting = true;
            app.notice = None;

            Task::perform(
                async move { collage::export_html(&pages, &path, language, &info).map(|_| path) },
                Message::ExportFinished,
            )
        }
        Message::ExportFinished(result) => {
            app.finish_export(result);
            Task::none()
        }
        Message::OpenOutput => {
            if let Some(directory) = &app.last_output_dir {
                reveal_in_file_manager(directory);
            }
            Task::none()
        }
        Message::DismissNotice => {
            app.notice = None;
            Task::none()
        }
    }
}

fn subscription(_app: &App) -> Subscription<Message> {
    iced::event::listen_with(|event, status, _window| match event {
        iced::Event::Window(window::Event::FileDropped(path)) => {
            Some(Message::FilesDropped(vec![path]))
        }
        iced::Event::Window(window::Event::FileHovered(_)) => Some(Message::HoverChanged(true)),
        iced::Event::Window(window::Event::FilesHoveredLeft) => Some(Message::HoverChanged(false)),
        // Track modifiers so the wheel knows whether to zoom or scroll, and a
        // drag knows whether Alt/Option is held.
        iced::Event::Keyboard(keyboard::Event::ModifiersChanged(modifiers)) => {
            Some(Message::ModifiersChanged(modifiers))
        }
        // Shortcuts only fire when no widget (such as a focused text field)
        // used the key, so Backspace in the gallery title never deletes a
        // photo.
        iced::Event::Keyboard(keyboard::Event::KeyPressed {
            key,
            modifiers,
            repeat,
            ..
        }) if status == iced::event::Status::Ignored => Some(Message::KeyPressed {
            key,
            modifiers,
            repeat,
        }),
        // End a drag or resize even when the button is released outside.
        iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
            Some(Message::PointerUp)
        }
        _ => None,
    })
}

fn save_file_safely(dialog: rfd::FileDialog) -> Option<PathBuf> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| dialog.save_file()))
        .ok()
        .flatten()
}

fn pick_folder_safely(dialog: rfd::FileDialog) -> Option<PathBuf> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| dialog.pick_folder()))
        .ok()
        .flatten()
}

fn reveal_in_file_manager(path: &Path) {
    #[cfg(target_os = "windows")]
    let _ = Command::new("explorer").arg(path).spawn();

    #[cfg(target_os = "macos")]
    let _ = Command::new("open").arg(path).spawn();

    #[cfg(all(unix, not(target_os = "macos")))]
    let _ = Command::new("xdg-open").arg(path).spawn();
}

// ---------------------------------------------------------------------------
// View
// ---------------------------------------------------------------------------

fn view(app: &App) -> Element<'_, Message> {
    let mut content = column![top_bar(app)]
        .spacing(12)
        .width(Length::Fill)
        .height(Length::Fill);

    if let Some(notice) = &app.notice {
        content = content.push(notice_view(app.language, notice));
    }

    content = content.push(pages_view(app));
    content = content.push(footer(app));

    container(content)
        .padding(16)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(|_theme| container::Style {
            background: Some(STONE_100.into()),
            ..container::Style::default()
        })
        .into()
}

/// The brand row and the toolbar share one white card, like the cards on the
/// photographer's website.
fn top_bar(app: &App) -> Element<'_, Message> {
    let language = app.language;

    let brand = row![
        container(icon("table-cells-large", 16.0, Color::WHITE))
            .width(Length::Fixed(40.0))
            .height(Length::Fixed(40.0))
            .align_x(Alignment::Center)
            .align_y(Alignment::Center)
            .style(|_theme| container::Style {
                background: Some(STONE_900.into()),
                ..container::Style::default()
            }),
        column![
            text(language.title().to_uppercase())
                .size(13)
                .font(BOLD)
                .color(STONE_900),
            text(language.subtitle().to_uppercase())
                .size(9)
                .font(BOLD)
                .color(STONE_400),
        ]
        .spacing(4),
        Space::new().width(Length::Fill),
        language_switch(language),
    ]
    .spacing(14)
    .align_y(Alignment::Center)
    .width(Length::Fill);

    container(column![brand, divider(), toolbar(app)].spacing(12))
        .padding([14, 18])
        .width(Length::Fill)
        .style(card_style)
        .into()
}

fn toolbar(app: &App) -> Element<'_, Message> {
    let language = app.language;
    let has_images = app.pages.iter().any(|page| !page.images.is_empty());
    let can_clear_all = !app.exporting && (has_images || app.pages.len() > 1);
    let idle = !app.exporting && !app.busy();
    let selection = app.selection().filter(|_| !app.exporting);
    let selection_count = selection.map_or(0, |(page, _)| app.pages[page].images.len());

    row![
        primary_button_with_icon(
            "plus",
            language.add_photos(),
            (!app.exporting).then_some(Message::AddPhotos)
        ),
        Space::new().width(Length::Fixed(6.0)),
        icon_button(
            "rotate-left",
            language.undo(),
            (idle && !app.undo_stack.is_empty()).then_some(Message::Undo),
        ),
        icon_button(
            "rotate-right",
            language.redo(),
            (idle && !app.redo_stack.is_empty()).then_some(Message::Redo),
        ),
        vertical_divider(),
        icon_button(
            "arrow-up",
            language.bring_to_front(),
            selection
                .filter(|(_, index)| index + 1 < selection_count)
                .map(|_| Message::BringToFront),
        ),
        icon_button(
            "arrow-down",
            language.send_to_back(),
            selection
                .filter(|(_, index)| *index > 0)
                .map(|_| Message::SendToBack),
        ),
        icon_button(
            "trash-can",
            language.remove_photo(),
            selection.map(|_| Message::RemoveSelected),
        ),
        Space::new().width(Length::Fill),
        zoom_controls(app),
        Space::new().width(Length::Fill),
        toggle_icon_button(
            "magnet",
            language.snap(),
            app.snap,
            (!app.exporting).then_some(Message::ToggleSnap),
        ),
        toggle_icon_button(
            "broom",
            language.clear_all_pages(),
            app.confirm_clear_all,
            can_clear_all.then_some(Message::ClearAllPages),
        ),
    ]
    .spacing(6)
    .align_y(Alignment::Center)
    .width(Length::Fill)
    .into()
}

fn zoom_controls(app: &App) -> Element<'_, Message> {
    let language = app.language;
    let enabled = !app.exporting;
    let can_reset = enabled && (app.zoom - 1.0).abs() > f32::EPSILON;
    let reset: Element<'_, Message> = tooltip(
        button(
            text(format!("{:.0}%", app.zoom * 100.0))
                .size(10)
                .font(BOLD)
                .color(if enabled { STONE_900 } else { STONE_400 }),
        )
        .on_press_maybe(can_reset.then_some(Message::ResetZoom))
        .padding([8, 10])
        .style(ghost_button),
        tooltip_label(language.zoom_reset()),
        tooltip::Position::Bottom,
    )
    .gap(6)
    .into();

    row![
        icon_button(
            "magnifying-glass-minus",
            language.zoom_out(),
            (enabled && app.zoom > ZOOM_MIN).then_some(Message::ZoomOut),
        ),
        reset,
        icon_button(
            "magnifying-glass-plus",
            language.zoom_in(),
            (enabled && app.zoom < ZOOM_MAX).then_some(Message::ZoomIn),
        ),
    ]
    .spacing(2)
    .align_y(Alignment::Center)
    .into()
}

fn pages_view(app: &App) -> Element<'_, Message> {
    responsive(move |size| {
        let plus_width = (size.width * 0.16).clamp(88.0, 150.0);
        let available_width = (size.width - plus_width - 52.0).max(120.0);
        let available_height = (size.height - 64.0).max(150.0);

        let page_width = (available_height * (CANVAS_W / CANVAS_H)).min(available_width) * app.zoom;
        let page_height = page_width * (CANVAS_H / CANVAS_W);
        let page_size = Size::new(page_width, page_height);

        let mut pages = Row::new()
            .spacing(14)
            .align_y(Alignment::End)
            .padding([0, 2]);

        for (index, page) in app.pages.iter().enumerate() {
            pages = pages.push(page_view(app, index, page, page_size));
        }

        pages = pages.push(add_page_card(app.language, page_size));

        // Capture the wheel ourselves so Ctrl/Cmd+wheel (and trackpad pinch,
        // which is reported the same way) can zoom while a plain wheel keeps
        // its normal scrolling behaviour. `mouse_area` lives *inside* the
        // scrollable because iced forwards events to the content first; that
        // makes the capture reliable even after a scrollbar appears.
        let pages = mouse_area(pages).on_scroll(Message::WheelScrolled);

        scrollable(pages)
            .id(Id::new(PAGES_SCROLL_ID))
            .direction(scrollable::Direction::Both {
                horizontal: scrollable::Scrollbar::new().width(6).scroller_width(6),
                vertical: scrollable::Scrollbar::new().width(6).scroller_width(6),
            })
            .width(Length::Fill)
            .height(Length::Fill)
            .style(pages_scrollable_style)
            .into()
    })
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

fn page_view<'a>(app: &'a App, index: usize, page: &'a Page, size: Size) -> Element<'a, Message> {
    let active = index == app.active_page;
    let floating = app
        .dragging
        .as_ref()
        .filter(|drag| drag.page == index)
        .map(|drag| &drag.image);
    let is_drop_target = (app.dragging.is_some()
        && app
            .drop_target
            .is_some_and(|(drop_page, _)| drop_page == index))
        || (app.hovered && active);
    let swap_target = app
        .swap_target()
        .filter(|(page, _)| *page == index)
        .map(|(_, image)| image);

    let canvas = iced::widget::canvas(CollageCanvas {
        page: index,
        images: &page.images,
        // Hide selection handles while a photo is in flight so an unrelated
        // page selection cannot appear when the active page follows the drag.
        selected: if active && app.dragging.is_none() {
            page.selected
        } else {
            None
        },
        dragging: app.dragging.is_some(),
        floating,
        swap_target,
        resizing: app
            .resizing
            .as_ref()
            .filter(|resizing| resizing.page == index)
            .map(|resizing| resizing.corner),
        empty_hint: app.language.empty_page(),
        empty_detail: app.language.empty_workspace_hint(),
    })
    .width(Length::Fixed(size.width))
    .height(Length::Fixed(size.height));

    let has_images = !page.images.is_empty();
    let compact = size.width < 380.0;
    let enabled = !app.exporting;
    let mut label = Row::new()
        .spacing(2)
        .align_y(Alignment::Center)
        .width(Length::Fixed(size.width));

    label = label.push(
        text(app.language.page_label(index + 1).to_uppercase())
            .size(10)
            .font(BOLD)
            .color(if active { STONE_900 } else { STONE_400 }),
    );

    if !compact && has_images {
        label = label.push(Space::new().width(Length::Fixed(8.0)));
        label = label.push(
            text(app.language.photo_count(page.images.len()).to_uppercase())
                .size(9)
                .font(BOLD)
                .color(STONE_400),
        );
    }

    label = label.push(Space::new().width(Length::Fill));

    let sort_message = (has_images && enabled).then_some(Message::SortPage(index));
    let export_message = (has_images && enabled).then_some(Message::ExportPage(index));

    label = label.push(compact_icon_button(
        "chevron-left",
        app.language.move_page_left(),
        (enabled && index > 0).then_some(Message::MovePage(index, -1)),
    ));
    label = label.push(compact_icon_button(
        "chevron-right",
        app.language.move_page_right(),
        (enabled && index + 1 < app.pages.len()).then_some(Message::MovePage(index, 1)),
    ));
    label = label.push(if compact {
        compact_icon_button("table-cells-large", app.language.sort_page(), sort_message)
    } else {
        page_text_button("table-cells-large", app.language.sort_page(), sort_message)
    });
    label = label.push(if compact {
        compact_icon_button("download", app.language.export_image(), export_message)
    } else {
        page_text_button("download", app.language.export_image(), export_message)
    });
    label = label.push(compact_icon_button(
        "trash",
        app.language.delete_page(),
        (app.pages.len() > 1 && enabled).then_some(Message::DeletePage(index)),
    ));

    let page_column = column![label, canvas]
        .spacing(4)
        .width(Length::Fixed(size.width));

    container(page_column)
        .padding(8)
        .style(page_frame_style(active, is_drop_target))
        .into()
}

/// The add-page card is the same size as a page so the strip reads as a row of
/// equal A4 sheets ending in a blank one.
fn add_page_card(language: Language, page_size: Size) -> Element<'static, Message> {
    button(
        container(
            column![
                icon("plus", 18.0, STONE_400),
                text(language.add_page().to_uppercase())
                    .size(9)
                    .font(BOLD)
                    .color(STONE_400),
            ]
            .spacing(10)
            .align_x(Alignment::Center),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Alignment::Center)
        .align_y(Alignment::Center),
    )
    .on_press(Message::AddPage)
    .width(Length::Fixed(page_size.width))
    .height(Length::Fixed(page_size.height))
    .padding(0)
    .style(add_page_button)
    .into()
}

fn notice_view(language: Language, notice: &Notice) -> Element<'_, Message> {
    let (icon_name, color) = match notice.kind {
        NoticeKind::Error => ("circle-exclamation", RED_700),
        NoticeKind::Success => ("circle-check", EMERALD),
    };

    container(
        row![
            icon(icon_name, 13.0, color),
            text(&notice.text)
                .size(12)
                .color(STONE_900)
                .width(Length::Fill),
            icon_button("xmark", language.dismiss(), Some(Message::DismissNotice)),
        ]
        .spacing(10)
        .align_y(Alignment::Center)
        .width(Length::Fill),
    )
    .padding([4, 14])
    .width(Length::Fill)
    .style(notice_style(notice.kind))
    .into()
}

fn footer(app: &App) -> Element<'_, Message> {
    let language = app.language;
    let page = app.active();

    // One short status line: what is happening now, or a hint for what the
    // photographer can do next.
    let status: (&'static str, Color, String) = if app.exporting {
        ("gears", STONE_900, language.exporting().to_owned())
    } else if app.pending_loads > 0 {
        (
            "circle-notch",
            STONE_900,
            language.loading(app.pending_loads),
        )
    } else if app.hovered {
        (
            "circle-plus",
            EMERALD,
            language.drop_to_add(app.active_page + 1),
        )
    } else if app.dragging.as_ref().is_some_and(|drag| drag.moved) {
        if app.swap_target().is_some() {
            ("arrow-right-arrow-left", EMERALD, language.swap_hint())
        } else {
            (
                "arrow-right-arrow-left",
                STONE_400,
                language.move_hint().to_owned(),
            )
        }
    } else if app.selection().is_some() {
        ("keyboard", STONE_400, language.selection_hint().to_owned())
    } else if page.images.is_empty() {
        (
            "file",
            STONE_400,
            language.page_indicator(app.active_page + 1, app.pages.len()),
        )
    } else {
        (
            "images",
            STONE_400,
            format!(
                "{} · {}",
                language.page_indicator(app.active_page + 1, app.pages.len()),
                language.photo_count(page.images.len())
            ),
        )
    };

    // The status line and the gallery fields give way when the window is
    // narrow; the export buttons always keep their full size.
    let status_row = container(
        row![
            icon(status.0, 11.0, status.1),
            text(status.2)
                .size(11)
                .color(STONE_500)
                .wrapping(text::Wrapping::None),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .width(Length::FillPortion(2))
    .clip(true);

    let can_export = app.pages.iter().any(|page| !page.images.is_empty()) && !app.exporting;

    let gallery = tooltip(
        row![
            text(language.gallery_label().to_uppercase())
                .size(9)
                .font(BOLD)
                .color(STONE_400),
            container(
                text_input(language.gallery_title_placeholder(), &app.gallery_title)
                    .on_input(Message::GalleryTitleChanged)
                    .size(12)
                    .padding([7, 10])
                    .style(input_style),
            )
            .width(Length::FillPortion(3))
            .max_width(220),
            container(
                text_input(language.photographer_placeholder(), &app.photographer)
                    .on_input(Message::PhotographerChanged)
                    .size(12)
                    .padding([7, 10])
                    .style(input_style),
            )
            .width(Length::FillPortion(2))
            .max_width(190),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .width(Length::FillPortion(5)),
        tooltip_label(language.gallery_hint()),
        tooltip::Position::Top,
    )
    .gap(8);

    let mut actions = Row::new().spacing(6).align_y(Alignment::Center);

    if app.last_output_dir.is_some() && !app.exporting {
        actions = actions.push(icon_button(
            "folder-open",
            language.open_folder(),
            Some(Message::OpenOutput),
        ));
    }

    actions = actions
        .push(secondary_button_with_icon(
            "download",
            language.export_all_pages(),
            can_export.then_some(Message::ExportAllPages),
        ))
        .push(secondary_button_with_icon(
            "file-code",
            language.export_html(),
            can_export.then_some(Message::ExportHtml),
        ))
        .push(primary_button_with_icon(
            "box-archive",
            language.export_both(),
            can_export.then_some(Message::ExportBoth),
        ));

    container(
        row![status_row, gallery, vertical_divider(), actions]
            .spacing(12)
            .align_y(Alignment::Center)
            .width(Length::Fill),
    )
    .padding([10, 14])
    .width(Length::Fill)
    .style(card_style)
    .into()
}

fn divider() -> Element<'static, Message> {
    container(Space::new())
        .width(Length::Fill)
        .height(Length::Fixed(1.0))
        .style(|_theme| container::Style {
            background: Some(STONE_100.into()),
            ..container::Style::default()
        })
        .into()
}

fn vertical_divider() -> Element<'static, Message> {
    container(Space::new())
        .width(Length::Fixed(1.0))
        .height(Length::Fixed(22.0))
        .style(|_theme| container::Style {
            background: Some(STONE_200.into()),
            ..container::Style::default()
        })
        .into()
}

fn button_label(name: &'static str, label: &str, color: Color) -> Element<'static, Message> {
    row![
        icon(name, 11.0, color),
        text(label.to_uppercase()).size(10).font(BOLD),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .into()
}

fn primary_button_with_icon(
    name: &'static str,
    label: &str,
    message: Option<Message>,
) -> Element<'static, Message> {
    let color = if message.is_some() {
        Color::WHITE
    } else {
        STONE_400
    };

    button(button_label(name, label, color))
        .on_press_maybe(message)
        .padding([9, 14])
        .style(primary_button)
        .into()
}

fn secondary_button_with_icon(
    name: &'static str,
    label: &str,
    message: Option<Message>,
) -> Element<'static, Message> {
    let color = if message.is_some() {
        STONE_900
    } else {
        STONE_400
    };

    button(button_label(name, label, color))
        .on_press_maybe(message)
        .padding([8, 13])
        .style(secondary_button)
        .into()
}

fn page_text_button(
    name: &'static str,
    label: &'static str,
    message: Option<Message>,
) -> Element<'static, Message> {
    button(
        row![
            icon(
                name,
                10.0,
                if message.is_some() {
                    STONE_900
                } else {
                    STONE_300
                }
            ),
            text(label.to_uppercase()).size(9).font(BOLD),
        ]
        .spacing(5)
        .align_y(Alignment::Center),
    )
    .on_press_maybe(message)
    .padding([5, 7])
    .style(ghost_button)
    .into()
}

fn icon(name: &str, size: f32, color: Color) -> Element<'static, Message> {
    fa_icon_solid::<Theme>(name).size(size).color(color).into()
}

fn icon_button(
    name: &'static str,
    hint: impl Into<String>,
    message: Option<Message>,
) -> Element<'static, Message> {
    tooltip(
        button(icon(
            name,
            13.0,
            if message.is_some() {
                STONE_900
            } else {
                STONE_300
            },
        ))
        .on_press_maybe(message)
        .padding([8, 10])
        .style(ghost_button),
        tooltip_label(hint),
        tooltip::Position::Bottom,
    )
    .gap(6)
    .into()
}

fn compact_icon_button(
    name: &'static str,
    hint: impl Into<String>,
    message: Option<Message>,
) -> Element<'static, Message> {
    tooltip(
        button(icon(
            name,
            10.0,
            if message.is_some() {
                STONE_500
            } else {
                STONE_200
            },
        ))
        .on_press_maybe(message)
        .padding([5, 6])
        .style(ghost_button),
        tooltip_label(hint),
        tooltip::Position::Top,
    )
    .gap(6)
    .into()
}

fn toggle_icon_button(
    name: &'static str,
    hint: impl Into<String>,
    active: bool,
    message: Option<Message>,
) -> Element<'static, Message> {
    let color = if active {
        Color::WHITE
    } else if message.is_some() {
        STONE_900
    } else {
        STONE_300
    };

    tooltip(
        button(icon(name, 13.0, color))
            .on_press_maybe(message)
            .padding([8, 10])
            .style(toggle_button_style(active)),
        tooltip_label(hint),
        tooltip::Position::Bottom,
    )
    .gap(6)
    .into()
}

fn tooltip_label(hint: impl Into<String>) -> Element<'static, Message> {
    container(text(hint.into()).size(11).color(Color::WHITE))
        .padding([6, 9])
        .max_width(320)
        .style(tooltip_style)
        .into()
}

/// A two-segment language switch: flag and language code, with the active
/// language filled in near-black like the website's buttons.
fn language_switch(current: Language) -> Element<'static, Message> {
    let segment = |language: Language,
                   handle: &'static LazyLock<ImageHandle>,
                   code: &'static str,
                   hint: &'static str| {
        let selected = current == language;

        tooltip(
            button(
                row![
                    iced::widget::image((**handle).clone())
                        .width(Length::Fixed(18.0))
                        .height(Length::Fixed(12.0))
                        .opacity(if selected { 1.0_f32 } else { 0.55 }),
                    text(code).size(9).font(BOLD),
                ]
                .spacing(7)
                .align_y(Alignment::Center),
            )
            .on_press(Message::SetLanguage(language))
            .padding([7, 10])
            .style(language_segment_style(selected)),
            tooltip_label(hint),
            tooltip::Position::Bottom,
        )
        .gap(6)
    };

    container(
        row![
            segment(Language::English, &FLAG_EN_HANDLE, "EN", current.english()),
            segment(Language::Swedish, &FLAG_SV_HANDLE, "SV", current.swedish()),
        ]
        .spacing(0),
    )
    .padding(1)
    .style(|_theme| container::Style {
        background: Some(Color::WHITE.into()),
        border: square(STONE_200, 1.0),
        ..container::Style::default()
    })
    .into()
}

// ---------------------------------------------------------------------------
// Styling
// ---------------------------------------------------------------------------

fn app_theme() -> Theme {
    Theme::custom(
        "Collage Editor",
        theme::Palette {
            background: STONE_100,
            text: STONE_900,
            primary: STONE_900,
            success: EMERALD,
            warning: Color::from_rgb8(217, 119, 6),
            danger: RED_700,
        },
    )
}

fn square(color: Color, width: f32) -> Border {
    Border {
        color,
        width,
        radius: 0.0.into(),
    }
}

fn card_style(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Color::WHITE.into()),
        border: square(STONE_200, 1.0),
        ..container::Style::default()
    }
}

fn primary_button(_theme: &Theme, status: button::Status) -> button::Style {
    let (background, text_color) = match status {
        button::Status::Active => (STONE_900, Color::WHITE),
        button::Status::Hovered | button::Status::Pressed => (STONE_800, Color::WHITE),
        button::Status::Disabled => (STONE_100, STONE_400),
    };

    button::Style {
        background: Some(background.into()),
        text_color,
        border: square(background, 1.0),
        ..button::Style::default()
    }
}

fn secondary_button(_theme: &Theme, status: button::Status) -> button::Style {
    let (border_color, text_color) = match status {
        button::Status::Disabled => (STONE_100, STONE_400),
        button::Status::Hovered | button::Status::Pressed => (STONE_400, STONE_900),
        button::Status::Active => (STONE_200, STONE_900),
    };

    button::Style {
        background: Some(Color::WHITE.into()),
        text_color,
        border: square(border_color, 1.0),
        ..button::Style::default()
    }
}

/// Borderless icon and text buttons for secondary actions, so the toolbar
/// stays quiet until hovered.
fn ghost_button(_theme: &Theme, status: button::Status) -> button::Style {
    let (background, text_color) = match status {
        button::Status::Hovered | button::Status::Pressed => (STONE_100, STONE_900),
        button::Status::Disabled => (Color::TRANSPARENT, STONE_300),
        button::Status::Active => (Color::TRANSPARENT, STONE_900),
    };

    button::Style {
        background: Some(background.into()),
        text_color,
        border: square(Color::TRANSPARENT, 0.0),
        ..button::Style::default()
    }
}

fn add_page_button(_theme: &Theme, status: button::Status) -> button::Style {
    let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);

    button::Style {
        background: Some((if hovered { Color::WHITE } else { STONE_50 }).into()),
        text_color: STONE_400,
        border: square(if hovered { STONE_400 } else { STONE_200 }, 1.0),
        ..button::Style::default()
    }
}

fn toggle_button_style(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        if selected {
            button::Style {
                background: Some(STONE_900.into()),
                text_color: Color::WHITE,
                border: square(STONE_900, 1.0),
                ..button::Style::default()
            }
        } else {
            ghost_button(theme, status)
        }
    }
}

fn language_segment_style(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let (background, text_color) = if selected {
            (STONE_900, Color::WHITE)
        } else {
            match status {
                button::Status::Hovered | button::Status::Pressed => (STONE_100, STONE_900),
                _ => (Color::WHITE, STONE_400),
            }
        };

        button::Style {
            background: Some(background.into()),
            text_color,
            border: square(Color::TRANSPARENT, 0.0),
            ..button::Style::default()
        }
    }
}

fn input_style(_theme: &Theme, status: text_input::Status) -> text_input::Style {
    let border_color = match status {
        text_input::Status::Focused { .. } => STONE_900,
        text_input::Status::Hovered => STONE_400,
        _ => STONE_200,
    };

    text_input::Style {
        background: Color::WHITE.into(),
        border: square(border_color, 1.0),
        icon: STONE_400,
        placeholder: STONE_400,
        value: STONE_900,
        selection: STONE_200,
    }
}

fn page_frame_style(active: bool, drop_target: bool) -> impl Fn(&Theme) -> container::Style {
    move |_theme| container::Style {
        background: if active || drop_target {
            Some(Color::WHITE.into())
        } else {
            Some(Color::TRANSPARENT.into())
        },
        border: square(
            if drop_target {
                EMERALD
            } else if active {
                STONE_200
            } else {
                Color::TRANSPARENT
            },
            1.0,
        ),
        ..container::Style::default()
    }
}

fn pages_scrollable_style(theme: &Theme, status: scrollable::Status) -> scrollable::Style {
    let mut style = scrollable::default(theme, status);
    style.container = container::Style::default();

    for rail in [&mut style.horizontal_rail, &mut style.vertical_rail] {
        rail.background = None;
        rail.border = square(Color::TRANSPARENT, 0.0);
        rail.scroller.background = STONE_300.into();
        rail.scroller.border = square(Color::TRANSPARENT, 0.0);
    }

    style.gap = None;
    style
}

fn notice_style(kind: NoticeKind) -> impl Fn(&Theme) -> container::Style {
    move |_theme| {
        let (background, border_color) = match kind {
            NoticeKind::Error => (RED_50, RED_200),
            NoticeKind::Success => (EMERALD_50, EMERALD_200),
        };

        container::Style {
            background: Some(background.into()),
            border: square(border_color, 1.0),
            ..container::Style::default()
        }
    }
}

fn tooltip_style(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(STONE_900.into()),
        border: square(STONE_900, 1.0),
        ..container::Style::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn send(app: &mut App, message: Message) {
        let _ = update(app, message);
    }

    fn photo(name: &str) -> CollageImage {
        let mut image = collage::CollageImage {
            path: PathBuf::from(name),
            handle: ImageHandle::from_rgba(1, 1, vec![255, 255, 255, 255]),
            aspect: 1.5,
            x: 0.5,
            y: 0.5,
            width: 0.3,
            height: 0.3,
            order: 0,
        };
        image.fit_into((0.35, 0.35, 0.3, 0.3));
        image
    }

    /// An app with one page holding `count` photos in a masonry layout.
    fn app_with_photos(count: usize) -> App {
        let mut app = App::default();
        for index in 0..count {
            let mut image = photo(&format!("photo-{index}.jpg"));
            image.order = index as u64;
            app.insert_loaded(0, image);
        }
        app
    }

    fn names(page: &Page) -> Vec<String> {
        page.images
            .iter()
            .map(|image| image.path.display().to_string())
            .collect()
    }

    fn centre(image: &CollageImage) -> Point {
        Point::new(image.x, image.y)
    }

    #[test]
    fn photos_loading_out_of_order_keep_their_import_order() {
        let mut app = App::default();
        for order in [2_u64, 0, 1] {
            let mut image = photo(&format!("photo-{order}.jpg"));
            image.order = order;
            app.insert_loaded(0, image);
        }

        assert_eq!(
            names(&app.pages[0]),
            vec!["photo-0.jpg", "photo-1.jpg", "photo-2.jpg"]
        );
    }

    #[test]
    fn adding_photos_never_moves_a_hand_arranged_page() {
        let mut app = app_with_photos(3);
        app.pages[0].auto_layout = false;
        let before: Vec<_> = app.pages[0].images.iter().map(|i| i.bounds()).collect();

        let mut image = photo("late.jpg");
        image.order = 10;
        app.insert_loaded(0, image);

        let after: Vec<_> = app.pages[0].images.iter().map(|i| i.bounds()).collect();
        assert_eq!(&after[..3], &before[..]);
        assert_eq!(app.pages[0].images.len(), 4);
    }

    #[test]
    fn a_plain_click_keeps_the_photo_order() {
        let mut app = app_with_photos(3);
        let pointer = centre(&app.pages[0].images[0]);

        send(
            &mut app,
            Message::DragStart {
                page: 0,
                index: 0,
                pointer,
            },
        );
        send(&mut app, Message::PointerUp);

        assert_eq!(
            names(&app.pages[0]),
            vec!["photo-0.jpg", "photo-1.jpg", "photo-2.jpg"]
        );
        assert_eq!(app.pages[0].selected, Some(0));
        assert!(app.undo_stack.is_empty(), "a click is not an undo step");
    }

    #[test]
    fn dropping_a_photo_on_another_swaps_them() {
        let mut app = app_with_photos(3);
        let first_box = app.pages[0].images[0].bounds();
        let third_box = app.pages[0].images[2].bounds();
        let from = centre(&app.pages[0].images[0]);
        let to = centre(&app.pages[0].images[2]);

        send(
            &mut app,
            Message::DragStart {
                page: 0,
                index: 0,
                pointer: from,
            },
        );
        send(
            &mut app,
            Message::DragOver {
                page: 0,
                pointer: to,
            },
        );
        send(&mut app, Message::PointerUp);

        let page = &app.pages[0];
        assert_eq!(
            names(page),
            vec!["photo-2.jpg", "photo-1.jpg", "photo-0.jpg"]
        );

        // Each photo now sits centred in the other's old box.
        let (left, top, width, height) = third_box;
        assert!((page.images[2].x - (left + width / 2.0)).abs() < 1.0e-4);
        assert!((page.images[2].y - (top + height / 2.0)).abs() < 1.0e-4);
        let (left, top, width, height) = first_box;
        assert!((page.images[0].x - (left + width / 2.0)).abs() < 1.0e-4);
        assert!((page.images[0].y - (top + height / 2.0)).abs() < 1.0e-4);
        assert_eq!(page.selected, Some(2));
        assert!(!page.auto_layout);

        // And the swap is one undo step.
        send(&mut app, Message::Undo);
        assert_eq!(
            names(&app.pages[0]),
            vec!["photo-0.jpg", "photo-1.jpg", "photo-2.jpg"]
        );
        assert!(app.pages[0].auto_layout);
    }

    #[test]
    fn holding_alt_places_the_photo_on_top_instead_of_swapping() {
        let mut app = app_with_photos(2);
        let from = centre(&app.pages[0].images[0]);
        let to = centre(&app.pages[0].images[1]);
        let other_box = app.pages[0].images[1].bounds();

        send(
            &mut app,
            Message::DragStart {
                page: 0,
                index: 0,
                pointer: from,
            },
        );
        send(
            &mut app,
            Message::ModifiersChanged(keyboard::Modifiers::ALT),
        );
        send(
            &mut app,
            Message::DragOver {
                page: 0,
                pointer: to,
            },
        );
        send(&mut app, Message::PointerUp);

        // The dragged photo ends on top of the stack, the other one stays.
        assert_eq!(names(&app.pages[0]), vec!["photo-1.jpg", "photo-0.jpg"]);
        assert_eq!(app.pages[0].images[0].bounds(), other_box);
    }

    #[test]
    fn swapping_across_pages_moves_the_other_photo_back() {
        let mut app = app_with_photos(2);
        send(&mut app, Message::AddPage);
        let mut other = photo("other.jpg");
        other.order = 99;
        let second_id = app.pages[1].id;
        app.insert_loaded(second_id, other);

        let from = centre(&app.pages[0].images[0]);
        let to = centre(&app.pages[1].images[0]);
        send(
            &mut app,
            Message::DragStart {
                page: 0,
                index: 0,
                pointer: from,
            },
        );
        send(
            &mut app,
            Message::DragOver {
                page: 1,
                pointer: to,
            },
        );
        send(&mut app, Message::PointerUp);

        assert_eq!(names(&app.pages[0]), vec!["other.jpg", "photo-1.jpg"]);
        assert_eq!(names(&app.pages[1]), vec!["photo-0.jpg"]);
        assert_eq!(app.active_page, 1);
    }

    #[test]
    fn delete_removes_the_selected_photo_and_undo_restores_it() {
        let mut app = app_with_photos(3);
        app.pages[0].selected = Some(1);

        send(
            &mut app,
            Message::KeyPressed {
                key: Key::Named(Named::Backspace),
                modifiers: keyboard::Modifiers::default(),
                repeat: false,
            },
        );
        assert_eq!(names(&app.pages[0]), vec!["photo-0.jpg", "photo-2.jpg"]);

        send(
            &mut app,
            Message::KeyPressed {
                key: Key::Character("z".into()),
                modifiers: keyboard::Modifiers::COMMAND,
                repeat: false,
            },
        );
        assert_eq!(app.pages[0].images.len(), 3);

        send(
            &mut app,
            Message::KeyPressed {
                key: Key::Character("Z".into()),
                modifiers: keyboard::Modifiers::COMMAND | keyboard::Modifiers::SHIFT,
                repeat: false,
            },
        );
        assert_eq!(app.pages[0].images.len(), 2);
    }

    #[test]
    fn arrow_keys_nudge_and_a_held_key_is_one_undo_step() {
        let mut app = app_with_photos(2);
        app.pages[0].selected = Some(0);
        let start = app.pages[0].images[0].y;

        for repeat in [false, true, true] {
            send(
                &mut app,
                Message::KeyPressed {
                    key: Key::Named(Named::ArrowDown),
                    modifiers: keyboard::Modifiers::default(),
                    repeat,
                },
            );
        }

        assert!((app.pages[0].images[0].y - (start + 3.0 * NUDGE_STEP)).abs() < 1.0e-5);
        assert_eq!(app.undo_stack.len(), 1);
        send(&mut app, Message::Undo);
        assert!((app.pages[0].images[0].y - start).abs() < 1.0e-6);
    }

    #[test]
    fn pages_can_be_reordered() {
        let mut app = app_with_photos(1);
        send(&mut app, Message::AddPage);
        let first = app.pages[0].id;

        send(&mut app, Message::MovePage(0, 1));
        assert_eq!(app.pages[1].id, first);
        assert_eq!(app.active_page, 1);

        // Moving past either end does nothing.
        send(&mut app, Message::MovePage(1, 1));
        send(&mut app, Message::MovePage(0, -1));
        assert_eq!(app.pages[1].id, first);
    }

    #[test]
    fn photos_for_a_deleted_page_still_arrive() {
        let mut app = App::default();
        send(&mut app, Message::AddPage);
        let doomed = app.pages[1].id;
        send(&mut app, Message::DeletePage(1));

        app.insert_loaded(doomed, photo("late.jpg"));
        assert_eq!(app.pages.len(), 1);
        assert_eq!(app.pages[0].images.len(), 1);
    }

    #[test]
    fn the_click_that_arms_clear_all_does_not_disarm_it() {
        let mut app = app_with_photos(2);
        send(&mut app, Message::ClearAllPages);
        send(&mut app, Message::PointerUp);
        assert!(app.confirm_clear_all);
        send(&mut app, Message::ClearAllPages);
        send(&mut app, Message::PointerUp);
        assert!(app.pages[0].images.is_empty());

        // Clearing everything is still one undo away.
        send(&mut app, Message::Undo);
        assert_eq!(app.pages[0].images.len(), 2);
    }

    #[test]
    fn a_burst_of_single_file_drops_is_one_import_split_over_pages() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = App::default();

        for index in 0..14 {
            let path = directory.path().join(format!("photo-{index:02}.png"));
            image::RgbaImage::from_pixel(3, 2, image::Rgba([90, 90, 90, 255]))
                .save(&path)
                .unwrap();
            let _ = app.add_paths(vec![path]);
        }

        assert_eq!(app.pages.len(), 2);
        assert_eq!(app.pending_loads, 14);
        assert_eq!(app.undo_stack.len(), 1, "one import is one undo step");

        // Dropping the same files again while they load adds nothing.
        let _ = app.add_paths(vec![directory.path().join("photo-03.png")]);
        assert_eq!(app.pending_loads, 14);
    }

    #[test]
    fn shortcuts_use_command_and_both_delete_keys() {
        let none = keyboard::Modifiers::default();
        assert!(matches!(
            key_message(&Key::Named(Named::Delete), none),
            Some(Message::RemoveSelected)
        ));
        assert!(matches!(
            key_message(&Key::Named(Named::Backspace), none),
            Some(Message::RemoveSelected)
        ));
        assert!(key_message(&Key::Character("z".into()), none).is_none());
        assert!(matches!(
            key_message(&Key::Character("y".into()), keyboard::Modifiers::COMMAND),
            Some(Message::Redo)
        ));
    }
}
