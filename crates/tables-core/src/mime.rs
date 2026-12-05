//! Media types by file extension, for uploads and for serving files.

use std::path::Path;

/// The media type for a file, judged by its extension alone.
pub fn guess_mime_type(path: &Path) -> &'static str {
    let extension = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match extension.as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "json" | "webmanifest" => "application/json",
        "xml" => "application/xml",
        "txt" => "text/plain; charset=utf-8",
        "md" => "text/markdown; charset=utf-8",
        "pdf" => "application/pdf",
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "svg" => "image/svg+xml",
        "ico" => "image/x-icon",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "ogg" => "audio/ogg",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "doc" => "application/msword",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xls" => "application/vnd.ms-excel",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "zip" => "application/zip",
        _ => "application/octet-stream",
    }
}

/// Whether the media type is an image a browser can show.
pub fn is_image(mime: &str) -> bool {
    mime.starts_with("image/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_extensions() {
        assert_eq!(guess_mime_type(Path::new("a.pdf")), "application/pdf");
        assert_eq!(guess_mime_type(Path::new("a.jpg")), "image/jpeg");
        assert_eq!(guess_mime_type(Path::new("a.jpeg")), "image/jpeg");
        assert_eq!(guess_mime_type(Path::new("a.svg")), "image/svg+xml");
        assert_eq!(guess_mime_type(Path::new("a.mp4")), "video/mp4");
        assert_eq!(guess_mime_type(Path::new("a.woff2")), "font/woff2");
    }

    #[test]
    fn case_spaces_and_unicode() {
        assert_eq!(
            guess_mime_type(Path::new("/x/My File.PDF")),
            "application/pdf"
        );
        assert_eq!(guess_mime_type(Path::new("/x/文件.PNG")), "image/png");
    }

    #[test]
    fn unknown_or_missing_extension() {
        assert_eq!(
            guess_mime_type(Path::new("a.xyz")),
            "application/octet-stream"
        );
        assert_eq!(
            guess_mime_type(Path::new("README")),
            "application/octet-stream"
        );
    }

    #[test]
    fn images() {
        assert!(is_image(guess_mime_type(Path::new("a.webp"))));
        assert!(!is_image(guess_mime_type(Path::new("a.pdf"))));
    }
}
