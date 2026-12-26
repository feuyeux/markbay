use super::*;

const AVATAR_PALETTE: [&str; 10] = [
    "#3563eb", "#0d7d6c", "#b45f1c", "#634cd8", "#1d7a55", "#b03d69", "#2a6f97", "#8a5a19",
    "#475569", "#b5443a",
];

fn hash_seed(seed: &str) -> usize {
    let mut hash: u32 = 2166136261;
    for ch in seed.chars() {
        hash ^= ch as u32;
        hash = hash.wrapping_mul(16777619);
    }
    hash as usize
}

pub fn account_color(seed: &str) -> &'static str {
    AVATAR_PALETTE[hash_seed(seed) % AVATAR_PALETTE.len()]
}

pub fn avatar_initial(name: &str) -> String {
    name.chars()
        .find(|c| !c.is_whitespace())
        .map(|c| c.to_uppercase().collect::<String>())
        .unwrap_or_else(|| "?".to_string())
}

/// Display name for an account: browser account name, else the profile name,
/// else "本地账号".
pub fn account_display_name(info: &AccountInfo) -> String {
    if let Some(name) = info.account_name.as_deref() {
        let trimmed = name.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    let profile = info.profile_name.trim();
    if profile.is_empty() {
        "本地账号".to_string()
    } else {
        profile.to_string()
    }
}

pub fn account_label(info: &AccountInfo) -> String {
    format!("{} · {}", info.browser.label(), account_display_name(info))
}

pub fn account_subtitle(info: &AccountInfo) -> String {
    let browser = info.browser.label();
    if let Some(email) = info.email.as_deref() {
        let trimmed = email.trim();
        if !trimmed.is_empty() {
            return format!("{browser} · {trimmed}");
        }
    }
    if info.signed_in {
        format!("{browser} · 已登录")
    } else {
        format!("{browser} · 本地账号")
    }
}

pub fn account_email(info: &AccountInfo) -> String {
    info.email.clone().unwrap_or_default()
}

/// Offline domain badge: concise 1-3 character brand monogram + semantic CSS tone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SiteBadge {
    pub label: String,
    pub tone: &'static str,
}

pub fn site_badge(url: &str) -> SiteBadge {
    let host = ops::host_of(url).to_lowercase();
    if host.is_empty() {
        return SiteBadge {
            label: "?".to_string(),
            tone: "tone-slate",
        };
    }

    // Known domain brand recognition (100% offline).
    let known: Option<(&str, &'static str)> =
        if host == "github.com" || host.ends_with(".github.io") || host == "gist.github.com" {
            Some(("GH", "tone-slate"))
        } else if host == "developer.mozilla.org" || host == "mdn.dev" {
            Some(("MD", "tone-indigo"))
        } else if host.contains("typescriptlang.org") {
            Some(("TS", "tone-sky"))
        } else if host == "react.dev" || host == "reactjs.org" {
            Some(("Re", "tone-cyan"))
        } else if host.contains("rust-lang.org") || host == "crates.io" || host == "docs.rs" {
            Some(("Rs", "tone-orange"))
        } else if host.contains("dioxuslabs.com") {
            Some(("Dx", "tone-teal"))
        } else if host == "tokio.rs" {
            Some(("Tk", "tone-emerald"))
        } else if host.contains("css-tricks.com") {
            Some(("CS", "tone-amber"))
        } else if host.contains("stackoverflow.com") {
            Some(("SO", "tone-orange"))
        } else if host == "youtube.com" || host == "youtu.be" {
            Some(("YT", "tone-rose"))
        } else if host.contains("bilibili.com") {
            Some(("B", "tone-sky"))
        } else if host.contains("zhihu.com") {
            Some(("知", "tone-sky"))
        } else if host.contains("figma.com") {
            Some(("Fg", "tone-violet"))
        } else if host.contains("notion.so") || host.contains("notion.site") {
            Some(("No", "tone-slate"))
        } else if host.contains("linear.app") {
            Some(("Ln", "tone-indigo"))
        } else if host == "x.com" || host == "twitter.com" {
            Some(("X", "tone-slate"))
        } else if host.contains("reddit.com") {
            Some(("Rd", "tone-orange"))
        } else if host.contains("wikipedia.org") {
            Some(("Wi", "tone-slate"))
        } else if host.contains("dribbble.com") {
            Some(("Dr", "tone-rose"))
        } else if host.contains("awwwards.com") {
            Some(("Aw", "tone-violet"))
        } else if host.contains("mobbin.com") {
            Some(("Mb", "tone-indigo"))
        } else if host.contains("sspai.com") {
            Some(("派", "tone-rose"))
        } else if host.contains("feishu.cn") || host.contains("larksuite.com") {
            Some(("飞", "tone-sky"))
        } else if host.contains("openai.com") || host.contains("chatgpt.com") {
            Some(("AI", "tone-emerald"))
        } else if host.contains("anthropic.com") || host.contains("claude.ai") {
            Some(("Cl", "tone-amber"))
        } else if host.contains("npmjs.com") {
            Some(("np", "tone-rose"))
        } else if host.contains("vercel.com") {
            Some(("Vc", "tone-slate"))
        } else if host.contains("cloudflare.com") {
            Some(("CF", "tone-orange"))
        } else if host.contains("google.com") || host.contains("google.dev") {
            Some(("Go", "tone-indigo"))
        } else if host.contains("microsoft.com") || host.contains("learn.microsoft.com") {
            Some(("MS", "tone-sky"))
        } else if host.contains("apple.com") {
            Some(("Ap", "tone-slate"))
        } else if host.contains("juejin.cn") {
            Some(("掘", "tone-sky"))
        } else if host.contains("v2ex.com") {
            Some(("V2", "tone-slate"))
        } else if host.contains("hackernews") || host == "news.ycombinator.com" {
            Some(("HN", "tone-orange"))
        } else {
            None
        };

    if let Some((label, tone)) = known {
        return SiteBadge {
            label: label.to_string(),
            tone,
        };
    }

    // Fallback: derive crisp 2-character domain monogram from primary label.
    let parts: Vec<&str> = host.split('.').filter(|s| !s.is_empty()).collect();
    let skip_prefix = [
        "www", "m", "docs", "doc", "blog", "app", "dev", "en", "zh", "cn", "api", "portal",
    ];
    let core = if parts.len() >= 2 && skip_prefix.contains(&parts[0]) {
        parts[1]
    } else {
        parts.first().copied().unwrap_or(host.as_str())
    };

    let hyphen_parts: Vec<&str> = core.split(['-', '_']).filter(|s| !s.is_empty()).collect();
    let label = if hyphen_parts.len() >= 2 {
        let a = hyphen_parts[0].chars().find(|c| c.is_alphanumeric());
        let b = hyphen_parts[1].chars().find(|c| c.is_alphanumeric());
        match (a, b) {
            (Some(c1), Some(c2)) => format!("{}{}", c1.to_uppercase(), c2.to_uppercase()),
            (Some(c1), None) => c1.to_uppercase().collect(),
            _ => "?".to_string(),
        }
    } else {
        let mut chars = core.chars().filter(|c| c.is_alphanumeric());
        match (chars.next(), chars.next()) {
            (Some(c1), Some(c2)) => format!("{}{}", c1.to_uppercase(), c2.to_lowercase()),
            (Some(c1), None) => c1.to_uppercase().collect(),
            _ => "?".to_string(),
        }
    };

    const TONES: [&str; 8] = [
        "tone-indigo",
        "tone-teal",
        "tone-amber",
        "tone-violet",
        "tone-emerald",
        "tone-rose",
        "tone-sky",
        "tone-orange",
    ];
    SiteBadge {
        label,
        tone: TONES[hash_seed(&host) % TONES.len()],
    }
}

/// Split `text` into `(segment, is_highlighted)` pairs for case-insensitive
/// multi-token search highlighting (Unicode-safe).
pub fn highlight_segments(text: &str, query: &str) -> Vec<(String, bool)> {
    let tokens: Vec<String> = query
        .split_whitespace()
        .map(|t| t.to_lowercase())
        .filter(|t| !t.is_empty())
        .collect();
    if tokens.is_empty() || text.is_empty() {
        return vec![(text.to_string(), false)];
    }

    let chars: Vec<char> = text.chars().collect();
    let lower_chars: Vec<char> = chars.iter().flat_map(|c| c.to_lowercase()).collect();
    // Only highlight via direct char index when lowercase preserves length (true
    // for all ASCII & CJK and almost all Unicode; safe fallback otherwise).
    if lower_chars.len() != chars.len() {
        return vec![(text.to_string(), false)];
    }

    let mut marks = vec![false; chars.len()];
    for token in &tokens {
        let needle: Vec<char> = token.chars().collect();
        if needle.is_empty() || needle.len() > lower_chars.len() {
            continue;
        }
        for i in 0..=(lower_chars.len() - needle.len()) {
            if lower_chars[i..i + needle.len()] == needle[..] {
                for m in &mut marks[i..i + needle.len()] {
                    *m = true;
                }
            }
        }
    }

    let mut out: Vec<(String, bool)> = Vec::new();
    let mut start = 0usize;
    while start < chars.len() {
        let cur = marks[start];
        let mut end = start + 1;
        while end < chars.len() && marks[end] == cur {
            end += 1;
        }
        let seg: String = chars[start..end].iter().collect();
        out.push((seg, cur));
        start = end;
    }
    out
}

/// Convert Chromium's microseconds-since-1601-01-01 timestamp into `YYYY-MM-DD`.
pub fn format_chromium_date(raw: Option<&str>) -> Option<String> {
    let micros: i64 = raw?.trim().parse().ok()?;
    if micros <= 0 {
        return None;
    }
    const WINDOWS_TO_UNIX_SECS: i64 = 11_644_473_600;
    let unix_secs = (micros / 1_000_000) - WINDOWS_TO_UNIX_SECS;
    if !(946_684_800..=4_102_444_800).contains(&unix_secs) {
        // Outside 2000-01-01 .. 2100-01-01: omit synthetic/invalid dates.
        return None;
    }
    // Howard Hinnant's civil_from_days algorithm (UTC).
    let z = unix_secs.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    Some(format!("{year:04}-{m:02}-{d:02}"))
}
