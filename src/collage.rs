//! Collage images, patterns, snapping, and export helpers.

use std::collections::HashSet;
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use iced::widget::image::Handle as ImageHandle;
use iced::Point;
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Rgba, RgbaImage};
use rayon::prelude::*;

use crate::i18n::Language;

pub const CANVAS_W: f32 = 707.0;
pub const CANVAS_H: f32 = 1000.0;
pub const EXPORT_W: u32 = 2480;
pub const EXPORT_H: u32 = 3508;

const PREVIEW_MAX: u32 = 768;
const JPEG_QUALITY: u8 = 92;
/// Page images exported in bulk are meant to be sent to a customer, so they
/// are high-quality JPEGs: a fraction of the size of a 2480 x 3508 PNG with no
/// visible difference for photographs.
const BULK_JPEG_QUALITY: u8 = 95;
/// Long edge of the photos embedded in the HTML gallery.
const WEB_MAX: u32 = 1800;
const WEB_JPEG_QUALITY: u8 = 86;
/// Where a photo added to an already arranged page appears, and how far each
/// following one is offset so they never hide each other completely.
const CASCADE_WIDTH: f32 = 0.3;
const CASCADE_STEP: f32 = 0.035;
const MARGIN_X: f32 = 0.018;
const MARGIN_Y: f32 = 0.018;
const GAP: f32 = 0.006;
const MIN_IMAGE_SIZE: f32 = 0.03;
const MAX_ROW_IMAGES: usize = 4;
/// How close an edge must be to a layout line before it snaps, in page
/// fractions.
const SNAP_DISTANCE: f32 = 0.02;

/// Export work (decoding full-resolution photos) is memory hungry, so it runs
/// on a small dedicated pool instead of one thread per core.
static EXPORT_POOL: LazyLock<rayon::ThreadPool> = LazyLock::new(|| {
    let threads = std::thread::available_parallelism()
        .map(|threads| threads.get())
        .unwrap_or(2)
        .clamp(1, 4);

    rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .thread_name(|index| format!("collage-export-{index}"))
        .build()
        .expect("the export pool must be built")
});

#[derive(Debug, Clone)]
pub struct CollageImage {
    pub path: PathBuf,
    pub handle: ImageHandle,
    pub aspect: f32,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    /// Import order, used to keep photos that finish loading out of order in
    /// their sorted filename order.
    pub order: u64,
}

impl CollageImage {
    pub fn left(&self) -> f32 {
        self.x - self.width / 2.0
    }

    pub fn top(&self) -> f32 {
        self.y - self.height / 2.0
    }

    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.left()
            && x <= self.left() + self.width
            && y >= self.top()
            && y <= self.top() + self.height
    }

    /// The tile's box as `(left, top, width, height)` in page fractions.
    pub fn bounds(&self) -> (f32, f32, f32, f32) {
        (self.left(), self.top(), self.width, self.height)
    }

    /// Scales the photo to fit inside a box without distortion and centres it
    /// there. Used when two photos trade places.
    pub fn fit_into(&mut self, (left, top, width, height): (f32, f32, f32, f32)) {
        let (fit_w, fit_h) = fit_box(self.aspect, width, height);
        self.width = fit_w;
        self.height = fit_h;
        self.x = left + width / 2.0;
        self.y = top + height / 2.0;
    }
}

/// Places a photo added to a page that the photographer has already arranged
/// by hand. Existing photos are left untouched; the new one appears near the
/// centre, offset a little for every photo added in the same batch.
pub fn cascade(image: &mut CollageImage, step: usize) {
    let (width, height) = fit_box(image.aspect, CASCADE_WIDTH, CASCADE_WIDTH * 1.4);
    let offset = (step % 8) as f32 * CASCADE_STEP;
    image.width = width;
    image.height = height;
    let (x, y) = clamp_to_page(image, 0.38 + offset, 0.36 + offset);
    image.x = x;
    image.y = y;
}

/// Moves a photo by a small step, keeping it on the page.
pub fn nudge(image: &mut CollageImage, dx: f32, dy: f32) {
    let (x, y) = clamp_to_page(image, image.x + dx, image.y + dy);
    image.x = x;
    image.y = y;
}

/// The order a person reads the page in: rows from top to bottom, and left to
/// right within a row. Used to number photos in the gallery so the lightbox
/// follows the layout rather than the order photos were last moved in.
pub fn reading_order(images: &[CollageImage]) -> Vec<usize> {
    let mut by_top: Vec<usize> = (0..images.len()).collect();
    by_top.sort_by(|&a, &b| images[a].top().total_cmp(&images[b].top()));

    let mut order = Vec::with_capacity(images.len());
    let mut row: Vec<usize> = Vec::new();
    let mut row_line = f32::NEG_INFINITY;

    for index in by_top {
        let image = &images[index];

        // A photo starts a new row once its top passes the middle of the
        // shortest photo in the current row.
        if !row.is_empty() && image.top() > row_line {
            row.sort_by(|&a, &b| images[a].left().total_cmp(&images[b].left()));
            order.append(&mut row);
            row_line = f32::NEG_INFINITY;
        }

        let line = image.top() + image.height / 2.0;
        row_line = if row.is_empty() {
            line
        } else {
            row_line.min(line)
        };
        row.push(index);
    }

    row.sort_by(|&a, &b| images[a].left().total_cmp(&images[b].left()));
    order.append(&mut row);
    order
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl Corner {
    pub const ALL: [Self; 4] = [
        Self::TopLeft,
        Self::TopRight,
        Self::BottomLeft,
        Self::BottomRight,
    ];

    /// The direction from the fixed (opposite) corner towards this one.
    pub fn direction(self) -> (f32, f32) {
        match self {
            Self::TopLeft => (-1.0, -1.0),
            Self::TopRight => (1.0, -1.0),
            Self::BottomLeft => (-1.0, 1.0),
            Self::BottomRight => (1.0, 1.0),
        }
    }

    /// The corner that stays put while the opposite handle is dragged.
    pub fn fixed_corner(self, center: Point, width: f32, height: f32) -> Point {
        let (dx, dy) = self.direction();

        Point::new(center.x - dx * width / 2.0, center.y - dy * height / 2.0)
    }
}

/// Scales an image proportionally from a dragged corner, keeping the opposite
/// corner fixed and the image inside the page.
pub fn resize_from_corner(
    corner: Corner,
    pointer: Point,
    fixed: Point,
    start_width: f32,
    start_height: f32,
) -> (f32, f32, f32, f32) {
    let start_width = start_width.max(f32::EPSILON);
    let start_height = start_height.max(f32::EPSILON);
    let (dx, dy) = corner.direction();

    let scale_x = (pointer.x - fixed.x).abs() / start_width;
    let scale_y = (pointer.y - fixed.y).abs() / start_height;

    // Follow whichever axis the pointer moved furthest away from its starting
    // size. This makes both horizontal and diagonal drags feel natural.
    let scale = if (scale_x - 1.0).abs() > (scale_y - 1.0).abs() {
        scale_x
    } else {
        scale_y
    };

    let available_x = if dx > 0.0 { 1.0 - fixed.x } else { fixed.x };
    let available_y = if dy > 0.0 { 1.0 - fixed.y } else { fixed.y };
    let min_scale = (MIN_IMAGE_SIZE / start_width).max(MIN_IMAGE_SIZE / start_height);
    let max_scale = (available_x / start_width)
        .min(available_y / start_height)
        .max(min_scale);

    let scale = scale.clamp(min_scale, max_scale);
    let width = start_width * scale;
    let height = start_height * scale;
    let center = Point::new(fixed.x + dx * width / 2.0, fixed.y + dy * height / 2.0);

    (center.x, center.y, width, height)
}

#[derive(Debug, Default)]
pub struct CollectedImages {
    pub paths: Vec<PathBuf>,
    pub skipped: usize,
}

/// Expands files and folders into a sorted, de-duplicated list of images.
pub fn collect_images(paths: &[PathBuf]) -> CollectedImages {
    let mut collected = CollectedImages::default();
    let mut seen = HashSet::new();

    for path in paths {
        visit(path, 0, &mut collected, &mut seen);
    }

    collected
        .paths
        .sort_by_key(|path| path.file_name().map(|name| name.to_ascii_lowercase()));

    collected
}

fn visit(path: &Path, depth: usize, collected: &mut CollectedImages, seen: &mut HashSet<String>) {
    if depth > 16 {
        collected.skipped += 1;
        return;
    }

    if path.is_dir() {
        match fs::read_dir(path) {
            Ok(entries) => {
                for entry in entries.flatten() {
                    visit(&entry.path(), depth + 1, collected, seen);
                }
            }
            Err(_) => collected.skipped += 1,
        }
        return;
    }

    if !path.is_file() {
        collected.skipped += 1;
        return;
    }

    if ImageFormat::from_path(path).is_err() {
        collected.skipped += 1;
        return;
    }

    let key = path.to_string_lossy().to_lowercase();
    if seen.insert(key) {
        collected.paths.push(path.to_path_buf());
    } else {
        collected.skipped += 1;
    }
}

pub fn load_preview(path: &Path) -> Result<CollageImage, String> {
    let image = load_oriented(path)?;
    let preview = image.thumbnail(PREVIEW_MAX, PREVIEW_MAX);
    let (width, height) = (preview.width().max(1), preview.height().max(1));
    let rgba = preview.to_rgba8();
    let handle = ImageHandle::from_rgba(width, height, rgba.into_raw());
    let aspect = width as f32 / height as f32;

    let width = 0.3;
    let height = width * CANVAS_W / (aspect * CANVAS_H);

    Ok(CollageImage {
        path: path.to_path_buf(),
        handle,
        aspect,
        x: 0.5,
        y: 0.5,
        width,
        height,
        order: 0,
    })
}

fn load_oriented(path: &Path) -> Result<DynamicImage, String> {
    let reader = ImageReader::open(path)
        .map_err(|error| error.to_string())?
        .with_guessed_format()
        .map_err(|error| error.to_string())?;

    let mut decoder = reader.into_decoder().map_err(|error| error.to_string())?;
    let orientation = decoder
        .orientation()
        .unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut image = DynamicImage::from_decoder(decoder).map_err(|error| error.to_string())?;
    image.apply_orientation(orientation);
    Ok(image)
}

fn fit_box(aspect: f32, max_width: f32, max_height: f32) -> (f32, f32) {
    let max_width = max_width.max(0.01);
    let max_height = max_height.max(0.01);
    let mut width = max_width;
    let mut height = width * (CANVAS_W / CANVAS_H) / aspect.max(f32::EPSILON);

    if height > max_height {
        height = max_height;
        width = height * aspect * (CANVAS_H / CANVAS_W);
    }

    (width.max(0.01), height.max(0.01))
}

/// Picks the row breaks that make a justified gallery fill the page. Images
/// keep their own aspect ratio and each row is scaled to exactly fit the page
/// width, producing the tight portfolio masonry look.
fn best_rows(aspects: &[f32], usable_w: f32, usable_h: f32) -> Vec<(usize, usize)> {
    let count = aspects.len();

    if count <= 16 {
        let mut best_score = f32::INFINITY;
        let mut best_rows = Vec::new();

        for mask in 0..(1usize << (count - 1)) {
            let mut rows = Vec::new();
            let mut start = 0;

            for index in 0..count {
                let is_break = index == count - 1 || (mask & (1 << index)) != 0;
                if is_break {
                    rows.push((start, index + 1));
                    start = index + 1;
                }
            }

            if rows.iter().any(|(start, end)| end - start > MAX_ROW_IMAGES) {
                continue;
            }

            if count >= 3 && rows.iter().any(|(start, end)| end - start == 1) {
                continue;
            }

            // Each candidate is judged at the width that makes it fit the
            // page height, so a layout that would overflow is narrowed
            // instead of rejected. The best layout covers the most paper.
            let width = fitted_width(&rows, aspects, usable_w, usable_h);
            let (total_height, heights) = rows_height(&rows, aspects, width);
            let covered = width * total_height.min(usable_h) / usable_w;

            let mean_height = heights.iter().sum::<f32>() / heights.len().max(1) as f32;
            let variance = heights
                .iter()
                .map(|height| (height - mean_height).powi(2))
                .sum::<f32>()
                / heights.len().max(1) as f32;
            let mean_count = rows
                .iter()
                .map(|(start, end)| (end - start) as f32)
                .sum::<f32>()
                / rows.len().max(1) as f32;
            let count_variance = rows
                .iter()
                .map(|(start, end)| {
                    let difference = (end - start) as f32 - mean_count;
                    difference.powi(2)
                })
                .sum::<f32>()
                / rows.len().max(1) as f32;

            let score = (usable_h - covered)
                + (total_height - usable_h).max(0.0) * 1000.0
                + variance * 8.0
                + count_variance * 0.1
                + rows.len() as f32 * 1.0e-4;

            if score < best_score {
                best_score = score;
                best_rows = rows;
            }
        }

        return best_rows;
    }

    // A conservative fallback for very large pages: use rows of four.
    let mut rows = Vec::new();
    let mut start = 0;

    while start < count {
        let end = (start + 4).min(count);
        rows.push((start, end));
        start = end;
    }

    rows
}

/// The widest layout width (at most `usable_w`) at which the rows fit in
/// `usable_h`. A row's height grows linearly with its width, so the total
/// height is linear in the width and can be solved directly.
fn fitted_width(rows: &[(usize, usize)], aspects: &[f32], usable_w: f32, usable_h: f32) -> f32 {
    let (full, _) = rows_height(rows, aspects, usable_w);

    if full <= usable_h {
        return usable_w;
    }

    let half_w = usable_w / 2.0;
    let (half, _) = rows_height(rows, aspects, half_w);
    let slope = (full - half) / (usable_w - half_w);

    if slope <= f32::EPSILON {
        return usable_w;
    }

    (half_w + (usable_h - half) / slope).clamp(usable_w * 0.2, usable_w)
}

fn rows_height(rows: &[(usize, usize)], aspects: &[f32], usable_w: f32) -> (f32, Vec<f32>) {
    let ratio = CANVAS_H / CANVAS_W;
    let mut heights = Vec::with_capacity(rows.len());
    let mut total = 0.0;

    for (index, (start, end)) in rows.iter().enumerate() {
        let len = end - start;
        let gap = GAP * (len.saturating_sub(1)) as f32;
        let sum: f32 = aspects[*start..*end].iter().sum();
        let height = (usable_w - gap).max(0.0) / (ratio * sum.max(f32::EPSILON));
        heights.push(height);
        total += height + if index > 0 { GAP } else { 0.0 };
    }

    (total, heights)
}

/// Arranges images in a justified masonry collage: mixed row heights, tight
/// gaps, and every row filling the width of the A4 page.
pub fn apply_masonry(images: &mut [CollageImage]) {
    let count = images.len();

    if count == 0 {
        return;
    }

    let usable_w = 1.0 - 2.0 * MARGIN_X;
    let usable_h = 1.0 - 2.0 * MARGIN_Y;
    let ratio = CANVAS_H / CANVAS_W;

    if count == 1 {
        let (width, height) = fit_box(images[0].aspect, usable_w, usable_h);
        images[0].x = 0.5;
        images[0].y = 0.5;
        images[0].width = width;
        images[0].height = height;
        return;
    }

    let aspects: Vec<f32> = images.iter().map(|image| image.aspect).collect();
    let rows = best_rows(&aspects, usable_w, usable_h);
    let width = fitted_width(&rows, &aspects, usable_w, usable_h);
    let (total_height, heights) = rows_height(&rows, &aspects, width);
    let mut y = MARGIN_Y + (usable_h - total_height).max(0.0) / 2.0;
    let left = MARGIN_X + (usable_w - width) / 2.0;

    for ((start, end), height) in rows.iter().zip(heights.iter()) {
        let mut x = left;

        for index in *start..*end {
            let width = height * ratio * aspects[index];
            let image = &mut images[index];
            image.width = width;
            image.height = *height;
            image.x = x + width / 2.0;
            image.y = y + height / 2.0;
            x += width + GAP;
        }

        y += height + GAP;
    }
}

pub fn hit_test(images: &[CollageImage], x: f32, y: f32) -> Option<usize> {
    images.iter().rposition(|image| image.contains(x, y))
}

/// Move an image freely, only clamping it so it stays fully inside the page.
/// With snapping disabled this gives complete, unmodified pointer movement.
pub fn clamp_to_page(image: &CollageImage, x: f32, y: f32) -> (f32, f32) {
    let half_w = image.width / 2.0;
    let half_h = image.height / 2.0;

    (
        x.clamp(half_w, (1.0 - half_w).max(half_w)),
        y.clamp(half_h, (1.0 - half_h).max(half_h)),
    )
}

/// Snap an image's edges to the masonry rhythm of the other images: page
/// margins, neighbouring tile edges, and the masonry gap. This keeps dragged
/// photos aligned with the automatic layout instead of a separate grid that
/// the masonry does not follow.
pub fn snap_to_layout(
    image: &CollageImage,
    x: f32,
    y: f32,
    images: &[CollageImage],
    exclude: usize,
) -> (f32, f32) {
    let width = image.width;
    let height = image.height;
    let left = x - width / 2.0;
    let top = y - height / 2.0;
    let max_left = (1.0 - width).max(0.0);
    let max_top = (1.0 - height).max(0.0);

    let mut left_targets = vec![MARGIN_X, 1.0 - MARGIN_X - width, 0.5 - width / 2.0];
    let mut top_targets = vec![MARGIN_Y, 1.0 - MARGIN_Y - height, 0.5 - height / 2.0];

    for (index, other) in images.iter().enumerate() {
        if index == exclude {
            continue;
        }

        let other_left = other.left();
        let other_right = other.left() + other.width;
        let other_top = other.top();
        let other_bottom = other.top() + other.height;

        left_targets.extend([
            other_left,
            other_right - width,
            other_right + GAP,
            other_left - GAP - width,
            other.x - width / 2.0,
        ]);
        top_targets.extend([
            other_top,
            other_bottom - height,
            other_bottom + GAP,
            other_top - GAP - height,
            other.y - height / 2.0,
        ]);
    }

    let left = nearest_snap(left, &left_targets, max_left).unwrap_or(left);
    let top = nearest_snap(top, &top_targets, max_top).unwrap_or(top);

    (left + width / 2.0, top + height / 2.0)
}

fn nearest_snap(value: f32, targets: &[f32], max: f32) -> Option<f32> {
    targets
        .iter()
        .copied()
        .filter(|target| target.is_finite() && *target >= 0.0 && *target <= max)
        .filter(|target| (value - target).abs() <= SNAP_DISTANCE)
        .min_by(|a, b| (value - a).abs().total_cmp(&(value - b).abs()))
}

/// Position an image while it is being dragged.
///
/// Snapping aligns edges with the current masonry layout, but the image is
/// deliberately not clamped to the page here: it must be able to follow the
/// pointer across a page boundary so dragging between pages feels continuous.
pub fn drag_position(
    image: &CollageImage,
    x: f32,
    y: f32,
    snap: bool,
    images: &[CollageImage],
    exclude: usize,
) -> (f32, f32) {
    if snap {
        snap_to_layout(image, x, y, images, exclude)
    } else {
        (x, y)
    }
}

/// Settle a dropped image back onto its page.
pub fn settle_on_page(
    image: &CollageImage,
    x: f32,
    y: f32,
    snap: bool,
    images: &[CollageImage],
    exclude: usize,
) -> (f32, f32) {
    let (x, y) = if snap {
        snap_to_layout(image, x, y, images, exclude)
    } else {
        (x, y)
    };

    clamp_to_page(image, x, y)
}

/// Text shown in the customer's gallery header.
#[derive(Debug, Clone, Default)]
pub struct GalleryInfo {
    /// For example the couple's names or the name of the shoot.
    pub title: String,
    /// The photographer's or studio's name.
    pub photographer: String,
}

impl GalleryInfo {
    fn title(&self) -> Option<&str> {
        Some(self.title.trim()).filter(|title| !title.is_empty())
    }

    fn photographer(&self) -> Option<&str> {
        Some(self.photographer.trim()).filter(|name| !name.is_empty())
    }
}

fn render_page(images: &[CollageImage]) -> Result<RgbaImage, String> {
    let mut canvas = RgbaImage::from_pixel(EXPORT_W, EXPORT_H, Rgba([255, 255, 255, 255]));

    for image in images {
        let source = load_oriented(&image.path)?.to_rgba8();
        let target_w = (image.width * EXPORT_W as f32).round().max(1.0) as u32;
        let target_h = (image.height * EXPORT_H as f32).round().max(1.0) as u32;
        let (fit_w, fit_h) = fit_box(image.aspect, target_w as f32, target_h as f32);
        let fit_w = (fit_w.round().max(1.0) as u32).min(target_w);
        let fit_h = (fit_h.round().max(1.0) as u32).min(target_h);
        let resized = image::imageops::resize(&source, fit_w, fit_h, FilterType::Lanczos3);

        let left = (image.left() * EXPORT_W as f32).round() as i64 + (target_w - fit_w) as i64 / 2;
        let top = (image.top() * EXPORT_H as f32).round() as i64 + (target_h - fit_h) as i64 / 2;

        image::imageops::overlay(&mut canvas, &resized, left, top);
    }

    Ok(canvas)
}

fn save_page(canvas: RgbaImage, path: &Path, jpeg_quality: u8) -> Result<(), String> {
    let format = ImageFormat::from_path(path).unwrap_or(ImageFormat::Png);

    if format == ImageFormat::Jpeg {
        let rgb = DynamicImage::ImageRgba8(canvas).to_rgb8();
        let file = fs::File::create(path).map_err(|error| error.to_string())?;
        let mut writer = std::io::BufWriter::new(file);
        JpegEncoder::new_with_quality(&mut writer, jpeg_quality)
            .encode_image(&rgb)
            .map_err(|error| error.to_string())
    } else {
        DynamicImage::ImageRgba8(canvas)
            .save_with_format(path, format)
            .map_err(|error| error.to_string())
    }
}

pub fn export_image(images: &[CollageImage], path: &Path) -> Result<(), String> {
    let canvas = EXPORT_POOL.install(|| render_page(images))?;
    save_page(canvas, path, JPEG_QUALITY)
}

pub fn export_all_pages(pages: &[Vec<CollageImage>], directory: &Path) -> Result<PathBuf, String> {
    export_pages_into(pages, directory)?;
    Ok(directory.to_path_buf())
}

pub fn export_presentation(
    pages: &[Vec<CollageImage>],
    directory: &Path,
    language: Language,
    info: &GalleryInfo,
) -> Result<PathBuf, String> {
    let name = info
        .title()
        .map(sanitize_file_name)
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| language.presentation_folder().to_owned());
    let folder = unique_directory(directory, &name);
    fs::create_dir_all(&folder).map_err(|error| error.to_string())?;

    export_pages_into(pages, &folder)?;
    export_html(pages, &folder.join("index.html"), language, info)?;

    Ok(folder)
}

/// Picks `name`, or `name (2)`, `name (3)`, … so an earlier delivery is never
/// overwritten.
fn unique_directory(parent: &Path, name: &str) -> PathBuf {
    let first = parent.join(name);
    if !first.exists() {
        return first;
    }

    (2..)
        .map(|number| parent.join(format!("{name} ({number})")))
        .find(|candidate| !candidate.exists())
        .unwrap_or(first)
}

/// Makes a gallery title safe to use as a folder name on every platform.
pub fn sanitize_file_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => ' ',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();

    cleaned
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim_matches('.')
        .chars()
        .take(80)
        .collect()
}

fn export_pages_into(pages: &[Vec<CollageImage>], directory: &Path) -> Result<(), String> {
    let pages: Vec<&Vec<CollageImage>> = pages.iter().filter(|images| !images.is_empty()).collect();

    EXPORT_POOL.install(|| {
        pages
            .par_iter()
            .enumerate()
            .try_for_each(|(index, images)| {
                let path = directory.join(format!("collage-page-{:02}.jpg", index + 1));
                save_page(render_page(images)?, &path, BULK_JPEG_QUALITY)
            })
    })
}

pub fn export_html(
    pages: &[Vec<CollageImage>],
    path: &Path,
    language: Language,
    info: &GalleryInfo,
) -> Result<(), String> {
    // Photos are numbered in reading order, page by page, and emitted in that
    // order so the lightbox follows the layout. Their z-index keeps the
    // stacking the photographer arranged.
    let ordered: Vec<(usize, usize)> = pages
        .iter()
        .enumerate()
        .filter(|(_, images)| !images.is_empty())
        .flat_map(|(page, images)| {
            reading_order(images)
                .into_iter()
                .map(move |index| (page, index))
        })
        .collect();

    let encoded: Vec<(&'static str, String)> = EXPORT_POOL.install(|| {
        ordered
            .par_iter()
            .map(|&(page, index)| {
                let source = load_oriented(&pages[page][index].path)?.thumbnail(WEB_MAX, WEB_MAX);
                let (mime, bytes) = encode_for_web(&source)?;
                Ok((mime, base64_encode(&bytes)))
            })
            .collect::<Result<_, String>>()
    })?;

    let mut pages_markup = String::new();
    let mut current_page = None;

    for (photo_number, (&(page, index), (mime, data))) in
        ordered.iter().zip(encoded.iter()).enumerate()
    {
        if current_page != Some(page) {
            if current_page.is_some() {
                pages_markup.push_str("</div></section>\n");
            }
            pages_markup.push_str(r#"<section class="page"><div class="collage">"#);
            current_page = Some(page);
        }

        let image = &pages[page][index];
        let left = image.left() * 100.0;
        let top = image.top() * 100.0;
        let width = image.width * 100.0;
        let height = image.height * 100.0;
        let alt = escape_html(&language.photo_alt(photo_number + 1));

        pages_markup.push_str(&format!(
            r#"<div class="tile" style="left:{left:.4}%;top:{top:.4}%;width:{width:.4}%;height:{height:.4}%;z-index:{index};"><img src="data:{mime};base64,{data}" alt="{alt}" decoding="async" /></div>"#,
        ));
    }

    if current_page.is_some() {
        pages_markup.push_str("</div></section>\n");
    }

    let title = info
        .title()
        .map(escape_html)
        .unwrap_or_else(|| escape_html(language.html_title()));
    let document_title = match info.photographer() {
        Some(name) => format!("{title} · {}", escape_html(name)),
        None => title.clone(),
    };
    let byline = info
        .photographer()
        .map(|name| {
            format!(
                r#"<p class="byline">{}</p>"#,
                escape_html(&language.photographed_by(name))
            )
        })
        .unwrap_or_default();
    let footer = info
        .photographer()
        .map(|name| {
            format!(
                r#"<footer class="site-footer">{}</footer>"#,
                escape_html(name)
            )
        })
        .unwrap_or_default();

    let html = HTML_TEMPLATE
        .replace("__LANG__", language.code())
        .replace("__DOCUMENT_TITLE__", &document_title)
        .replace("__TITLE__", &title)
        .replace("__BYLINE__", &byline)
        .replace("__FOOTER__", &footer)
        .replace(
            "__COUNT__",
            &escape_html(&language.photo_count(ordered.len())),
        )
        .replace("__CLOSE__", &escape_html(language.close()))
        .replace("__PREVIOUS__", &escape_html(language.previous()))
        .replace("__NEXT__", &escape_html(language.next()))
        .replace("__PAGES__", &pages_markup);

    fs::write(path, html).map_err(|error| error.to_string())
}

/// Escapes text for HTML content and attribute values.
pub fn escape_html(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());

    for c in text.chars() {
        match c {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#39;"),
            c => escaped.push(c),
        }
    }

    escaped
}

const HTML_TEMPLATE: &str = r##"<!doctype html>
<html lang="__LANG__">
<head>
<meta charset="utf-8" />
<meta name="viewport" content="width=device-width, initial-scale=1" />
<title>__DOCUMENT_TITLE__</title>
<style>
  * { box-sizing: border-box; }
  html, body { margin: 0; min-height: 100%; }
  body {
    min-height: 100vh;
    background: #f5f4f1;
    color: #292524;
    font-family: system-ui, -apple-system, "Segoe UI", sans-serif;
    -webkit-font-smoothing: antialiased;
    text-rendering: optimizeLegibility;
  }
  .site-header {
    position: sticky;
    top: 0;
    z-index: 60;
    background: #fff;
    border-bottom: 1px solid #f5f5f4;
  }
  .site-header-inner {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 24px;
    width: 100%;
    max-width: 1400px;
    margin: 0 auto;
    padding: 22px 28px;
  }
  .brand {
    margin: 0;
    font-size: 13px;
    font-weight: 700;
    letter-spacing: 0.3em;
    text-transform: uppercase;
    overflow-wrap: anywhere;
  }
  .byline {
    margin: 6px 0 0;
    font-size: 9px;
    font-weight: 700;
    letter-spacing: 0.25em;
    text-transform: uppercase;
    color: #a8a29e;
  }
  .site-footer {
    padding: 0 28px 40px;
    text-align: center;
    font-size: 9px;
    font-weight: 700;
    letter-spacing: 0.3em;
    text-transform: uppercase;
    color: #a8a29e;
  }
  .site-nav {
    display: flex;
    align-items: center;
    gap: 24px;
    font-size: 10px;
    letter-spacing: 0.2em;
    text-transform: uppercase;
    color: #78716c;
  }
  .site-nav .count { color: #292524; font-weight: 500; }
  .pages {
    display: flex;
    align-items: flex-start;
    gap: 26px;
    overflow-x: auto;
    padding: 32px 28px 46px;
    scroll-snap-type: x proximity;
    scrollbar-width: thin;
    scrollbar-color: #d6d3d1 transparent;
  }
  .page {
    flex: 0 0 auto;
    width: min(78vw, 620px);
    scroll-snap-align: start;
  }
  .collage {
    position: relative;
    width: 100%;
    aspect-ratio: 210 / 297;
    overflow: hidden;
    background: #fff;
    box-shadow: 0 1px 2px rgba(28, 25, 23, 0.04), 0 18px 50px rgba(28, 25, 23, 0.08);
  }
  .tile {
    position: absolute;
    overflow: hidden;
    background: #fff;
  }
  .tile img {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: contain;
    object-position: center;
    cursor: pointer;
    user-select: none;
    -webkit-user-drag: none;
    transition: transform 0.55s cubic-bezier(0.33, 1, 0.68, 1), filter 0.55s ease;
  }
  .tile::after {
    content: "";
    position: absolute;
    inset: 0;
    background: rgba(0, 0, 0, 0.035);
    opacity: 0;
    transition: opacity 0.4s ease;
    pointer-events: none;
  }
  .tile:hover img { transform: scale(1.02); }
  .tile:hover::after { opacity: 1; }
  .tile:focus-within img { transform: scale(1.02); }
  .tile img:focus-visible {
    outline: 2px solid #292524;
    outline-offset: -2px;
  }
  @media (max-width: 760px) {
    .site-header-inner { padding: 18px; }
    .brand { font-size: 11px; letter-spacing: 0.2em; }
    .site-nav { font-size: 9px; }
    .pages { padding: 22px 18px 34px; gap: 18px; }
    .page { width: 86vw; }
  }
  .lightbox {
    position: fixed;
    inset: 0;
    z-index: 100;
    display: none;
    align-items: center;
    justify-content: center;
    background: rgba(12, 10, 9, 0.95);
    backdrop-filter: blur(12px);
    -webkit-backdrop-filter: blur(12px);
    overscroll-behavior: contain;
  }
  .lightbox.open { display: flex; }
  .lb-image {
    max-width: min(92vw, 1600px);
    max-height: 82vh;
    object-fit: contain;
    border-radius: 2px;
    box-shadow: 0 34px 110px rgba(0, 0, 0, 0.7);
    user-select: none;
    -webkit-user-drag: none;
  }
  .lb-close,
  .lb-prev,
  .lb-next {
    position: absolute;
    z-index: 110;
    border: 0;
    background: none;
    color: rgba(255, 255, 255, 0.45);
    cursor: pointer;
    transition: color 0.2s ease, transform 0.2s ease;
  }
  .lb-close {
    top: 14px;
    right: 20px;
    padding: 8px;
    font-size: 34px;
    line-height: 1;
  }
  .lb-prev,
  .lb-next {
    top: 50%;
    padding: 18px;
    font-size: 58px;
    line-height: 1;
    transform: translateY(-50%);
  }
  .lb-prev { left: 14px; }
  .lb-next { right: 14px; }
  .lb-close:hover,
  .lb-prev:hover,
  .lb-next:hover { color: #fff; }
  .lb-close:focus,
  .lb-prev:focus,
  .lb-next:focus { outline: none; }
  .lb-close:focus-visible,
  .lb-prev:focus-visible,
  .lb-next:focus-visible { outline: 1px solid rgba(255, 255, 255, 0.35); outline-offset: 2px; }
  .lb-prev:hover { transform: translateY(-50%) translateX(-2px); }
  .lb-next:hover { transform: translateY(-50%) translateX(2px); }
  .lb-caption {
    position: absolute;
    bottom: 50px;
    left: 50%;
    margin: 0;
    transform: translateX(-50%);
    font-size: 11px;
    letter-spacing: 0.14em;
    text-transform: uppercase;
    color: rgba(255, 255, 255, 0.62);
    pointer-events: none;
    text-align: center;
  }
  .lb-counter {
    position: absolute;
    bottom: 24px;
    left: 50%;
    margin: 0;
    transform: translateX(-50%);
    font-size: 11px;
    letter-spacing: 0.2em;
    color: rgba(255, 255, 255, 0.4);
  }
</style>
</head>
<body>
<header class="site-header">
  <div class="site-header-inner">
    <div>
      <h1 class="brand">__TITLE__</h1>
      __BYLINE__
    </div>
    <nav class="site-nav" aria-label="__TITLE__">
      <span class="count">__COUNT__</span>
    </nav>
  </div>
</header>
<main class="pages">
__PAGES__
</main>
__FOOTER__
<div class="lightbox" id="lightbox" role="dialog" aria-modal="true" aria-hidden="true">
  <button class="lb-close" type="button" aria-label="__CLOSE__">×</button>
  <button class="lb-prev" type="button" aria-label="__PREVIOUS__">‹</button>
  <img class="lb-image" alt="" draggable="false" />
  <button class="lb-next" type="button" aria-label="__NEXT__">›</button>
  <p class="lb-caption"></p>
  <p class="lb-counter"></p>
</div>
<script>
(() => {
  const items = Array.from(document.querySelectorAll('.collage img'));
  const lightbox = document.getElementById('lightbox');
  const preview = lightbox.querySelector('.lb-image');
  const caption = lightbox.querySelector('.lb-caption');
  const counter = lightbox.querySelector('.lb-counter');
  let current = 0;
  let touchStartX = null;

  const show = (index) => {
    current = (index + items.length) % items.length;
    const source = items[current];
    preview.src = source.src;
    preview.alt = source.alt;
    caption.textContent = source.alt;
    counter.textContent = (current + 1) + ' / ' + items.length;
  };

  const open = (index) => {
    show(index);
    lightbox.classList.add('open');
    lightbox.setAttribute('aria-hidden', 'false');
    document.body.style.overflow = 'hidden';
    lightbox.querySelector('.lb-close').focus();
  };

  const close = () => {
    lightbox.classList.remove('open');
    lightbox.setAttribute('aria-hidden', 'true');
    document.body.style.overflow = '';
  };

  items.forEach((item, index) => {
    item.tabIndex = 0;
    item.addEventListener('click', () => open(index));
    item.addEventListener('keydown', (event) => {
      if (event.key === 'Enter' || event.key === ' ') {
        event.preventDefault();
        open(index);
      }
    });
  });

  lightbox.addEventListener('click', (event) => {
    if (event.target === lightbox) close();
  });
  lightbox.querySelector('.lb-close').addEventListener('click', close);
  lightbox.querySelector('.lb-prev').addEventListener('click', (event) => {
    event.stopPropagation();
    show(current - 1);
  });
  lightbox.querySelector('.lb-next').addEventListener('click', (event) => {
    event.stopPropagation();
    show(current + 1);
  });

  window.addEventListener('keydown', (event) => {
    if (!lightbox.classList.contains('open')) return;
    if (event.key === 'Escape') close();
    if (event.key === 'ArrowLeft') show(current - 1);
    if (event.key === 'ArrowRight') show(current + 1);
  });

  lightbox.addEventListener('touchstart', (event) => {
    touchStartX = event.touches[0].clientX;
  }, { passive: true });

  lightbox.addEventListener('touchend', (event) => {
    if (touchStartX === null) return;
    const delta = event.changedTouches[0].clientX - touchStartX;
    if (Math.abs(delta) > 50) {
      if (delta < 0) show(current + 1);
      else show(current - 1);
    }
    touchStartX = null;
  });

  const hashMatch = window.location.hash.match(/photo=(\d+)/);
  if (hashMatch) {
    const index = Math.max(0, Number(hashMatch[1]) - 1);
    if (index < items.length) open(index);
  }
})();
</script>
</body>
</html>
"##;

fn encode_for_web(image: &DynamicImage) -> Result<(&'static str, Vec<u8>), String> {
    if image.color().has_alpha() {
        let mut bytes = Vec::new();
        image
            .write_to(&mut Cursor::new(&mut bytes), ImageFormat::Png)
            .map_err(|error| error.to_string())?;
        Ok(("image/png", bytes))
    } else {
        let rgb = image.to_rgb8();
        let mut bytes = Vec::new();
        {
            let mut encoder = JpegEncoder::new_with_quality(&mut bytes, WEB_JPEG_QUALITY);
            encoder
                .encode_image(&rgb)
                .map_err(|error| error.to_string())?;
        }
        Ok(("image/jpeg", bytes))
    }
}

fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

    let mut output = String::with_capacity(bytes.len().div_ceil(3) * 4);

    for chunk in bytes.chunks(3) {
        let a = chunk[0];
        let b = chunk.get(1).copied().unwrap_or(0);
        let c = chunk.get(2).copied().unwrap_or(0);

        output.push(TABLE[(a >> 2) as usize] as char);
        output.push(TABLE[(((a & 0b11) << 4) | (b >> 4)) as usize] as char);

        if chunk.len() > 1 {
            output.push(TABLE[(((b & 0b1111) << 2) | (c >> 6)) as usize] as char);
        } else {
            output.push('=');
        }

        if chunk.len() > 2 {
            output.push(TABLE[(c & 0b111111) as usize] as char);
        } else {
            output.push('=');
        }
    }

    output
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::GenericImageView;

    fn fake_image(aspect: f32) -> CollageImage {
        CollageImage {
            path: PathBuf::from("test.png"),
            handle: ImageHandle::from_rgba(1, 1, vec![255, 255, 255, 255]),
            aspect,
            x: 0.5,
            y: 0.5,
            width: 0.3,
            height: 0.3 * CANVAS_W / (aspect * CANVAS_H),
            order: 0,
        }
    }

    #[test]
    fn masonry_places_every_image_without_overlap() {
        for count in 1..=12 {
            let mut images: Vec<_> = (0..count)
                .map(|index| fake_image(if index % 2 == 0 { 1.5 } else { 0.75 }))
                .collect();
            apply_masonry(&mut images);
            assert_eq!(images.len(), count);

            for image in &images {
                assert!(image.width > 0.0 && image.height > 0.0);
                assert!(image.left() >= -1.0e-4);
                assert!(image.top() >= -1.0e-4);
                assert!(image.left() + image.width <= 1.0 + 1.0e-4);
                assert!(image.top() + image.height <= 1.0 + 1.0e-4);
            }

            for i in 0..count {
                for j in i + 1..count {
                    let a = &images[i];
                    let b = &images[j];
                    let overlap_x = (a.width + b.width) / 2.0 - (a.x - b.x).abs();
                    let overlap_y = (a.height + b.height) / 2.0 - (a.y - b.y).abs();
                    assert!(
                        overlap_x <= 1.0e-3 || overlap_y <= 1.0e-3,
                        "tiles {i} and {j} overlap for {count} images"
                    );
                }
            }
        }
    }

    #[test]
    fn masonry_fills_the_page_instead_of_leaving_empty_bands() {
        for (count, aspect) in [(10, 1.5), (6, 1.5), (8, 0.67), (5, 1.0), (24, 1.5)] {
            let mut images: Vec<_> = (0..count).map(|_| fake_image(aspect)).collect();
            apply_masonry(&mut images);

            let top = images.iter().map(|i| i.top()).fold(f32::INFINITY, f32::min);
            let bottom = images
                .iter()
                .map(|i| i.top() + i.height)
                .fold(f32::NEG_INFINITY, f32::max);
            let covered: f32 = images.iter().map(|i| i.width * i.height).sum();

            assert!(top >= MARGIN_Y - 1.0e-4 && bottom <= 1.0 - MARGIN_Y + 1.0e-4);
            // Square photos on an A4 sheet can never cover as much paper as
            // landscapes; everything else should use most of the page.
            let minimum = if aspect == 1.0 { 0.5 } else { 0.6 };
            assert!(
                covered > minimum,
                "{count} photos of aspect {aspect} cover only {covered:.2} of the page"
            );
        }
    }

    #[test]
    fn base64_matches_known_values() {
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_encode(b"foo"), "Zm9v");
    }

    #[test]
    fn free_movement_is_only_clamped_to_the_page() {
        let image = fake_image(1.0);

        let (x, y) = clamp_to_page(&image, 0.42, 0.37);
        assert!((x - 0.42).abs() < f32::EPSILON);
        assert!((y - 0.37).abs() < f32::EPSILON);

        // Even near the page centre and edges nothing else pulls the image.
        let (x, y) = clamp_to_page(&image, 0.501, 0.499);
        assert!((x - 0.501).abs() < f32::EPSILON);
        assert!((y - 0.499).abs() < f32::EPSILON);

        let (x, y) = clamp_to_page(&image, 0.99, 0.99);
        assert!(x <= 1.0 - image.width / 2.0 + f32::EPSILON);
        assert!(y <= 1.0 - image.height / 2.0 + f32::EPSILON);
    }

    #[test]
    fn snapping_aligns_with_the_masonry_layout() {
        let mut images: Vec<_> = (0..2).map(|_| fake_image(1.0)).collect();
        apply_masonry(&mut images);

        let width = images[0].width;
        let height = images[0].height;
        let target_left = images[1].left();
        let target_top = images[1].top();

        // Start slightly off a neighbouring tile's corner; snapping should
        // align both edges with the masonry layout.
        let (x, y) = snap_to_layout(
            &images[0],
            target_left + width / 2.0 + 0.012,
            target_top + height / 2.0 - 0.012,
            &images,
            0,
        );

        assert!((x - width / 2.0 - target_left).abs() < 1.0e-4);
        assert!((y - height / 2.0 - target_top).abs() < 1.0e-4);
    }

    #[test]
    fn snapping_leaves_far_positions_alone() {
        let image = fake_image(1.0);
        let (x, y) = snap_to_layout(&image, 0.31, 0.67, &[], 0);

        assert!((x - 0.31).abs() < f32::EPSILON);
        assert!((y - 0.67).abs() < f32::EPSILON);
    }

    #[test]
    fn dragging_follows_the_pointer_off_the_page_and_settles_back() {
        let image = fake_image(1.0);

        // While dragging, positions outside the page are preserved so the
        // photo can cross into a neighbouring page without being pulled back.
        let (x, y) = drag_position(&image, 1.35, 0.5, false, &[], 0);
        assert!((x - 1.35).abs() < f32::EPSILON);
        assert!((y - 0.5).abs() < f32::EPSILON);

        // Dropping clamps it back inside the page.
        let (x, y) = settle_on_page(&image, 1.35, 0.5, false, &[], 0);
        assert!(x <= 1.0 - image.width / 2.0 + f32::EPSILON);
        assert!(y >= image.height / 2.0 - f32::EPSILON);
    }

    #[test]
    fn resizing_from_a_corner_keeps_aspect_and_stays_on_page() {
        let fixed = Point::new(0.2, 0.3);
        let (x, y, width, height) =
            resize_from_corner(Corner::BottomRight, Point::new(0.6, 0.8), fixed, 0.2, 0.3);

        assert!((width / height - 0.2 / 0.3).abs() < 1.0e-4);
        assert!((x - width / 2.0 - fixed.x).abs() < 1.0e-4);
        assert!((y - height / 2.0 - fixed.y).abs() < 1.0e-4);
        assert!(x + width / 2.0 <= 1.0 + 1.0e-4);
        assert!(y + height / 2.0 <= 1.0 + 1.0e-4);
        assert!(width >= MIN_IMAGE_SIZE - 1.0e-4);
        assert!(height >= MIN_IMAGE_SIZE - 1.0e-4);
    }

    #[test]
    fn exports_a_high_resolution_image() {
        let directory = tempfile::tempdir().unwrap();
        let source = RgbaImage::from_pixel(64, 48, Rgba([200, 40, 60, 255]));
        let source_path = directory.path().join("source.png");
        source.save(&source_path).unwrap();

        let mut images = vec![image_from_path(&source_path, 4.0 / 3.0)];
        apply_masonry(&mut images);

        let png_path = directory.path().join("collage.png");
        export_image(&images, &png_path).unwrap();
        let exported = image::open(&png_path).unwrap();
        assert_eq!(exported.dimensions(), (EXPORT_W, EXPORT_H));

        let jpeg_path = directory.path().join("collage.jpg");
        export_image(&images, &jpeg_path).unwrap();
        let exported = image::open(&jpeg_path).unwrap();
        assert_eq!(exported.dimensions(), (EXPORT_W, EXPORT_H));
    }

    #[test]
    fn exports_all_pages_and_a_presentation_folder() {
        let directory = tempfile::tempdir().unwrap();
        let source = RgbaImage::from_pixel(64, 48, Rgba([60, 120, 200, 255]));
        let source_path = directory.path().join("source.png");
        source.save(&source_path).unwrap();

        let mut images = vec![image_from_path(&source_path, 4.0 / 3.0)];
        apply_masonry(&mut images);
        let pages = vec![images];

        let all_dir = directory.path().join("all-pages");
        fs::create_dir_all(&all_dir).unwrap();
        export_all_pages(&pages, &all_dir).unwrap();
        let page = all_dir.join("collage-page-01.jpg");
        assert_eq!(
            image::open(&page).unwrap().dimensions(),
            (EXPORT_W, EXPORT_H)
        );

        let presentation_dir = directory.path().join("export");
        let info = GalleryInfo::default();
        let folder =
            export_presentation(&pages, &presentation_dir, Language::English, &info).unwrap();
        assert_eq!(
            folder.file_name().and_then(|name| name.to_str()),
            Some("presentation")
        );
        assert!(folder.join("collage-page-01.jpg").exists());
        assert!(folder.join("index.html").exists());

        // A second delivery never overwrites the first, and a gallery title
        // names the folder.
        let again =
            export_presentation(&pages, &presentation_dir, Language::English, &info).unwrap();
        assert_eq!(
            again.file_name().and_then(|name| name.to_str()),
            Some("presentation (2)")
        );

        let titled = GalleryInfo {
            title: "Anna & Erik: 2026/06".into(),
            photographer: String::new(),
        };
        let folder =
            export_presentation(&pages, &presentation_dir, Language::English, &titled).unwrap();
        assert_eq!(
            folder.file_name().and_then(|name| name.to_str()),
            Some("Anna & Erik 2026 06")
        );
    }

    #[test]
    fn exports_a_self_contained_html_file() {
        let directory = tempfile::tempdir().unwrap();
        let source = RgbaImage::from_pixel(64, 48, Rgba([40, 180, 120, 255]));
        let source_path = directory.path().join("source.png");
        source.save(&source_path).unwrap();

        let mut images = vec![image_from_path(&source_path, 4.0 / 3.0)];
        apply_masonry(&mut images);
        let pages = vec![images];

        let html_path = directory.path().join("collage.html");
        export_html(
            &pages,
            &html_path,
            Language::English,
            &GalleryInfo::default(),
        )
        .unwrap();

        let html = fs::read_to_string(&html_path).unwrap();
        assert!(html.contains(r#"<html lang="en">"#));
        assert!(html.contains("<title>Gallery</title>"));
        assert!(html.contains("data:image/"));
        assert!(html.contains(r#"alt="Photo 1""#));
        assert!(html.contains(r#"class="tile""#));
        assert!(html.contains(r#"<h1 class="brand">Gallery</h1>"#));
        assert!(!html.contains("class=\"byline\""));
        assert!(!html.contains("__"));
        assert!(html.contains("transform: scale(1.02)"));
        assert!(html.contains(r#"<div class="collage">"#));
        assert!(html.contains(r#"class="lightbox""#));
        assert!(html.contains("touchstart"));
    }

    #[test]
    fn html_gallery_shows_an_escaped_title_and_photographer() {
        let directory = tempfile::tempdir().unwrap();
        let source = RgbaImage::from_pixel(64, 48, Rgba([40, 180, 120, 255]));
        let source_path = directory.path().join("source.png");
        source.save(&source_path).unwrap();

        let mut images = vec![image_from_path(&source_path, 4.0 / 3.0)];
        apply_masonry(&mut images);

        let info = GalleryInfo {
            title: "Anna & Erik <3".into(),
            photographer: "Studio \"Ljus\"".into(),
        };
        let html_path = directory.path().join("index.html");
        export_html(&[images], &html_path, Language::Swedish, &info).unwrap();

        let html = fs::read_to_string(&html_path).unwrap();
        assert!(html.contains(r#"<html lang="sv">"#));
        assert!(html.contains("<title>Anna &amp; Erik &lt;3 · Studio &quot;Ljus&quot;</title>"));
        assert!(html.contains(r#"<h1 class="brand">Anna &amp; Erik &lt;3</h1>"#));
        assert!(html.contains("Foto: Studio &quot;Ljus&quot;"));
        assert!(html.contains(r#"<footer class="site-footer">"#));
        assert!(html.contains(r#"alt="Bild 1""#));
    }

    #[test]
    fn gallery_numbering_follows_the_layout_not_the_stacking_order() {
        let mut images: Vec<_> = (0..4).map(|_| fake_image(1.0)).collect();
        apply_masonry(&mut images);
        let expected = reading_order(&images);
        assert_eq!(expected, vec![0, 1, 2, 3]);

        // Moving a photo brings it to the top of the stack (the end of the
        // list) but must not change its place in the reading order.
        let moved = images.remove(0);
        images.push(moved);
        assert_eq!(reading_order(&images), vec![3, 0, 1, 2]);
    }

    #[test]
    fn swapping_fits_each_photo_into_the_others_box() {
        let mut wide = fake_image(1.5);
        let mut tall = fake_image(0.66);
        wide.fit_into((0.1, 0.1, 0.5, 0.2));
        tall.fit_into((0.6, 0.4, 0.3, 0.5));

        let wide_box = wide.bounds();
        let tall_box = tall.bounds();
        wide.fit_into(tall_box);
        tall.fit_into(wide_box);

        for (image, (left, top, width, height)) in [(&wide, tall_box), (&tall, wide_box)] {
            // Centred in the box, inside it, and with its own aspect ratio.
            assert!((image.x - (left + width / 2.0)).abs() < 1.0e-4);
            assert!((image.y - (top + height / 2.0)).abs() < 1.0e-4);
            assert!(image.width <= width + 1.0e-4 && image.height <= height + 1.0e-4);
            let aspect = image.width * CANVAS_W / (image.height * CANVAS_H);
            assert!((aspect - image.aspect).abs() < 1.0e-3);
        }
    }

    #[test]
    fn cascaded_photos_stay_on_the_page_and_do_not_stack_exactly() {
        let mut first = fake_image(1.5);
        let mut second = fake_image(1.5);
        cascade(&mut first, 0);
        cascade(&mut second, 1);

        for image in [&first, &second] {
            assert!(image.left() >= 0.0 && image.top() >= 0.0);
            assert!(image.left() + image.width <= 1.0 && image.top() + image.height <= 1.0);
        }
        assert!((first.x - second.x).abs() > 0.01);
    }

    #[test]
    fn nudging_stays_on_the_page() {
        let mut image = fake_image(1.0);
        nudge(&mut image, 0.01, 0.0);
        assert!((image.x - 0.51).abs() < 1.0e-5);
        nudge(&mut image, 5.0, -5.0);
        assert!(image.left() + image.width <= 1.0 + 1.0e-5);
        assert!(image.top() >= -1.0e-5);
    }

    #[test]
    fn escapes_html_and_sanitizes_folder_names() {
        assert_eq!(escape_html(r#"a&b<c>"d'"#), "a&amp;b&lt;c&gt;&quot;d&#39;");
        assert_eq!(
            sanitize_file_name("  Anna / Erik: *Bröllop*  "),
            "Anna Erik Bröllop"
        );
        assert_eq!(sanitize_file_name("..."), "");
    }

    fn image_from_path(path: &Path, aspect: f32) -> CollageImage {
        CollageImage {
            path: path.to_path_buf(),
            handle: ImageHandle::from_rgba(1, 1, vec![255, 255, 255, 255]),
            aspect,
            x: 0.5,
            y: 0.5,
            width: 0.3,
            height: 0.3 * CANVAS_W / (aspect * CANVAS_H),
            order: 0,
        }
    }
}
