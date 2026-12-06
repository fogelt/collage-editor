# Collage Editor

Turn a photoshoot into polished A4 collage pages, then export them as
high-resolution images or a customer-ready web gallery.

## Install

Download the installer for your platform from the
[Releases](https://github.com/fogelt/collage-editor/releases) page:

- **Windows** — `collage-editor_..._x64-setup.exe`
- **macOS** — `.dmg` (Intel and Apple Silicon)
- **Linux** — `.deb` or `.AppImage`

Run the installer, then open **Collage Editor**.

### macOS first launch

If macOS shows a security warning the first time you open the app:

1. Open the `.dmg` and drag **Collage Editor** into **Applications**.
2. In **Applications**, Control-click (or right-click) **Collage Editor** and
   choose **Open**.
3. Click **Open** in the dialog.

If macOS still blocks it, open **System Settings → Privacy & Security**, scroll
down, and click **Open Anyway** next to Collage Editor. You only need to do this
once.

## Quick start

1. Click **Add photos**, or drag photos or a folder onto the window.
2. The photos are arranged automatically, about ten per A4 page.
3. Drag a photo onto another photo to swap them, or drag it to an empty spot.
   Drag a selected photo's corners to resize it.
4. Type the gallery title (for example the couple's names) and your name or
   studio in the bottom bar.
5. Click **Export both** to get a folder with the page images and a
   ready-to-send HTML gallery.

Every change can be undone with **⌘Z** (Ctrl+Z on Windows and Linux).

## Pages

The workspace is a horizontal strip of A4 pages. A normal wheel or two-finger
scroll pans the workspace, and ⌘/Ctrl + wheel zooms. Click a page
to make it active.

- **Add page** appends a new page to the right.
- The arrows in a page header move the page left or right.
- **Sort page** rebuilds that page's automatic masonry layout.
- **Export page** saves just that page as a JPEG or PNG.
- The trash icon in a page header deletes the page.
- The toolbar **broom** clears every page after a confirmation click.

Importing onto an empty page spreads the photos across new pages, about ten
per page. Importing onto a page that already has photos adds
them to that page: a page that still has its automatic layout re-flows, while
a page you have arranged by hand keeps every photo where it is and the new
photos appear near the centre, ready to be placed.

The automatic layout keeps every photo uncropped, in its own aspect ratio, and
uses as much of the page as it can.

## Arrange photos

You have full manual control; the helpers are there to save time.

- **Swap:** drop a photo on another photo (it lights up green) and the two
  trade places, each fitted into the other's spot. This works across pages too.
- **Place freely:** hold **Option** (Alt on Windows and Linux) while dropping
  to put the photo exactly where you release it, even on top of another.
- **Resize:** select a photo, then drag a corner handle.
- **Nudge:** the arrow keys move the selected photo a little; hold Shift for
  bigger steps.
- **Stacking:** **Bring to front** and **Send to back** in the toolbar change
  which overlapping photo is on top.
- **Remove:** select a photo and press **⌫** (Delete), or use the toolbar
  trash icon.
- **Snap:** the **magnet** snaps edges to page margins, neighbouring photos
  and the gaps between them. Turn it off for completely free movement.
- A plain click only selects a photo; it never changes the layout.

## Export

The bottom bar holds the gallery details and the export buttons.

| Button | What it does |
| --- | --- |
| **Export pages** | Writes one high-resolution JPEG (A4 at 300 dpi) per page into a folder you choose. |
| **Export HTML** | Writes a self-contained `index.html` gallery into a folder you choose. |
| **Export both** | Creates a folder named after the gallery title (or `presentation`) with every page image plus `index.html`. An earlier delivery is never overwritten: a new folder such as `Anna & Erik (2)` is created instead. |

Export dialogs start in the folder where your photos are. After an export, the
folder button opens the result.

### The HTML gallery

The exported gallery is designed to be sent to a customer:

- A clean, light editorial layout with the gallery title and "Photographs by
  …" at the top, and your name at the bottom. Your name is remembered between
  sessions; the title is set per delivery.
- Photos are numbered in reading order, page by page.
- Click a photo to open a full-screen lightbox.
- Navigate with the arrow buttons, arrow keys, or a swipe on touch screens.
- Press `Escape` or click the background to close the lightbox.
- Open `index.html#photo=5` to link straight to a specific photo.

## Keyboard shortcuts

| macOS | Windows / Linux | Action |
| --- | --- | --- |
| ⌘Z | Ctrl+Z | Undo |
| ⇧⌘Z | Ctrl+Shift+Z or Ctrl+Y | Redo |
| ⌫ or Delete | Delete or Backspace | Remove the selected photo |
| Arrow keys | Arrow keys | Nudge the selected photo (Shift: bigger steps) |
| Esc | Esc | Clear the selection |
| Option while dropping | Alt while dropping | Place on top instead of swapping |
| ⌘+ / ⌘− / ⌘0 | Ctrl++ / Ctrl+− / Ctrl+0 | Zoom in / out / reset |
| ⌘ + wheel | Ctrl + wheel or pinch | Zoom |

## Language

Use the flag buttons to switch the whole interface between English and
Svenska. Your choice is remembered the next time you open the app.
