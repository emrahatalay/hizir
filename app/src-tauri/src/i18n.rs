//! The few strings shown by the native side (tray, notifications). The UI has its own catalog.

use hizir_core::domain::Language;

pub struct Strings {
    pub open: &'static str,
    pub pause_all: &'static str,
    pub quit: &'static str,
    pub completed: &'static str,
    pub failed: &'static str,
    pub merge_failed: &'static str,
    pub scan_warning: &'static str,
    pub scan_failed: &'static str,
    pub update_available: &'static str,
}

pub const fn strings(language: Language) -> &'static Strings {
    match language {
        Language::Tr => &Strings {
            open: "Hızır'ı aç",
            pause_all: "Tümünü duraklat",
            quit: "Çıkış",
            completed: "İndirme tamamlandı",
            failed: "İndirme başarısız",
            merge_failed: "Video ve ses birleştirilemedi; parçalar klasörde duruyor",
            scan_warning: "Virüs taraması bu dosyada sorun bildirdi",
            scan_failed: "Virüs tarayıcı çalıştırılamadı",
            update_available: "Yeni sürüm var; Hızır boştayken kendiliğinden kurulur",
        },
        Language::En => &Strings {
            open: "Open Hızır",
            pause_all: "Pause all",
            quit: "Quit",
            completed: "Download complete",
            failed: "Download failed",
            merge_failed: "Could not combine video and audio; the parts are in the folder",
            scan_warning: "The virus scan reported a problem with this file",
            scan_failed: "Could not run the virus scanner",
            update_available: "A new version is available; it installs on its own when Hızır is idle",
        },
    }
}
