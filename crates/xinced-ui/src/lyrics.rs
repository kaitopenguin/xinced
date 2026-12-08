use lofty::prelude::{ItemKey, TaggedFileExt};
use lofty::probe::Probe;
use std::fs;
use std::path::{Path, PathBuf};
use xinced_proto::LyricsError;

#[derive(Debug, Clone)]
pub struct LyricWord {
    pub text: String,
    pub start_ms: u64,
    pub end_ms: u64,
}

#[derive(Debug, Clone)]
pub struct LyricLine {
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
    pub words: Vec<LyricWord>,
    pub is_backing: bool,
    #[allow(dead_code)]
    pub is_interlude: bool,
}

#[derive(Debug, Clone, Default)]
pub struct ParsedLyrics {
    pub lines: Vec<LyricLine>,
}

impl ParsedLyrics {
    #[must_use]
    pub fn active_line_index(&self, pos_ms: u64) -> Option<usize> {
        if self.lines.is_empty() {
            return None;
        }
        let idx = self.lines.partition_point(|l| l.start_ms <= pos_ms);
        if idx == 0 {
            None
        } else {
            Some(idx - 1)
        }
    }
}

pub fn load_lyrics_for_track_meta(
    audio_path: &str,
    title: Option<&str>,
    artist: Option<&str>,
) -> Result<ParsedLyrics, LyricsError> {
    let mut parsed = load_lyrics_unfiltered(audio_path, title, artist)?;
    filter_lyrics_header_and_credits(&mut parsed, title, artist);
    Ok(parsed)
}

fn load_lyrics_unfiltered(
    audio_path: &str,
    title: Option<&str>,
    artist: Option<&str>,
) -> Result<ParsedLyrics, LyricsError> {
    let path = Path::new(audio_path);
    let candidate_files = collect_lyric_candidates(path, title, artist);

    for cand in candidate_files {
        let Some(ext) = cand.extension().and_then(|e| e.to_str()) else {
            continue;
        };
        let ext_lower = ext.to_ascii_lowercase();
        let Ok(bytes) = fs::read(&cand) else {
            continue;
        };
        let raw = decode_lyrics_bytes(&bytes);
        if ext_lower == "ttml" {
            if let Ok(parsed) = parse_ttml(&raw) {
                if !parsed.lines.is_empty() {
                    return Ok(parsed);
                }
            }
        } else {
            if let Ok(parsed) = parse_lrc(&raw) {
                if !parsed.lines.is_empty() {
                    return Ok(parsed);
                }
            }
            if let Some(plain) = parse_plain_lyrics(&raw) {
                return Ok(plain);
            }
        }
    }

    // Fallback: embedded lyrics via lofty (auto-detect TTML vs LRC vs plain text)
    if let Ok(tagged) = Probe::open(path).and_then(Probe::read) {
        if let Some(tag) = tagged.primary_tag().or_else(|| tagged.first_tag()) {
            let embedded = tag
                .get_string(&ItemKey::Lyrics)
                .map(str::to_string)
                .or_else(|| {
                    tag.items().find_map(|item| {
                        let key_dbg = format!("{:?}", item.key()).to_ascii_lowercase();
                        if key_dbg.contains("lyric") {
                            item.value().text().map(str::to_string)
                        } else {
                            None
                        }
                    })
                });
            if let Some(lyr) = embedded {
                let trimmed = lyr.trim();
                if !trimmed.is_empty() {
                    if trimmed.starts_with('<') || trimmed.contains("<tt") {
                        if let Ok(parsed) = parse_ttml(trimmed) {
                            if !parsed.lines.is_empty() {
                                return Ok(parsed);
                            }
                        }
                    }
                    if let Ok(parsed) = parse_lrc(trimmed) {
                        if !parsed.lines.is_empty() {
                            return Ok(parsed);
                        }
                    }
                    if let Some(plain) = parse_plain_lyrics(trimmed) {
                        return Ok(plain);
                    }
                }
            }
        }
    }

    Err(LyricsError::NotFound)
}

fn collect_lyric_candidates(
    audio_path: &Path,
    title: Option<&str>,
    artist: Option<&str>,
) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(parent) = audio_path.parent() {
        dirs.push(parent.to_path_buf());
        for sub in ["Lyrics", "lyrics", "LYRICS", "LRC", "lrc"] {
            let d = parent.join(sub);
            if d.is_dir() {
                dirs.push(d);
            }
        }
        if let Some(gp) = parent.parent() {
            for sub in ["Lyrics", "lyrics"] {
                let d = gp.join(sub);
                if d.is_dir() {
                    dirs.push(d);
                }
            }
        }
    }
    #[cfg(unix)]
    {
        for d in [
            "/mnt/SDCARD/Music/Lyrics",
            "/mnt/SDCARD/MUSIC/Lyrics",
            "/mnt/SDCARD/MEDIA/Lyrics",
            "/mnt/SDCARD/Lyrics",
            "/mnt/SDCARD/lyrics",
        ] {
            let p = PathBuf::from(d);
            if p.is_dir() {
                dirs.push(p);
            }
        }
    }
    #[cfg(windows)]
    {
        for d in ["./music/Lyrics", "./lyrics", "./Lyrics"] {
            let p = PathBuf::from(d);
            if p.is_dir() {
                dirs.push(p);
            }
        }
    }

    let mut stems: Vec<String> = Vec::new();
    if let Some(stem) = audio_path.file_stem().and_then(|s| s.to_str()) {
        stems.push(stem.to_string());
        if let Some(stripped) = strip_track_prefix(stem) {
            stems.push(stripped);
        }
    }
    if let Some(fname) = audio_path.file_name().and_then(|s| s.to_str()) {
        stems.push(fname.to_string());
    }
    if let (Some(a), Some(t)) = (artist, title) {
        let a_t = a.trim();
        let t_t = t.trim();
        if !a_t.is_empty() && !t_t.is_empty() && !a_t.eq_ignore_ascii_case("unknown artist") {
            stems.push(format!("{a_t} - {t_t}"));
            stems.push(format!("{t_t} - {a_t}"));
        }
    }
    if let Some(t) = title {
        let t_t = t.trim();
        if !t_t.is_empty() {
            stems.push(t_t.to_string());
        }
    }

    let stems_lower: Vec<String> = stems
        .iter()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();

    // Priority rank: .ttml (0) > .elrc (1) > .lrc (2), plus stem priority (earlier = better)
    let mut scored: Vec<(usize, usize, PathBuf)> = Vec::new();
    for dir in dirs {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            if !p.is_file() {
                continue;
            }
            let Some(fname) = p.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if fname.starts_with('.') {
                continue;
            }
            let Some(ext) = p.extension().and_then(|e| e.to_str()) else {
                continue;
            };
            let ext_rank = match ext.to_ascii_lowercase().as_str() {
                "ttml" => 0_usize,
                "elrc" => 1_usize,
                "lrc" => 2_usize,
                _ => continue,
            };
            let Some(fstem) = p.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            let fstem_lower = fstem.trim().to_ascii_lowercase();
            if let Some(stem_idx) = stems_lower.iter().position(|cand| *cand == fstem_lower) {
                scored.push((stem_idx, ext_rank, p));
            }
        }
    }

    scored.sort_by_key(|(stem_idx, ext_rank, _)| (*ext_rank, *stem_idx));
    scored.into_iter().map(|(_, _, p)| p).collect()
}

fn strip_track_prefix(stem: &str) -> Option<String> {
    let t = stem.trim_start();
    let digits = t.find(|c: char| !c.is_ascii_digit()).unwrap_or(0);
    if digits == 0 || digits > 3 {
        return None;
    }
    let after = t.get(digits..)?;
    let cleaned = after.trim_start_matches([' ', '.', '-', '_']).trim();
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned.to_string())
    }
}

fn decode_lyrics_bytes(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return decode_utf8_or_latin1(bytes.get(3..).unwrap_or_default());
    }
    if bytes.starts_with(&[0xFF, 0xFE]) {
        let rest = bytes.get(2..).unwrap_or_default();
        let u16s: Vec<u16> = rest
            .as_chunks::<2>().0.iter()
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        return String::from_utf16_lossy(&u16s);
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        let rest = bytes.get(2..).unwrap_or_default();
        let u16s: Vec<u16> = rest
            .as_chunks::<2>().0.iter()
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect();
        return String::from_utf16_lossy(&u16s);
    }
    decode_utf8_or_latin1(bytes)
}

fn decode_utf8_or_latin1(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        Err(_) => bytes.iter().map(|&b| char::from(b)).collect(),
    }
}

fn parse_plain_lyrics(raw: &str) -> Option<ParsedLyrics> {
    let text_lines: Vec<String> = raw
        .lines()
        .map(str::trim)
        .filter(|l| !(l.is_empty() || (l.starts_with('[') && l.ends_with(']'))))
        .map(str::to_string)
        .collect();
    if text_lines.is_empty() {
        return None;
    }
    let step_ms = 4000_u64;
    let lines = text_lines
        .into_iter()
        .enumerate()
        .map(|(i, text)| {
            let start_ms = (i as u64).saturating_mul(step_ms);
            let end_ms = start_ms.saturating_add(step_ms);
            let words = interpolate_words(&text, start_ms, end_ms);
            let is_backing = text.starts_with('(') && text.ends_with(')');
            LyricLine {
                start_ms,
                end_ms,
                text,
                words,
                is_backing,
                is_interlude: false,
            }
        })
        .collect();
    Some(ParsedLyrics { lines })
}

pub fn parse_ttml(raw: &str) -> Result<ParsedLyrics, LyricsError> {
    let mut lines: Vec<LyricLine> = Vec::new();
    let mut cursor = 0_usize;

    while let Some(rel_start) = raw.get(cursor..).and_then(|s| s.find("<p")) {
        let p_open = cursor + rel_start;
        let after_tag = p_open + 2;
        let next_ch = raw.as_bytes().get(after_tag).copied();
        if !matches!(next_ch, Some(b' ' | b'\t' | b'\r' | b'\n' | b'>')) {
            cursor = after_tag;
            continue;
        }
        let Some(tag_end_rel) = raw.get(p_open..).and_then(|s| s.find('>')) else {
            break;
        };
        let p_tag_end = p_open + tag_end_rel;
        let p_attrs = &raw[p_open..=p_tag_end];

        // Self-closing <p .../>
        if p_attrs.ends_with("/>") {
            cursor = p_tag_end + 1;
            continue;
        }

        let Some(close_rel) = raw.get(p_tag_end + 1..).and_then(|s| s.find("</p>")) else {
            break;
        };
        let body_start = p_tag_end + 1;
        let body_end = body_start + close_rel;
        let body = &raw[body_start..body_end];
        cursor = body_end + 4;

        let p_begin = extract_attr(p_attrs, "begin").and_then(parse_ttml_time);
        let p_end = extract_attr(p_attrs, "end").and_then(parse_ttml_time);
        let is_bg_attr = extract_attr(p_attrs, "ttm:role") == Some("x-bg")
            || extract_attr(p_attrs, "role") == Some("x-bg");

        let mut words = parse_ttml_spans(body);
        let mut full_text = if words.is_empty() {
            unescape_xml(&strip_xml_tags(body)).trim().to_string()
        } else {
            words.iter().map(|w| w.text.as_str()).collect::<String>()
        };
        full_text = full_text.split_whitespace().collect::<Vec<_>>().join(" ");

        if full_text.is_empty() {
            continue;
        }

        let start_ms = p_begin
            .or_else(|| words.first().map(|w| w.start_ms))
            .unwrap_or(0);
        let end_ms = p_end
            .or_else(|| words.last().map(|w| w.end_ms))
            .unwrap_or(start_ms + 3000)
            .max(start_ms + 300);

        if words.is_empty() {
            words = interpolate_words(&full_text, start_ms, end_ms);
        }

        let is_backing =
            is_bg_attr || (full_text.starts_with('(') && full_text.ends_with(')'));

        lines.push(LyricLine {
            start_ms,
            end_ms,
            text: full_text,
            words,
            is_backing,
            is_interlude: false,
        });
    }

    lines.sort_by_key(|l| l.start_ms);

    // Insert interlude dots for gaps > 6s
    let mut with_interludes: Vec<LyricLine> = Vec::with_capacity(lines.len());
    for i in 0..lines.len() {
        let cur = lines[i].clone();
        let cur_end = cur.end_ms;
        with_interludes.push(cur);
        if let Some(nxt) = lines.get(i + 1) {
            if nxt.start_ms.saturating_sub(cur_end) > 6000 {
                let inter_start = cur_end + 800;
                if nxt.start_ms > inter_start + 1500 {
                    with_interludes.push(LyricLine {
                        start_ms: inter_start,
                        end_ms: nxt.start_ms,
                        text: "• • •".to_string(),
                        words: vec![LyricWord {
                            text: "• • •".to_string(),
                            start_ms: inter_start,
                            end_ms: nxt.start_ms,
                        }],
                        is_backing: false,
                        is_interlude: true,
                    });
                }
            }
        }
    }

    Ok(ParsedLyrics {
        lines: with_interludes,
    })
}

fn parse_ttml_spans(body: &str) -> Vec<LyricWord> {
    let mut words = Vec::new();
    let mut pos = 0_usize;

    while let Some(rel) = body.get(pos..).and_then(|s| s.find("<span")) {
        let s_open = pos + rel;
        let Some(tag_end_rel) = body.get(s_open..).and_then(|s| s.find('>')) else {
            break;
        };
        let s_tag_end = s_open + tag_end_rel;
        let attrs = &body[s_open..=s_tag_end];
        if attrs.ends_with("/>") {
            pos = s_tag_end + 1;
            continue;
        }
        let Some(close_rel) = body.get(s_tag_end + 1..).and_then(|s| s.find("</span>")) else {
            break;
        };
        let inner_start = s_tag_end + 1;
        let inner_end = inner_start + close_rel;
        let inner = &body[inner_start..inner_end];
        pos = inner_end + 7;

        let begin = extract_attr(attrs, "begin").and_then(parse_ttml_time);
        let end = extract_attr(attrs, "end").and_then(parse_ttml_time);

        if let (Some(b), Some(e)) = (begin, end) {
            let mut text = unescape_xml(&strip_xml_tags(inner));
            // Preserve trailing space if there's whitespace right after </span>
            if body
                .get(pos..)
                .is_some_and(|rest| rest.starts_with(' ') || rest.starts_with('\n'))
                && !text.ends_with(' ')
            {
                text.push(' ');
            }
            if !text.trim().is_empty() {
                words.push(LyricWord {
                    text,
                    start_ms: b,
                    end_ms: e.max(b + 40),
                });
            }
        }
    }

    words
}

fn extract_attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let double_quote_pat = format!("{name}=\"");
    if let Some(idx) = tag.find(&double_quote_pat) {
        let start = idx + double_quote_pat.len();
        if let Some(end) = tag.get(start..).and_then(|s| s.find('"')) {
            return tag.get(start..start + end);
        }
    }
    let single_quote_pat = format!("{name}='");
    if let Some(idx) = tag.find(&single_quote_pat) {
        let start = idx + single_quote_pat.len();
        if let Some(end) = tag.get(start..).and_then(|s| s.find('\'')) {
            return tag.get(start..start + end);
        }
    }
    None
}

fn parse_ttml_time(raw: &str) -> Option<u64> {
    let s = raw.trim();
    if let Some(ms_str) = s.strip_suffix("ms") {
        return ms_str.trim().parse::<f64>().ok().map(|v| v.round() as u64);
    }
    if let Some(sec_str) = s.strip_suffix('s') {
        return sec_str
            .trim()
            .parse::<f64>()
            .ok()
            .map(|v| (v * 1000.0).round() as u64);
    }
    let parts: Vec<&str> = s.split(':').collect();
    match parts.len() {
        1 => parts[0]
            .parse::<f64>()
            .ok()
            .map(|v| (v * 1000.0).round() as u64),
        2 => {
            let m: u64 = parts[0].trim().parse().ok()?;
            let sec: f64 = parts[1].trim().parse().ok()?;
            Some(m * 60_000 + (sec * 1000.0).round() as u64)
        }
        3 => {
            let h: u64 = parts[0].trim().parse().ok()?;
            let m: u64 = parts[1].trim().parse().ok()?;
            let sec: f64 = parts[2].trim().parse().ok()?;
            Some(h * 3_600_000 + m * 60_000 + (sec * 1000.0).round() as u64)
        }
        _ => None,
    }
}

fn strip_xml_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    for ch in s.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            c if !in_tag => out.push(c),
            _ => {}
        }
    }
    out
}

fn unescape_xml(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&#39;", "'")
}

pub fn parse_lrc(raw: &str) -> Result<ParsedLyrics, LyricsError> {
    let mut offset_ms: i64 = 0;
    let mut raw_entries: Vec<(u64, String)> = Vec::new();

    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(off) = parse_offset_tag(trimmed) {
            offset_ms = off;
            continue;
        }

        let mut rest = trimmed;
        let mut stamps: Vec<u64> = Vec::new();
        let mut is_header_tag = false;
        while rest.starts_with('[') {
            if let Some(close) = rest.find(']') {
                let tag = &rest[1..close];
                if let Some(ms) = parse_timestamp(tag) {
                    if !stamps.contains(&ms) {
                        stamps.push(ms);
                    }
                    rest = &rest[close + 1..];
                    continue;
                }
                let tag_lower = tag.trim().to_ascii_lowercase();
                if tag_lower.starts_with("bg:") || tag_lower == "bg" {
                    rest = &rest[close + 1..];
                    continue;
                }
                if is_lrc_header_tag(&tag_lower) {
                    is_header_tag = true;
                    rest = "";
                    break;
                }
                rest = &rest[close + 1..];
                continue;
            }
            break;
        }
        if is_header_tag {
            continue;
        }

        let cleaned_for_scan = clean_lyric_content(rest, true);
        let plain_check = clean_lyric_content(rest, false);
        for st in stamps {
            let adjusted = (st as i64 - offset_ms).max(0) as u64;
            if is_metadata_credit_line(&plain_check, adjusted) {
                continue;
            }
            let entry_text = if plain_check.is_empty() {
                String::new()
            } else {
                cleaned_for_scan.clone()
            };
            raw_entries.push((adjusted, entry_text));
        }
    }

    raw_entries.sort_by_key(|(ms, _)| *ms);

    let mut lines: Vec<LyricLine> = Vec::with_capacity(raw_entries.len());
    for i in 0..raw_entries.len() {
        let (start_ms, ref text) = raw_entries[i];
        let next_start = raw_entries
            .get(i + 1)
            .map_or(start_ms + 5000, |(ms, _)| *ms);

        if text.is_empty() {
            if next_start.saturating_sub(start_ms) > 6000 {
                lines.push(LyricLine {
                    start_ms,
                    end_ms: next_start,
                    text: "• • •".to_string(),
                    words: vec![LyricWord {
                        text: "• • •".to_string(),
                        start_ms,
                        end_ms: next_start,
                    }],
                    is_backing: false,
                    is_interlude: true,
                });
            }
            continue;
        }

        let end_ms = next_start.max(start_ms + 400);
        let (mut clean_text, mut words) = if text.contains('<') && text.contains('>') {
            parse_enhanced_words(text, start_ms, end_ms, offset_ms)
        } else {
            let plain = clean_lyric_content(text, false);
            let w = interpolate_words(&plain, start_ms, end_ms);
            (plain, w)
        };
        clean_text = normalize_whitespace(&clean_text);
        if clean_text.is_empty() || is_metadata_credit_line(&clean_text, start_ms) {
            continue;
        }
        for w in &mut words {
            w.text = clean_lyric_content(&w.text, false);
        }
        words.retain(|w| !w.text.trim().is_empty());
        if words.is_empty() {
            words = interpolate_words(&clean_text, start_ms, end_ms);
        } else {
            let wlen = words.len();
            for (idx, w) in words.iter_mut().enumerate() {
                let t = w.text.trim();
                w.text = if idx + 1 == wlen {
                    t.to_string()
                } else {
                    format!("{t} ")
                };
            }
        }

        let is_backing = clean_text.starts_with('(') && clean_text.ends_with(')');
        lines.push(LyricLine {
            start_ms,
            end_ms,
            text: clean_text,
            words,
            is_backing,
            is_interlude: false,
        });

        if let Some((nxt_ms, _)) = raw_entries.get(i + 1) {
            if nxt_ms.saturating_sub(start_ms) > 8500 {
                let inter_start = start_ms + 3500;
                if *nxt_ms > inter_start + 2500 {
                    lines.push(LyricLine {
                        start_ms: inter_start,
                        end_ms: *nxt_ms,
                        text: "• • •".to_string(),
                        words: vec![LyricWord {
                            text: "• • •".to_string(),
                            start_ms: inter_start,
                            end_ms: *nxt_ms,
                        }],
                        is_backing: false,
                        is_interlude: true,
                    });
                }
            }
        }
    }

    let mut parsed = ParsedLyrics { lines };
    filter_lyrics_header_and_credits(&mut parsed, None, None);
    Ok(parsed)
}

fn normalize_match_key(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_space = true;
    for ch in s.to_lowercase().chars() {
        if ch.is_alphanumeric() {
            out.push(ch);
            prev_space = false;
        } else if !prev_space {
            out.push(' ');
            prev_space = true;
        }
    }
    if out.ends_with(' ') {
        out.pop();
    }
    out
}

fn is_intro_title_artist_match(line_text: &str, title: Option<&str>, artist: Option<&str>) -> bool {
    let norm_line = normalize_match_key(line_text);
    if norm_line.is_empty() {
        return true;
    }
    let norm_title = title.map_or_default(normalize_match_key);
    let norm_artist = artist.map_or_default(normalize_match_key);

    if !norm_title.is_empty() && norm_line == norm_title {
        return true;
    }
    if !norm_artist.is_empty() && norm_line == norm_artist {
        return true;
    }
    if !norm_title.is_empty() && !norm_artist.is_empty() {
        let ta = format!("{norm_title} {norm_artist}");
        let at = format!("{norm_artist} {norm_title}");
        if norm_line.contains(&ta) || norm_line.contains(&at) {
            return true;
        }
        if let Some((left, right)) = line_text.split_once(" - ") {
            let nl = normalize_match_key(left);
            let nr = normalize_match_key(right);
            if (nl == norm_title && nr == norm_artist)
                || (nl == norm_artist && nr == norm_title)
                || (nl.len() >= 2 && (nl == norm_title || nl == norm_artist) && (nr == norm_title || nr == norm_artist))
            {
                return true;
            }
        }
    }
    false
}

/// Post-process parsed lyrics to strip leftover `<mm:ss.xx>` / `[mm:ss.xx]` tags,
/// vocal prefixes (`v1:`, `v2:`, `bg:`), intro `<title> - <artist>` headers (within first 12s or 4 lines),
/// and production credit lines.
pub fn filter_lyrics_header_and_credits(
    parsed: &mut ParsedLyrics,
    title: Option<&str>,
    artist: Option<&str>,
) {
    let mut cleaned_lines: Vec<LyricLine> = Vec::with_capacity(parsed.lines.len());
    let orig_total = parsed.lines.len();

    for (idx, mut line) in parsed.lines.drain(..).enumerate() {
        line.text = clean_lyric_content(&line.text, false);
        for w in &mut line.words {
            let trimmed_w = clean_lyric_content(&w.text, false);
            w.text = if trimmed_w.is_empty() {
                String::new()
            } else {
                format!("{trimmed_w} ")
            };
        }
        line.words.retain(|w| !w.text.trim().is_empty());
        if let Some(last) = line.words.last_mut() {
            last.text = last.text.trim_end().to_string();
        }
        if line.words.is_empty() && !line.text.is_empty() {
            line.words = interpolate_words(&line.text, line.start_ms, line.end_ms);
        }

        if line.text.is_empty() || is_metadata_credit_line(&line.text, line.start_ms) {
            continue;
        }

        let in_intro = line.start_ms <= 12_000 || idx < 4.min(orig_total);
        if in_intro && is_intro_title_artist_match(&line.text, title, artist) {
            continue;
        }

        cleaned_lines.push(line);
    }

    while cleaned_lines.first().is_some_and(|l| l.is_interlude) {
        cleaned_lines.remove(0);
    }

    parsed.lines = cleaned_lines;
}

fn is_lrc_header_tag(tag_lower: &str) -> bool {
    const PREFIXES: &[&str] = &[
        "ti:", "ar:", "al:", "by:", "id:", "au:", "re:", "ve:", "tool:", "length:", "offset:",
        "la:", "lr:",
    ];
    PREFIXES.iter().any(|p| tag_lower.starts_with(p))
}

fn is_metadata_credit_line(text: &str, start_ms: u64) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return true;
    }
    if trimmed
        .chars()
        .all(|c| matches!(c, '-' | '=' | '~' | '*' | '_' | '•' | ' '))
    {
        return !trimmed.contains("• • •");
    }
    let lower = trimmed.to_lowercase();
    const CREDIT_KEYWORDS: &[&str] = &[
        "lyrics by",
        "lyric by",
        "composed by",
        "written by",
        "arranged by",
        "produced by",
        "music by",
        "mixed by",
        "mastered by",
        "lyricist:",
        "composer:",
        "arranger:",
        "producer:",
        "vocal:",
        "ti:",
        "ar:",
        "al:",
        "by:",
        "id:",
        "sáng tác:",
        "sáng tác：",
        "thể hiện:",
        "thể hiện：",
        "trình bày:",
        "trình bày：",
        "hòa âm:",
        "hoà âm:",
        "phối khí:",
        "biên khúc:",
        "thu âm:",
        "ca sĩ:",
        "lời:",
        "詞：",
        "曲：",
        "編曲：",
        "詞:",
        "曲:",
        "編曲:",
    ];
    if CREDIT_KEYWORDS.iter().any(|kw| lower.contains(kw)) {
        return true;
    }
    if start_ms <= 20_000 && (lower.contains("作词") || lower.contains("作曲") || lower.contains("编曲")) {
        return true;
    }
    false
}

fn normalize_whitespace(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_space = true;
    for ch in s.chars() {
        if ch.is_whitespace() {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(ch);
            prev_space = false;
        }
    }
    if out.ends_with(' ') {
        out.pop();
    }
    out
}

fn strip_delims(raw: &str, open_ch: char, close_ch: char, keep_timestamps: bool) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(open) = rest.find(open_ch) {
        out.push_str(&rest[..open]);
        let after_open = &rest[open + open_ch.len_utf8()..];
        if let Some(close) = after_open.find(close_ch) {
            let inner = &after_open[..close];
            let is_ts = parse_timestamp(inner).is_some();
            if keep_timestamps && open_ch == '<' && is_ts {
                out.push(open_ch);
                out.push_str(inner);
                out.push(close_ch);
            } else if open_ch == '[' && !is_ts && !inner.trim().eq_ignore_ascii_case("bg:") && !inner.trim().eq_ignore_ascii_case("bg") {
                // Keep non-timestamp square brackets only if not LRC metadata/bg tags
                let low = inner.trim().to_ascii_lowercase();
                if !is_lrc_header_tag(&low) && !low.starts_with("bg:") {
                    out.push(open_ch);
                    out.push_str(inner);
                    out.push(close_ch);
                }
            }
            rest = &after_open[close + close_ch.len_utf8()..];
        } else {
            out.push_str(&rest[open..]);
            rest = "";
            break;
        }
    }
    out.push_str(rest);
    out
}

fn strip_vocal_prefixes(raw: &str) -> String {
    const VOCAL_PREFIXES: &[&str] = &[
        "v1:", "v2:", "v3:", "v4:", "bg:", "male:", "female:", "duet:", "chorus:", "verse:",
        "bridge:", "intro:", "outro:",
    ];
    let mut s = raw.trim().to_string();
    loop {
        let lower = s.to_ascii_lowercase();
        let mut matched = false;
        for pref in VOCAL_PREFIXES {
            if lower.starts_with(pref) {
                s = s.get(pref.len()..).unwrap_or("").trim_start().to_string();
                matched = true;
                break;
            }
        }
        if !matched {
            break;
        }
    }
    // Strip any inline vocal prefixes remaining mid-string after tag cleanup
    for pref in ["v1:", "v2:", "bg:"] {
        while let Some(pos) = s.to_ascii_lowercase().find(pref) {
            let before_str = s.get(..pos).unwrap_or("");
            let before_ok = pos == 0 || before_str.ends_with(char::is_whitespace);
            if before_ok {
                let before = before_str.trim_end();
                let after = s.get(pos + pref.len()..).unwrap_or("").trim_start();
                s = if before.is_empty() {
                    after.to_string()
                } else {
                    format!("{before} {after}")
                };
            } else {
                break;
            }
        }
    }
    s
}

fn clean_lyric_content(raw: &str, keep_angle_timestamps: bool) -> String {
    // Strip {...} annotations and inline [mm:ss...] / [bg:] tags
    let no_curly = strip_delims(raw, '{', '}', false);
    let no_brackets = strip_delims(&no_curly, '[', ']', false);
    let no_angles = if keep_angle_timestamps {
        no_brackets
    } else {
        strip_delims(&no_brackets, '<', '>', false)
    };
    let no_prefix = strip_vocal_prefixes(&no_angles);
    if keep_angle_timestamps {
        normalize_whitespace(&no_prefix)
    } else {
        // Also catch any vocal prefix that followed a stripped inline timestamp
        normalize_whitespace(&strip_vocal_prefixes(&no_prefix))
    }
}

fn parse_offset_tag(line: &str) -> Option<i64> {
    let lower = line.to_ascii_lowercase();
    if lower.starts_with("[offset:") && lower.ends_with(']') {
        let inner = &line[8..line.len() - 1];
        return inner.trim().parse::<i64>().ok();
    }
    None
}

fn parse_timestamp(tag: &str) -> Option<u64> {
    let trimmed = tag.trim();
    let (mins_s, rest_s) = trimmed.split_once(':')?;
    let first: u64 = mins_s.trim().parse().ok()?;

    // Support hh:mm:ss.ff as well as mm:ss.ff / mm:ss,ff / mm:ss:ff
    if let Some((mid_s, tail_s)) = rest_s.split_once(':') {
        let mid: u64 = mid_s.trim().parse().ok()?;
        let has_frac = tail_s.contains('.') || tail_s.contains(',');
        if has_frac {
            let (secs_s, frac_s) = tail_s
                .split_once('.')
                .or_else(|| tail_s.split_once(','))
                .unwrap_or((tail_s, "0"));
            let secs: u64 = secs_s.trim().parse().ok()?;
            let ms = parse_frac_ms(frac_s)?;
            return Some(first * 3_600_000 + mid * 60_000 + secs * 1000 + ms);
        }
        // mm:ss:ff form
        let ms = parse_frac_ms(tail_s)?;
        return Some(first * 60_000 + mid * 1000 + ms);
    }

    let (secs_s, frac_s) = rest_s
        .split_once('.')
        .or_else(|| rest_s.split_once(','))
        .unwrap_or((rest_s, "0"));
    let secs: u64 = secs_s.trim().parse().ok()?;
    let ms = parse_frac_ms(frac_s)?;
    Some(first * 60_000 + secs * 1000 + ms)
}

fn parse_frac_ms(frac_s: &str) -> Option<u64> {
    let frac_trimmed = frac_s.trim();
    match frac_trimmed.len() {
        0 => Some(0),
        1 => Some(frac_trimmed.parse::<u64>().ok()? * 100),
        2 => Some(frac_trimmed.parse::<u64>().ok()? * 10),
        _ => frac_trimmed.get(..3)?.parse::<u64>().ok(),
    }
}

fn parse_enhanced_words(
    raw: &str,
    line_start: u64,
    line_end: u64,
    offset_ms: i64,
) -> (String, Vec<LyricWord>) {
    let mut words = Vec::new();
    let mut clean = String::new();
    let mut cur_start = line_start;
    let mut rest = raw;

    while let Some(open) = rest.find('<') {
        let before = &rest[..open];
        if !before.trim().is_empty() {
            clean.push_str(before);
            words.push(LyricWord {
                text: before.to_string(),
                start_ms: cur_start,
                end_ms: line_end,
            });
        }
        let after_open = &rest[open + 1..];
        if let Some(close) = after_open.find('>') {
            let ts_str = &after_open[..close];
            if let Some(ms) = parse_timestamp(ts_str) {
                let adj = (ms as i64 - offset_ms).max(0) as u64;
                if let Some(last) = words.last_mut() {
                    last.end_ms = adj.max(last.start_ms + 50);
                }
                cur_start = adj;
            }
            rest = &after_open[close + 1..];
        } else {
            break;
        }
    }

    if !rest.is_empty() {
        clean.push_str(rest);
        words.push(LyricWord {
            text: rest.to_string(),
            start_ms: cur_start,
            end_ms: line_end.max(cur_start + 120),
        });
    }

    if words.is_empty() {
        let fallback = interpolate_words(raw, line_start, line_end);
        return (raw.to_string(), fallback);
    }

    (clean.trim().to_string(), words)
}

fn interpolate_words(text: &str, start_ms: u64, end_ms: u64) -> Vec<LyricWord> {
    let parts: Vec<&str> = text.split_whitespace().collect();
    if parts.is_empty() {
        return Vec::new();
    }
    let total_dur = end_ms.saturating_sub(start_ms).max(300) as f64;
    let weights: Vec<f64> = parts
        .iter()
        .map(|w| {
            let base = w.chars().count().max(1) as f64;
            let punct_bonus = if w.ends_with(',') || w.ends_with('.') || w.ends_with('?') {
                1.5
            } else {
                0.0
            };
            base + punct_bonus
        })
        .collect();
    let sum_w: f64 = weights.iter().sum::<f64>().max(1.0);

    let mut words = Vec::with_capacity(parts.len());
    let mut cursor = start_ms as f64;
    for (i, (&part, &w)) in parts.iter().zip(weights.iter()).enumerate() {
        let slice_ms = (w / sum_w) * total_dur;
        let w_start = cursor.round() as u64;
        let w_end = if i + 1 == parts.len() {
            end_ms
        } else {
            (cursor + slice_ms).round() as u64
        };
        let label = if i + 1 == parts.len() {
            part.to_string()
        } else {
            format!("{part} ")
        };
        words.push(LyricWord {
            text: label,
            start_ms: w_start,
            end_ms: w_end.max(w_start + 40),
        });
        cursor += slice_ms;
    }
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_ttml_word_synced() {
        let sample = r#"
        <tt xmlns="http://www.w3.org/ns/ttml" xmlns:ttm="http://www.w3.org/ns/ttml#metadata">
          <body>
            <div>
              <p begin="00:12.100" end="00:15.500">
                <span begin="00:12.100" end="00:12.900">Uh,</span>
                <span begin="00:13.000" end="00:13.800">uh,</span>
                <span begin="00:14.000" end="00:15.500">yeah</span>
              </p>
              <p begin="00:16.000" end="00:19.000" ttm:role="x-bg">(Good morning)</p>
            </div>
          </body>
        </tt>
        "#;
        let parsed = parse_ttml(sample).unwrap_or_default();
        assert_eq!(parsed.lines.len(), 2);
        assert_eq!(parsed.lines[0].text, "Uh, uh, yeah");
        assert_eq!(parsed.lines[0].words.len(), 3);
        assert_eq!(parsed.lines[0].words[0].start_ms, 12100);
        assert!(parsed.lines[1].is_backing);
    }

    #[test]
    fn test_parse_elrc_word_synced() {
        let sample = "[00:10.00]<00:10.00>Hello <00:10.50>world <00:11.20>today\n[00:13.00]Plain line\n";
        let parsed = parse_lrc(sample).unwrap_or_default();
        assert_eq!(parsed.lines.len(), 2);
        assert_eq!(parsed.lines[0].text, "Hello world today");
        assert_eq!(parsed.lines[0].words.len(), 3);
        assert_eq!(parsed.lines[0].words[0].start_ms, 10_000);
        assert_eq!(parsed.lines[0].words[1].start_ms, 10_500);
        assert_eq!(parsed.lines[0].words[2].start_ms, 11_200);
    }

    #[test]
    fn test_clean_lrc_noise_prefixes_and_metadata() {
        let sample = "\
[ti:Midnight Rain]
[ar:Singer]
[by:ZingMP3]
[00:01.00]Lyrics by Composer
[00:02.00]---
[00:05.00]v1:   Hello   {backing} [00:05.40] world
[00:08.00][bg:] Female: <00:08.10>Sing <00:08.60>loudly
";
        let parsed = parse_lrc(sample).unwrap_or_default();
        assert_eq!(parsed.lines.len(), 2);
        assert_eq!(parsed.lines[0].text, "Hello world");
        assert_eq!(parsed.lines[1].text, "Sing loudly");
        assert_eq!(parsed.lines[1].words.len(), 2);
        assert_eq!(parsed.lines[1].words[0].start_ms, 8100);
    }

    #[test]
    fn test_lyrics_utf16_and_subfolder_lookup() {
        let base = std::env::temp_dir().join("xinced_lyrics_test");
        let _ = fs::remove_dir_all(&base);
        let lyr_dir = base.join("Lyrics");
        let _ = fs::create_dir_all(&lyr_dir);
        let audio = base.join("01 - My Song.flac");
        let _ = fs::write(&audio, b"");

        let lrc_text = "[00:05.00]First line\n[00:09.250]Second line\n";
        let mut bytes = vec![0xFF_u8, 0xFE_u8];
        for u in lrc_text.encode_utf16() {
            bytes.extend_from_slice(&u.to_le_bytes());
        }
        let lrc_file = lyr_dir.join("My Artist - My Song.LRC");
        let _ = fs::write(&lrc_file, bytes);

        let parsed = load_lyrics_for_track_meta(
            &audio.to_string_lossy(),
            Some("My Song"),
            Some("My Artist"),
        )
        .unwrap_or_default();
        assert_eq!(parsed.lines.len(), 2);
        assert_eq!(parsed.lines[0].start_ms, 5000);
        assert_eq!(parsed.lines[1].text, "Second line");

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn test_filter_intro_headers_and_production_credits() {
        let lrc = "\
[00:01.00]Ánh Đêm - Ca Sĩ Demo
[00:03.50]Sáng tác: Nhạc Sĩ A
[00:05.00]Thể hiện: Ca Sĩ Demo · Hòa âm: Studio B
[00:07.00]詞：Yamada / 曲：Tanaka / 編曲：Sato
[00:09.00]Mixed by Engineer X
[00:13.00][00:13.00] v1: <00:13.20>Real <00:13.60>bg: lyric line
[00:18.00]V2: Second verse stays cleanly
";
        let mut parsed = parse_lrc(lrc).unwrap_or_default();
        filter_lyrics_header_and_credits(&mut parsed, Some("Ánh Đêm"), Some("Ca Sĩ Demo"));
        assert_eq!(parsed.lines.len(), 2);
        assert_eq!(parsed.lines[0].text, "Real lyric line");
        assert_eq!(parsed.lines[1].text, "Second verse stays cleanly");
    }
}
