//! Translation strings and the persisted language preference.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Language {
    #[default]
    English,
    Swedish,
}

impl Language {
    pub fn code(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::Swedish => "sv",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        match code.trim().to_ascii_lowercase().as_str() {
            "en" | "english" => Some(Self::English),
            "sv" | "svenska" | "swedish" => Some(Self::Swedish),
            _ => None,
        }
    }

    pub fn load() -> Self {
        crate::settings::get(crate::settings::LANGUAGE)
            .as_deref()
            .and_then(Self::from_code)
            .unwrap_or(Self::English)
    }

    pub fn save(self) {
        crate::settings::set(crate::settings::LANGUAGE, self.code());
    }

    pub fn title(self) -> &'static str {
        "Collage Editor"
    }

    pub fn subtitle(self) -> &'static str {
        match self {
            Self::English => "Arrange a shoot on A4 pages and send it to your customer",
            Self::Swedish => "Arrangera fotograferingen på A4-sidor och skicka till kunden",
        }
    }

    pub fn add_photos(self) -> &'static str {
        match self {
            Self::English => "Add photos",
            Self::Swedish => "Lägg till bilder",
        }
    }

    pub fn add_photos_title(self) -> &'static str {
        match self {
            Self::English => "Add photos",
            Self::Swedish => "Lägg till bilder",
        }
    }

    pub fn images_filter(self) -> &'static str {
        match self {
            Self::English => "Images",
            Self::Swedish => "Bilder",
        }
    }

    pub fn snap(self) -> &'static str {
        match self {
            Self::English => "Snap to layout",
            Self::Swedish => "Snäpp till layout",
        }
    }

    pub fn clear_all_pages(self) -> &'static str {
        match self {
            Self::English => "Clear all pages",
            Self::Swedish => "Rensa alla sidor",
        }
    }

    pub fn clear_all_confirm(self) -> &'static str {
        match self {
            Self::English => "This removes every page. Click the broom button again to start over.",
            Self::Swedish => {
                "Detta tar bort alla sidor. Klicka på kvastknappen igen för att börja om."
            }
        }
    }

    pub fn delete_page(self) -> &'static str {
        match self {
            Self::English => "Delete page",
            Self::Swedish => "Ta bort sida",
        }
    }

    pub fn add_page(self) -> &'static str {
        match self {
            Self::English => "Add page",
            Self::Swedish => "Lägg till sida",
        }
    }

    pub fn zoom_in(self) -> &'static str {
        match self {
            Self::English => "Zoom in",
            Self::Swedish => "Zooma in",
        }
    }

    pub fn zoom_out(self) -> &'static str {
        match self {
            Self::English => "Zoom out",
            Self::Swedish => "Zooma ut",
        }
    }

    pub fn zoom_reset(self) -> &'static str {
        match self {
            Self::English => "Reset zoom",
            Self::Swedish => "Återställ zoom",
        }
    }

    pub fn page_label(self, number: usize) -> String {
        match self {
            Self::English => format!("Page {number}"),
            Self::Swedish => format!("Sida {number}"),
        }
    }

    pub fn page_indicator(self, current: usize, total: usize) -> String {
        match self {
            Self::English => format!("Page {current} of {total}"),
            Self::Swedish => format!("Sida {current} av {total}"),
        }
    }

    pub fn empty_page(self) -> &'static str {
        match self {
            Self::English => "Drop photos on this page",
            Self::Swedish => "Släpp bilder på den här sidan",
        }
    }

    pub fn export_image(self) -> &'static str {
        match self {
            Self::English => "Export page",
            Self::Swedish => "Exportera sida",
        }
    }

    pub fn export_html(self) -> &'static str {
        match self {
            Self::English => "Export HTML",
            Self::Swedish => "Exportera HTML",
        }
    }

    pub fn export_all_pages(self) -> &'static str {
        match self {
            Self::English => "Export pages",
            Self::Swedish => "Exportera sidor",
        }
    }

    pub fn export_both(self) -> &'static str {
        match self {
            Self::English => "Export both",
            Self::Swedish => "Exportera båda",
        }
    }

    pub fn export_all_title(self) -> &'static str {
        match self {
            Self::English => "Choose a folder for the page images",
            Self::Swedish => "Välj en mapp för sidbilderna",
        }
    }

    pub fn export_both_title(self) -> &'static str {
        match self {
            Self::English => "Choose where to create the presentation folder",
            Self::Swedish => "Välj var presentationsmappen ska skapas",
        }
    }

    pub fn export_html_title(self) -> &'static str {
        match self {
            Self::English => "Choose a folder for the HTML gallery",
            Self::Swedish => "Välj en mapp för HTML-galleriet",
        }
    }

    pub fn sort_page(self) -> &'static str {
        match self {
            Self::English => "Sort page",
            Self::Swedish => "Sortera sida",
        }
    }

    pub fn close(self) -> &'static str {
        match self {
            Self::English => "Close",
            Self::Swedish => "Stäng",
        }
    }

    pub fn previous(self) -> &'static str {
        match self {
            Self::English => "Previous",
            Self::Swedish => "Föregående",
        }
    }

    pub fn next(self) -> &'static str {
        match self {
            Self::English => "Next",
            Self::Swedish => "Nästa",
        }
    }

    pub fn save_image_title(self) -> &'static str {
        match self {
            Self::English => "Save page image",
            Self::Swedish => "Spara sidan som bild",
        }
    }

    pub fn photo_count(self, count: usize) -> String {
        match self {
            Self::English => format!("{count} photo{}", plural_en(count)),
            Self::Swedish => format!("{count} bild{}", plural_sv(count)),
        }
    }

    pub fn loading(self, count: usize) -> String {
        match self {
            Self::English => format!("Loading {count} photo{}…", plural_en(count)),
            Self::Swedish => format!("Laddar {count} bild{}…", plural_sv(count)),
        }
    }

    pub fn exporting(self) -> &'static str {
        match self {
            Self::English => "Exporting…",
            Self::Swedish => "Exporterar…",
        }
    }

    pub fn exported(self, path: &str) -> String {
        match self {
            Self::English => format!("Saved to {path}"),
            Self::Swedish => format!("Sparat till {path}"),
        }
    }

    pub fn load_failed(self, name: &str, error: &str) -> String {
        match self {
            Self::English => format!("Could not load {name}: {error}"),
            Self::Swedish => format!("Kunde inte läsa {name}: {error}"),
        }
    }

    pub fn load_failed_count(self, count: usize) -> String {
        match self {
            Self::English => format!("Could not load {count} photo{}.", plural_en(count)),
            Self::Swedish => format!("Kunde inte läsa {count} bild{}.", plural_sv(count)),
        }
    }

    pub fn export_failed(self, error: &str) -> String {
        match self {
            Self::English => format!("Export failed: {error}"),
            Self::Swedish => format!("Exporten misslyckades: {error}"),
        }
    }

    pub fn no_images(self) -> &'static str {
        match self {
            Self::English => "Add some photos first.",
            Self::Swedish => "Lägg till några bilder först.",
        }
    }

    pub fn no_page_images(self) -> &'static str {
        match self {
            Self::English => "This page has no photos yet.",
            Self::Swedish => "Den här sidan har inga bilder ännu.",
        }
    }

    pub fn no_supported_images(self) -> &'static str {
        match self {
            Self::English => "No supported image files found.",
            Self::Swedish => "Inga bildfiler som stöds hittades.",
        }
    }

    pub fn already_added(self) -> &'static str {
        match self {
            Self::English => "Those photos are already in the collage.",
            Self::Swedish => "Bilderna finns redan i kollaget.",
        }
    }

    pub fn open_folder(self) -> &'static str {
        match self {
            Self::English => "Open folder",
            Self::Swedish => "Öppna mappen",
        }
    }

    pub fn html_title(self) -> &'static str {
        match self {
            Self::English => "Gallery",
            Self::Swedish => "Galleri",
        }
    }

    pub fn photographed_by(self, name: &str) -> String {
        match self {
            Self::English => format!("Photographs by {name}"),
            Self::Swedish => format!("Foto: {name}"),
        }
    }

    pub fn presentation_folder(self) -> &'static str {
        match self {
            Self::English => "presentation",
            Self::Swedish => "presentation",
        }
    }

    pub fn gallery_label(self) -> &'static str {
        match self {
            Self::English => "Gallery",
            Self::Swedish => "Galleri",
        }
    }

    pub fn gallery_title_placeholder(self) -> &'static str {
        match self {
            Self::English => "Title, e.g. Anna & Erik",
            Self::Swedish => "Titel, t.ex. Anna & Erik",
        }
    }

    pub fn photographer_placeholder(self) -> &'static str {
        match self {
            Self::English => "Photographer or studio",
            Self::Swedish => "Fotograf eller studio",
        }
    }

    pub fn gallery_hint(self) -> &'static str {
        match self {
            Self::English => "Shown at the top of the customer's HTML gallery. The photographer name is remembered.",
            Self::Swedish => "Visas överst i kundens HTML-galleri. Fotografens namn sparas till nästa gång.",
        }
    }

    pub fn undo(self) -> String {
        match self {
            Self::English => format!("Undo ({MOD}Z)"),
            Self::Swedish => format!("Ångra ({MOD}Z)"),
        }
    }

    pub fn redo(self) -> String {
        match self {
            Self::English => format!("Redo ({MOD}{SHIFT}Z)"),
            Self::Swedish => format!("Gör om ({MOD}{SHIFT}Z)"),
        }
    }

    pub fn remove_photo(self) -> String {
        match self {
            Self::English => format!("Remove photo ({DELETE_KEY})"),
            Self::Swedish => format!("Ta bort bild ({DELETE_KEY})"),
        }
    }

    pub fn bring_to_front(self) -> &'static str {
        match self {
            Self::English => "Bring to front",
            Self::Swedish => "Lägg överst",
        }
    }

    pub fn send_to_back(self) -> &'static str {
        match self {
            Self::English => "Send to back",
            Self::Swedish => "Lägg underst",
        }
    }

    pub fn move_page_left(self) -> &'static str {
        match self {
            Self::English => "Move page left",
            Self::Swedish => "Flytta sidan åt vänster",
        }
    }

    pub fn move_page_right(self) -> &'static str {
        match self {
            Self::English => "Move page right",
            Self::Swedish => "Flytta sidan åt höger",
        }
    }

    pub fn swap_hint(self) -> String {
        match self {
            Self::English => format!("Release to swap · {ALT} places on top"),
            Self::Swedish => format!("Släpp för att byta · {ALT} lägger ovanpå"),
        }
    }

    pub fn move_hint(self) -> &'static str {
        match self {
            Self::English => "Drop on a photo to swap places",
            Self::Swedish => "Släpp på en bild för att byta plats",
        }
    }

    pub fn selection_hint(self) -> &'static str {
        match self {
            Self::English => "Arrow keys nudge · Shift for bigger steps",
            Self::Swedish => "Piltangenter flyttar · Shift för större steg",
        }
    }

    pub fn drop_to_add(self, page: usize) -> String {
        match self {
            Self::English => format!("Drop to add the photos to page {page}"),
            Self::Swedish => format!("Släpp för att lägga till bilderna på sida {page}"),
        }
    }

    pub fn empty_workspace_hint(self) -> &'static str {
        match self {
            Self::English => "or click Add photos",
            Self::Swedish => "eller klicka på Lägg till bilder",
        }
    }

    pub fn photo_alt(self, number: usize) -> String {
        match self {
            Self::English => format!("Photo {number}"),
            Self::Swedish => format!("Bild {number}"),
        }
    }

    pub fn dismiss(self) -> &'static str {
        match self {
            Self::English => "Dismiss",
            Self::Swedish => "Stäng",
        }
    }

    pub fn english(self) -> &'static str {
        "English"
    }

    pub fn swedish(self) -> &'static str {
        "Svenska"
    }
}

/// Shortcut labels follow the platform the app runs on; the photographer uses
/// a Mac, where Command, Shift and Option are shown as symbols.
#[cfg(target_os = "macos")]
const MOD: &str = "⌘";
#[cfg(not(target_os = "macos"))]
const MOD: &str = "Ctrl+";
#[cfg(target_os = "macos")]
const SHIFT: &str = "⇧";
#[cfg(not(target_os = "macos"))]
const SHIFT: &str = "Shift+";
#[cfg(target_os = "macos")]
const ALT: &str = "Option";
#[cfg(not(target_os = "macos"))]
const ALT: &str = "Alt";
#[cfg(target_os = "macos")]
const DELETE_KEY: &str = "⌫";
#[cfg(not(target_os = "macos"))]
const DELETE_KEY: &str = "Delete";

fn plural_en(count: usize) -> &'static str {
    if count == 1 {
        ""
    } else {
        "s"
    }
}

fn plural_sv(count: usize) -> &'static str {
    if count == 1 {
        ""
    } else {
        "er"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_language_codes() {
        assert_eq!(Language::from_code("en"), Some(Language::English));
        assert_eq!(Language::from_code("SV"), Some(Language::Swedish));
        assert_eq!(Language::from_code("de"), None);
    }

    #[test]
    fn formats_swedish_plurals() {
        assert_eq!(Language::Swedish.photo_count(1), "1 bild");
        assert_eq!(Language::Swedish.photo_count(3), "3 bilder");
    }
}
