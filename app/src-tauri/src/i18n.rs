//! The few strings shown by the native side (tray, notifications). The UI has its own catalog.

use hizir_core::domain::Language;

pub struct Strings {
    pub open: &'static str,
    pub pause_all: &'static str,
    pub quit: &'static str,
    pub completed: &'static str,
    pub failed: &'static str,
}

pub const fn strings(language: Language) -> &'static Strings {
    match language {
        Language::Tr => &Strings {
            open: "Hızır'ı aç",
            pause_all: "Tümünü duraklat",
            quit: "Çıkış",
            completed: "İndirme tamamlandı",
            failed: "İndirme başarısız",
        },
        Language::En => &Strings {
            open: "Open Hızır",
            pause_all: "Pause all",
            quit: "Quit",
            completed: "Download complete",
            failed: "Download failed",
        },
    }
}
