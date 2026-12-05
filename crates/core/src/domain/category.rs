use super::Language;

/// Category by file type; used as the subfolder name inside the download folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    Compressed,
    Documents,
    Music,
    Programs,
    Video,
    Images,
    Other,
}

impl Category {
    pub fn from_file_name(name: &str) -> Self {
        let extension = name
            .rsplit_once('.')
            .map(|(_, ext)| ext.to_ascii_lowercase());
        match extension.as_deref() {
            Some("zip" | "rar" | "7z" | "gz" | "tgz" | "bz2" | "xz" | "tar" | "zst") => {
                Self::Compressed
            }
            Some(
                "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "txt" | "epub" | "odt",
            ) => Self::Documents,
            Some("mp3" | "flac" | "wav" | "aac" | "ogg" | "m4a" | "opus") => Self::Music,
            Some("exe" | "msi" | "dmg" | "pkg" | "deb" | "rpm" | "appimage" | "apk") => {
                Self::Programs
            }
            Some("mp4" | "mkv" | "avi" | "mov" | "webm" | "wmv" | "m4v") => Self::Video,
            Some("jpg" | "jpeg" | "png" | "gif" | "webp" | "svg" | "heic") => Self::Images,
            _ => Self::Other,
        }
    }

    /// Folder names are user-visible, so they follow the UI language.
    pub const fn folder_name(self, language: Language) -> &'static str {
        match (language, self) {
            (Language::En, Self::Compressed) => "Compressed",
            (Language::En, Self::Documents) => "Documents",
            (Language::En, Self::Music) => "Music",
            (Language::En, Self::Programs) => "Programs",
            (Language::En, Self::Video) => "Video",
            (Language::En, Self::Images) => "Images",
            (Language::En, Self::Other) => "Other",
            (Language::Tr, Self::Compressed) => "Arşivler",
            (Language::Tr, Self::Documents) => "Belgeler",
            (Language::Tr, Self::Music) => "Müzik",
            (Language::Tr, Self::Programs) => "Programlar",
            (Language::Tr, Self::Video) => "Videolar",
            (Language::Tr, Self::Images) => "Resimler",
            (Language::Tr, Self::Other) => "Diğer",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Category;

    #[test]
    fn detects_by_extension_case_insensitively() {
        assert_eq!(Category::from_file_name("Setup.EXE"), Category::Programs);
        assert_eq!(Category::from_file_name("a.tar.gz"), Category::Compressed);
        assert_eq!(Category::from_file_name("README"), Category::Other);
    }
}
