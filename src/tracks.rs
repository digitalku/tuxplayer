//! Label track audio/subtitle dan pencarian subtitle eksternal otomatis.

use std::path::{Path, PathBuf};

/// Ekstensi subtitle yang bisa dibaca GStreamer (`subparse`).
pub const SUBTITLE_EXTENSIONS: &[&str] = &["srt", "ass", "ssa", "vtt", "sub"];

/// Label menu untuk tiap track, misalnya "Indonesian" atau
/// "English — Director's Commentary". Label kembar diberi nomor track.
pub fn track_labels(tracks: &[Option<gst::TagList>]) -> Vec<String> {
    let labels: Vec<String> = tracks
        .iter()
        .enumerate()
        .map(|(i, tags)| describe(tags.as_ref()).unwrap_or_else(|| format!("Track {}", i + 1)))
        .collect();
    disambiguate(labels)
}

fn describe(tags: Option<&gst::TagList>) -> Option<String> {
    let tags = tags?;
    let language = tags
        .get::<gst::tags::LanguageCode>()
        .and_then(|code| language_name(code.get()).map(str::to_owned))
        .or_else(|| {
            tags.get::<gst::tags::LanguageName>()
                .map(|name| name.get().to_owned())
        });
    let title = tags
        .get::<gst::tags::Title>()
        .map(|t| t.get().trim().to_owned())
        .filter(|t| !t.is_empty());

    match (language, title) {
        // Judul track sering cuma nama bahasa lagi ("English"): jangan dobel.
        (Some(lang), Some(title)) if title.eq_ignore_ascii_case(&lang) => Some(lang),
        (Some(lang), Some(title)) => Some(format!("{lang} — {title}")),
        (lang, title) => lang.or(title),
    }
}

/// Indeks track subtitle eksternal (dari `suburi`). `playbin` tidak
/// menaruhnya di urutan tertentu (sering justru pertama), tapi hanya track
/// dari dalam berkas video yang punya tag `container-format`.
pub fn external_track_index(tracks: &[Option<gst::TagList>]) -> Option<usize> {
    tracks.iter().position(|tags| {
        tags.as_ref()
            .is_none_or(|t| t.get::<gst::tags::ContainerFormat>().is_none())
    })
}

/// "English", "English" → "English (1)", "English (2)".
fn disambiguate(labels: Vec<String>) -> Vec<String> {
    labels
        .iter()
        .enumerate()
        .map(|(i, label)| {
            let duplicated = labels.iter().filter(|l| *l == label).count() > 1;
            if duplicated {
                format!("{label} ({})", i + 1)
            } else {
                label.clone()
            }
        })
        .collect()
}

/// Nama bahasa (dalam bahasa Inggris) dari kode ISO 639-1/639-2.
/// `None` untuk kode yang tidak dikenal atau "und" (tidak ditentukan).
pub fn language_name(code: &str) -> Option<&'static str> {
    let name = match code.trim().to_ascii_lowercase().as_str() {
        "id" | "in" | "ind" => "Indonesian",
        "en" | "eng" => "English",
        "ms" | "msa" | "may" => "Malay",
        "jv" | "jav" => "Javanese",
        "su" | "sun" => "Sundanese",
        "ja" | "jpn" => "Japanese",
        "ko" | "kor" => "Korean",
        "zh" | "zho" | "chi" => "Mandarin",
        "ar" | "ara" => "Arabic",
        "hi" | "hin" => "Hindi",
        "th" | "tha" => "Thai",
        "vi" | "vie" => "Vietnamese",
        "tl" | "tgl" | "fil" => "Filipino",
        "es" | "spa" => "Spanish",
        "pt" | "por" => "Portuguese",
        "fr" | "fra" | "fre" => "French",
        "de" | "deu" | "ger" => "German",
        "it" | "ita" => "Italian",
        "nl" | "nld" | "dut" => "Dutch",
        "ru" | "rus" => "Russian",
        "tr" | "tur" => "Turkish",
        _ => return None,
    };
    Some(name)
}

/// Cari subtitle di folder yang sama dengan nama berkas video, mis.
/// `film.mkv` → `film.srt`, `film.id.srt`, `film.en.srt`.
/// Urutan prioritas: tanpa kode bahasa, Indonesia, Inggris, lainnya.
pub fn find_subtitle(video: &Path) -> Option<PathBuf> {
    let stem = video.file_stem()?.to_str()?;
    let dir = video.parent()?;

    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let name = path.file_name()?.to_str()?;
            let rank = subtitle_rank(stem, name)?;
            Some((rank, name.to_owned(), path))
        })
        .min_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)))
        .map(|(_, _, path)| path)
}

/// Peringkat berkas `name` sebagai subtitle untuk video bernama `stem`
/// (makin kecil makin diutamakan), atau `None` kalau bukan subtitlenya.
fn subtitle_rank(stem: &str, name: &str) -> Option<u8> {
    let (base, extension) = name.rsplit_once('.')?;
    if !SUBTITLE_EXTENSIONS.contains(&extension.to_ascii_lowercase().as_str()) {
        return None;
    }
    if base == stem {
        return Some(0);
    }
    // "film.id" → kode "id". "film2" tidak cocok karena harus ada titik.
    let tag = base.strip_prefix(stem)?.strip_prefix('.')?;
    Some(match language_name(tag) {
        Some("Indonesian") => 1,
        Some("English") => 2,
        _ => 3,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranks_subtitles_for_video() {
        assert_eq!(subtitle_rank("film", "film.srt"), Some(0));
        assert_eq!(subtitle_rank("film", "film.ASS"), Some(0));
        assert_eq!(subtitle_rank("film", "film.id.srt"), Some(1));
        assert_eq!(subtitle_rank("film", "film.ind.vtt"), Some(1));
        assert_eq!(subtitle_rank("film", "film.en.srt"), Some(2));
        assert_eq!(subtitle_rank("film", "film.ja.srt"), Some(3));
        assert_eq!(subtitle_rank("film", "film2.srt"), None);
        assert_eq!(subtitle_rank("film", "film.mkv"), None);
        assert_eq!(subtitle_rank("film", "lain.srt"), None);
    }

    #[test]
    fn finds_best_subtitle_in_folder() {
        let dir = std::env::temp_dir().join(format!("tuxplayer-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["film.mkv", "film.en.srt", "film.id.srt", "film2.srt"] {
            std::fs::write(dir.join(name), "").unwrap();
        }
        let found = find_subtitle(&dir.join("film.mkv"));
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(found.unwrap().file_name().unwrap(), "film.id.srt");
    }

    #[test]
    fn finds_external_track() {
        gst::init().unwrap();
        let mut embedded = gst::TagList::new();
        embedded
            .make_mut()
            .add::<gst::tags::ContainerFormat>(&"Matroska", gst::TagMergeMode::Append);
        assert_eq!(external_track_index(&[None, Some(embedded.clone())]), Some(0));
        assert_eq!(external_track_index(&[Some(embedded.clone()), Some(gst::TagList::new())]), Some(1));
        assert_eq!(external_track_index(&[Some(embedded)]), None);
    }

    #[test]
    fn labels_tracks() {
        gst::init().unwrap();
        let mut english = gst::TagList::new();
        english
            .make_mut()
            .add::<gst::tags::LanguageCode>(&"eng", gst::TagMergeMode::Append);
        let mut commentary = english.clone();
        commentary
            .make_mut()
            .add::<gst::tags::Title>(&"Commentary", gst::TagMergeMode::Append);

        let labels = track_labels(&[Some(english.clone()), Some(commentary), None, Some(english)]);
        assert_eq!(
            labels,
            ["English (1)", "English — Commentary", "Track 3", "English (4)"]
        );
    }
}
