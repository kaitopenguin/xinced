use lofty::file::AudioFile;
use lofty::prelude::{Accessor, ItemKey, TaggedFileExt};
use lofty::probe::Probe;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::UNIX_EPOCH;
use walkdir::{DirEntry, WalkDir};
use xinced_proto::{LibraryCache, LibraryError, TrackMeta};

#[derive(Default)]
pub struct ScanProgress {
    pub active: AtomicBool,
    pub phase: AtomicU8, // 0 = idle, 1 = scanning files, 2 = indexing metadata
    pub done: AtomicU32,
    pub total: AtomicU32,
    pub current_file: Mutex<String>,
}

impl ScanProgress {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_file(&self, name: &str) {
        if let Ok(mut guard) = self.current_file.try_lock() {
            guard.clear();
            guard.push_str(name);
        }
    }
}

const CACHE_VERSION: u32 = 2;
const AUDIO_EXTS: &[&str] = &[
    "flac", "wav", "alac", "m4a", "mp4", "mp3", "ogg", "opus", "aac", "aiff", "aif", "dsf", "dff",
];

const DEFAULT_WHITELIST: &[&str] = &[
    "Simon & Garfunkel",
    "AC/DC",
    "Ngọt",
    "Cá Hồi Hoang",
    "Hall & Oates",
    "Earth, Wind & Fire",
    "Florence + The Machine",
    "Of Monsters and Men",
    "Crosby, Stills & Nash",
];

const SEPARATORS: &[&str] = &[
    ";",
    ",",
    " feat. ",
    " feat ",
    " ft. ",
    " ft ",
    " vs. ",
    " vs ",
    " & ",
    " / ",
    " x ",
    " X ",
];

#[must_use]
pub fn discover_music_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let mut seen: HashSet<PathBuf> = HashSet::new();

    let mut push_unique = |p: PathBuf| {
        if !p.is_dir() {
            return;
        }
        let canon = fs::canonicalize(&p).unwrap_or_else(|_| p.clone());
        if seen.insert(canon) {
            dirs.push(p);
        }
    };

    if let Some(env_dir) = std::env::var_os("XINCED_MUSIC_DIR") {
        let p = PathBuf::from(env_dir);
        if p.is_dir() {
            push_unique(p);
        }
    }

    #[cfg(unix)]
    {
        const MUSIC_NAMES: &[&str] = &["music", "musics", "media", "audio", "songs", "nhac"];
        let mut sd_roots: Vec<PathBuf> = vec![
            PathBuf::from("/mnt/SDCARD"),
            PathBuf::from("/mnt/sdcard"),
            PathBuf::from("/mnt/mmc"),
            PathBuf::from("/sdcard"),
        ];

        // Also infer SD card root if launched from <SD>/Apps/Xinced/xincedd
        if let Ok(exe) = std::env::current_exe() {
            if let Some(app_dir) = exe.parent() {
                push_unique(app_dir.join("music"));
                push_unique(app_dir.join("Music"));
                if let Some(apps_parent) = app_dir.parent().and_then(Path::parent) {
                    sd_roots.push(apps_parent.to_path_buf());
                }
            }
        }

        // Deduplicate SD card roots before inspecting child folders
        let mut seen_roots: HashSet<PathBuf> = HashSet::new();
        for root in sd_roots {
            if !root.is_dir() {
                continue;
            }
            let canon_root = fs::canonicalize(&root).unwrap_or_else(|_| root.clone());
            if !seen_roots.insert(canon_root) {
                continue;
            }
            if let Ok(entries) = fs::read_dir(&root) {
                for entry in entries.flatten() {
                    let p = entry.path();
                    if !p.is_dir() {
                        continue;
                    }
                    let Some(name) = p.file_name().and_then(|n| n.to_str()) else {
                        continue;
                    };
                    let lower = name.to_ascii_lowercase();
                    if MUSIC_NAMES.contains(&lower.as_str()) {
                        push_unique(p);
                    } else if lower == "roms" {
                        if let Ok(rom_entries) = fs::read_dir(&p) {
                            for re in rom_entries.flatten() {
                                let rp = re.path();
                                if rp.is_dir() {
                                    if let Some(rn) = rp.file_name().and_then(|n| n.to_str()) {
                                        let rlower = rn.to_ascii_lowercase();
                                        if matches!(
                                            rlower.as_str(),
                                            "music" | "mp3" | "media" | "audio"
                                        ) {
                                            push_unique(rp);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        // Check /media/<usb_or_sd>/Music if mounted
        if let Ok(media_entries) = fs::read_dir("/media") {
            for entry in media_entries.flatten() {
                let p = entry.path();
                if p.is_dir() {
                    push_unique(p.join("Music"));
                    push_unique(p.join("MUSIC"));
                }
            }
        }

        push_unique(PathBuf::from("./music"));
        push_unique(PathBuf::from("./Music"));

        if dirs.is_empty() {
            dirs.push(PathBuf::from("/mnt/SDCARD/Music"));
        }
    }

    #[cfg(windows)]
    {
        push_unique(PathBuf::from("./music"));
        push_unique(PathBuf::from("./Music"));
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                push_unique(dir.join("music"));
                push_unique(dir.join("Music"));
            }
        }
        if dirs.is_empty() {
            dirs.push(PathBuf::from("./music"));
        }
    }

    dirs
}

#[must_use]
pub fn cache_file_path() -> PathBuf {
    #[cfg(unix)]
    {
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                if dir.exists() {
                    return dir.join("library.bin");
                }
            }
        }
        PathBuf::from("/mnt/SDCARD/Apps/Xinced/library.bin")
    }
    #[cfg(windows)]
    {
        PathBuf::from("./library.bin")
    }
}

#[must_use]
pub fn split_artists(display_artist: &str) -> Vec<String> {
    let trimmed = display_artist.trim();
    if trimmed.is_empty() {
        return vec!["Unknown Artist".to_string()];
    }

    // Check whitelist exact/substring preservation
    for &wl in DEFAULT_WHITELIST {
        if trimmed.eq_ignore_ascii_case(wl) {
            return vec![trimmed.to_string()];
        }
    }

    let mut tokens = vec![trimmed.to_string()];
    for &sep in SEPARATORS {
        let mut next = Vec::with_capacity(tokens.len());
        for tok in tokens {
            if DEFAULT_WHITELIST
                .iter()
                .any(|w| tok.eq_ignore_ascii_case(w))
            {
                next.push(tok);
                continue;
            }
            let lower = tok.to_lowercase();
            let sep_lower = sep.to_lowercase();
            if lower.contains(&sep_lower) {
                let mut start = 0;
                while let Some(pos) = lower.get(start..).and_then(|s| s.find(&sep_lower)) {
                    let abs = start + pos;
                    if let Some(piece) = tok.get(start..abs) {
                        let p = piece.trim();
                        if !p.is_empty() {
                            next.push(p.to_string());
                        }
                    }
                    start = abs + sep.len();
                }
                if let Some(rest) = tok.get(start..) {
                    let p = rest.trim();
                    if !p.is_empty() {
                        next.push(p.to_string());
                    }
                }
            } else {
                next.push(tok);
            }
        }
        tokens = next;
    }

    let mut dedup = Vec::new();
    for t in tokens {
        if !dedup.iter().any(|x: &String| x.eq_ignore_ascii_case(&t)) {
            dedup.push(t);
        }
    }
    if dedup.is_empty() {
        dedup.push(trimmed.to_string());
    }
    dedup
}

pub fn load_cached_library(path: &Path) -> Result<Vec<TrackMeta>, LibraryError> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    let bytes = fs::read(path)?;
    let cache: LibraryCache =
        bincode::deserialize(&bytes).map_err(|e| LibraryError::Cache(e.to_string()))?;
    if cache.version != CACHE_VERSION {
        return Ok(Vec::new());
    }
    Ok(cache.tracks)
}

pub fn save_cached_library(path: &Path, tracks: &[TrackMeta]) -> Result<(), LibraryError> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    let cache = LibraryCache {
        version: CACHE_VERSION,
        tracks: tracks.to_vec(),
    };
    let bytes = bincode::serialize(&cache).map_err(|e| LibraryError::Cache(e.to_string()))?;
    fs::write(path, bytes)?;
    Ok(())
}

fn is_hidden_entry(entry: &DirEntry) -> bool {
    if entry.depth() == 0 {
        return false;
    }
    entry
        .file_name()
        .to_str()
        .is_some_and(|s| s.starts_with('.'))
}

pub fn scan_all_music_dirs_with_progress(
    existing: &[TrackMeta],
    progress: &Arc<ScanProgress>,
) -> Result<Vec<TrackMeta>, LibraryError> {
    let roots = discover_music_dirs();
    scan_music_dirs_with_progress(&roots, existing, Some(progress))
}

fn short_scan_label(root: &Path, path: &Path) -> String {
    if let Ok(rel) = path.strip_prefix(root) {
        let s = rel.to_string_lossy();
        if !s.is_empty() {
            return s.to_string();
        }
    }
    path.file_name()
        .and_then(|n| n.to_str())
        .map_or_else(|| path.to_string_lossy().to_string(), str::to_string)
}

pub fn scan_music_dirs_with_progress(
    roots: &[PathBuf],
    existing: &[TrackMeta],
    progress: Option<&Arc<ScanProgress>>,
) -> Result<Vec<TrackMeta>, LibraryError> {
    let mut prev_by_path: HashMap<&str, &TrackMeta> = HashMap::with_capacity(existing.len());
    for t in existing {
        prev_by_path.insert(t.path.as_str(), t);
    }

    if let Some(p) = progress {
        p.active.store(true, Ordering::Release);
        p.phase.store(1, Ordering::Release);
        p.done.store(0, Ordering::Release);
        p.total.store(0, Ordering::Release);
        p.set_file("");
    }

    let mut seen_files: HashSet<PathBuf> = HashSet::new();
    let mut candidates: Vec<(usize, PathBuf, String)> = Vec::new();
    let mut any_root_existed = false;

    for (root_idx, root) in roots.iter().enumerate() {
        if !root.exists() {
            continue;
        }
        any_root_existed = true;
        let iter = WalkDir::new(root)
            .follow_links(true)
            .into_iter()
            .filter_entry(|e| !is_hidden_entry(e));

        for entry in iter.flatten() {
            if !entry.file_type().is_file() {
                continue;
            }
            let path = entry.path();
            if let Some(fname) = path.file_name().and_then(|n| n.to_str()) {
                if fname.starts_with('.') {
                    continue;
                }
            }
            let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
                continue;
            };
            let ext_lower = ext.to_ascii_lowercase();
            if !AUDIO_EXTS.contains(&ext_lower.as_str()) {
                continue;
            }

            let canon = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
            if !seen_files.insert(canon) {
                continue;
            }

            if let Some(p) = progress {
                let count = (candidates.len() + 1) as u32;
                p.total.store(count, Ordering::Release);
                if count <= 8 || count.is_multiple_of(12) {
                    p.set_file(&short_scan_label(root, path));
                }
            }
            candidates.push((root_idx, path.to_path_buf(), ext_lower));
        }
    }

    if let Some(p) = progress {
        p.phase.store(2, Ordering::Release);
        p.total.store(candidates.len() as u32, Ordering::Release);
        p.done.store(0, Ordering::Release);
    }

    let mut tracks = Vec::with_capacity(candidates.len());
    let mut io_batch = 0_u32;
    for (idx, (root_idx, path, ext_lower)) in candidates.into_iter().enumerate() {
        let Some(root) = roots.get(root_idx) else {
            continue;
        };
        let path_str = path.to_string_lossy().to_string();
        let prev = prev_by_path.get(path_str.as_str()).copied();

        if let Some(p) = progress {
            p.done.store((idx + 1) as u32, Ordering::Release);
            if idx < 8 || idx.is_multiple_of(4) {
                p.set_file(&short_scan_label(root, &path));
            }
        }

        let meta = read_track_metadata(0, root, &path, &ext_lower, prev);
        tracks.push(meta);

        // Yield microSD I/O bandwidth periodically so background scanning never starves audio decoding
        io_batch = io_batch.wrapping_add(1);
        if io_batch.is_multiple_of(12) {
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }

    if !any_root_existed {
        if let Some(first) = roots.first() {
            let _ = fs::create_dir_all(first);
        }
    }

    tracks.sort_by(|a, b| a.path.cmp(&b.path));
    for (idx, tr) in tracks.iter_mut().enumerate() {
        tr.id = (idx as u32).saturating_add(1);
    }

    if let Some(p) = progress {
        p.active.store(false, Ordering::Release);
        p.phase.store(0, Ordering::Release);
        p.done.store(tracks.len() as u32, Ordering::Release);
        p.total.store(tracks.len() as u32, Ordering::Release);
        p.set_file("");
    }

    Ok(tracks)
}

fn parse_disc_folder_name(name: &str) -> Option<u32> {
    let lower = name.trim().to_ascii_lowercase();
    let rest = lower
        .strip_prefix("disc")
        .or_else(|| lower.strip_prefix("disk"))
        .or_else(|| lower.strip_prefix("cd"))?;
    let trimmed = rest.trim_start_matches(|c: char| c == ' ' || c == '-' || c == '_');
    trimmed.parse::<u32>().ok().filter(|&d| (1..=99).contains(&d))
}

fn infer_folder_metadata(scan_root: &Path, path: &Path) -> (Option<String>, Option<String>, Option<u32>) {
    let Some(parent) = path.parent() else {
        return (None, None, None);
    };
    let rel = parent.strip_prefix(scan_root).unwrap_or(parent);
    let mut comps: Vec<String> = rel
        .components()
        .filter_map(|c| c.as_os_str().to_str().map(|s| s.trim().to_string()))
        .filter(|s| !s.is_empty() && s != "." && s != "..")
        .collect();

    // If strip_prefix failed (e.g. symlink), stop at root-like directory names
    if parent.strip_prefix(scan_root).is_err() {
        if let Some(pos) = comps.iter().rposition(|c| {
            matches!(
                c.to_ascii_lowercase().as_str(),
                "music" | "musics" | "media" | "audio" | "songs" | "nhac"
            )
        }) {
            comps = comps.split_off(pos + 1);
        } else if let Some(last) = comps.pop() {
            comps = vec![last];
        }
    }

    let mut disc = None;
    if let Some(last) = comps.last() {
        if let Some(d) = parse_disc_folder_name(last) {
            if comps.len() >= 2 {
                disc = Some(d);
                comps.pop();
            }
        }
    }

    let album = comps.last().cloned();
    let artist = if comps.len() >= 2 {
        comps.get(comps.len() - 2).cloned()
    } else {
        None
    };
    (album, artist, disc)
}

fn parse_leading_track_number(stem: &str) -> Option<u32> {
    let trimmed = stem.trim_start();
    let digits_end = trimmed
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(0);
    if digits_end == 0 || digits_end > 3 {
        return None;
    }
    let after = trimmed.get(digits_end..)?;
    if !after.starts_with([' ', '.', '-', '_']) {
        return None;
    }
    trimmed
        .get(..digits_end)?
        .parse::<u32>()
        .ok()
        .filter(|&n| (1..=999).contains(&n))
}

fn read_track_metadata(
    id: u32,
    scan_root: &Path,
    path: &Path,
    ext_lower: &str,
    prev: Option<&TrackMeta>,
) -> TrackMeta {
    let fallback_title = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Unknown Track")
        .to_string();

    let added_ts = fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs());

    // Fast incremental reuse when file modification time matches cache
    if let Some(p) = prev {
        if added_ts > 0 && p.added_ts == added_ts && p.duration_ms > 0 {
            let mut reused = p.clone();
            reused.id = id;
            return reused;
        }
    }

    let mut title = fallback_title.clone();
    let mut display_artist = String::new();
    let mut album = String::new();
    let mut album_artist = String::new();
    let mut year = None;
    let mut disc_number = 0_u32;
    let mut track_number = 0;
    let mut duration_ms = 0;
    let mut sample_rate = 44100;
    let mut bit_depth = 16_u8;
    let mut rg_track = None;
    let mut rg_album = None;

    if ext_lower == "dsf" || ext_lower == "dff" {
        if let Some((sr, dur_ms)) = probe_dsd_header_meta(path, ext_lower) {
            sample_rate = sr;
            duration_ms = dur_ms;
            bit_depth = 1;
        }
    } else if let Ok(tagged) = Probe::open(path).and_then(|p| p.read()) {
        let props = tagged.properties();
        duration_ms = props.duration().as_millis() as u64;
        if let Some(sr) = props.sample_rate() {
            sample_rate = sr;
        }
        if let Some(bd) = props.bit_depth() {
            bit_depth = bd;
        }

        if let Some(tag) = tagged.primary_tag().or_else(|| tagged.first_tag()) {
            if let Some(t) = tag.title() {
                if !t.trim().is_empty() {
                    title = t.trim().to_string();
                }
            }
            if let Some(a) = tag.artist() {
                let at = a.trim();
                if !at.is_empty() && !at.eq_ignore_ascii_case("unknown artist") {
                    display_artist = at.to_string();
                }
            }
            if let Some(al) = tag.album() {
                let alt = al.trim();
                if !alt.is_empty() && !alt.eq_ignore_ascii_case("unknown album") {
                    album = alt.to_string();
                }
            }
            if let Some(aa) = tag.get_string(&ItemKey::AlbumArtist) {
                if !aa.trim().is_empty() {
                    album_artist = aa.trim().to_string();
                }
            }
            year = tag.year();
            if let Some(d) = tag.disk() {
                disc_number = d;
            }
            if let Some(tr) = tag.track() {
                track_number = tr;
            }
            if let Some(rgt) = tag.get_string(&ItemKey::ReplayGainTrackGain) {
                rg_track = parse_rg_db(rgt);
            }
            if let Some(rga) = tag.get_string(&ItemKey::ReplayGainAlbumGain) {
                rg_album = parse_rg_db(rga);
            }
        }
    }

    let (folder_album, folder_artist, folder_disc) = infer_folder_metadata(scan_root, path);
    if album.is_empty() {
        album = folder_album.unwrap_or_else(|| String::from("Unknown Album"));
    }
    if display_artist.is_empty() {
        display_artist = folder_artist
            .filter(|_| album != "Unknown Album")
            .unwrap_or_else(|| String::from("Unknown Artist"));
    }
    if disc_number == 0 {
        disc_number = folder_disc.unwrap_or(1);
    }
    if track_number == 0 {
        if let Some(n) = parse_leading_track_number(&fallback_title) {
            track_number = n;
        }
    }

    let artists = split_artists(&display_artist);
    if album_artist.is_empty() {
        album_artist = artists
            .first()
            .cloned()
            .unwrap_or_else(|| display_artist.clone());
    }

    let codec = if ext_lower == "dsf" || ext_lower == "dff" {
        match sample_rate {
            0..=3_200_000 => "DSD64".to_string(),
            3_200_001..=6_400_000 => "DSD128".to_string(),
            _ => "DSD256".to_string(),
        }
    } else {
        ext_lower.to_ascii_uppercase()
    };
    let is_hires = sample_rate > 48000 || bit_depth > 16 || ext_lower == "dsf" || ext_lower == "dff";

    TrackMeta {
        id,
        path: path.to_string_lossy().to_string(),
        title,
        display_artist,
        artists,
        album,
        album_artist,
        year,
        disc_number,
        track_number,
        duration_ms,
        sample_rate,
        bit_depth,
        codec,
        is_hires,
        replaygain_track_db: rg_track,
        replaygain_album_db: rg_album,
        play_count: prev.map_or(0, |p| p.play_count),
        added_ts: if added_ts > 0 {
            added_ts
        } else {
            prev.map_or(0, |p| p.added_ts)
        },
        last_played_ts: prev.map_or(0, |p| p.last_played_ts),
        is_favorite: prev.map_or(false, |p| p.is_favorite),
    }
}

fn probe_dsd_header_meta(path: &Path, ext_lower: &str) -> Option<(u32, u64)> {
    use std::io::Read;
    let mut f = fs::File::open(path).ok()?;
    let mut hdr = [0_u8; 96];
    let n = f.read(&mut hdr).ok()?;
    if ext_lower == "dsf" && n >= 64 && hdr.get(0..4) == Some(b"DSD ") {
        let sr = u32::from_le_bytes([hdr[52], hdr[53], hdr[54], hdr[55]]);
        let sample_count = u64::from_le_bytes([
            hdr[56], hdr[57], hdr[58], hdr[59], hdr[60], hdr[61], hdr[62], hdr[63],
        ]);
        if sr > 0 {
            let dur_ms = (sample_count.saturating_mul(1000)) / u64::from(sr);
            return Some((sr, dur_ms));
        }
    } else if ext_lower == "dff" && n >= 16 && hdr.get(0..4) == Some(b"FRM8") {
        let sr = 2_822_400_u32;
        let file_len = fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        let dur_ms = (file_len.saturating_mul(4000)) / u64::from(sr);
        return Some((sr, dur_ms));
    }
    None
}

fn parse_rg_db(raw: &str) -> Option<f32> {
    let cleaned = raw
        .trim()
        .trim_end_matches("dB")
        .trim_end_matches("db")
        .trim();
    cleaned.parse::<f32>().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_scan_album_folder_and_skip_appledouble() {
        let base = std::env::temp_dir().join("xinced_lib_scan_test");
        let _ = fs::remove_dir_all(&base);
        let disc_dir = base.join("Artist Name").join("Great Album").join("Disc 2");
        let _ = fs::create_dir_all(&disc_dir);

        let track = disc_dir.join("03 - Moonlight.flac");
        let junk = disc_dir.join("._03 - Moonlight.flac");
        let _ = fs::write(&track, b"");
        let _ = fs::write(&junk, b"junk");

        let scanned =
            scan_music_dirs_with_progress(std::slice::from_ref(&base), &[], None).unwrap_or_default();
        assert_eq!(scanned.len(), 1);
        if let Some(first) = scanned.first() {
            assert_eq!(first.album, "Great Album");
            assert_eq!(first.display_artist, "Artist Name");
            assert_eq!(first.disc_number, 2);
            assert_eq!(first.track_number, 3);
        }

        let _ = fs::remove_dir_all(&base);
    }
}
