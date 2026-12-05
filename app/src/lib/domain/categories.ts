// File type categories of the sidebar. Mirrors `Category::from_file_name` in hizir-core
// (which picks the subfolder); custom rules from the settings are checked first.
import type { MessageKey } from "../i18n/index.svelte";

export type BuiltInCategory =
  "compressed" | "documents" | "music" | "programs" | "video" | "images" | "other";

export const BUILT_IN: { id: BuiltInCategory; label: MessageKey; extensions: string[] }[] = [
  {
    id: "compressed",
    label: "category.compressed",
    extensions: ["zip", "rar", "7z", "gz", "tgz", "bz2", "xz", "tar", "zst"],
  },
  {
    id: "documents",
    label: "category.documents",
    extensions: ["pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "txt", "epub", "odt"],
  },
  {
    id: "music",
    label: "category.music",
    extensions: ["mp3", "flac", "wav", "aac", "ogg", "m4a", "opus"],
  },
  {
    id: "programs",
    label: "category.programs",
    extensions: ["exe", "msi", "dmg", "pkg", "deb", "rpm", "appimage", "apk"],
  },
  {
    id: "video",
    label: "category.video",
    extensions: ["mp4", "mkv", "avi", "mov", "webm", "wmv", "m4v"],
  },
  {
    id: "images",
    label: "category.images",
    extensions: ["jpg", "jpeg", "png", "gif", "webp", "svg", "heic"],
  },
  { id: "other", label: "category.other", extensions: [] },
];

/** Lower-case extension without the dot, or "" when there is none. */
export function extensionOf(name: string): string {
  const dot = name.lastIndexOf(".");
  return dot > 0 ? name.slice(dot + 1).toLowerCase() : "";
}

export function builtInCategory(name: string): BuiltInCategory {
  const extension = extensionOf(name);
  return BUILT_IN.find((category) => category.extensions.includes(extension))?.id ?? "other";
}
