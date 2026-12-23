//! What the dashboard shows, computed from the `/api/status` JSON (#31). Pure, so it is tested
//! and mutated on Linux; the Leptos UI (`wb-ui`) only renders it. Labels are Slovak (owner).

use serde::Deserialize;
use serde_json::Value;

/// The parts of the `/api/status` body the dashboard reads. Unknown fields are ignored, so the
/// API can grow without breaking an open page.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct StatusView {
    pub version: String,
    /// "ok", "degraded" or "failed".
    pub state: String,
    /// A reason is a string ("sender_lost") or an object ({"missed_vblanks": 3}).
    pub reasons: Vec<Value>,
    pub uptime_s: u64,
    pub display: DisplayView,
    pub topology: TopologyView,
    pub sender: SenderView,
    pub pacing: PacingView,
    pub warnings: Vec<String>,
    /// Every output of the running preset (#40); the fields above describe the lead one.
    #[serde(default)]
    pub outputs: Vec<OutputView>,
    #[serde(default)]
    pub preset: PresetView,
}

/// The preset on the outputs (#40).
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct PresetView {
    pub running: String,
    pub switching: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct OutputView {
    pub monitor: String,
    pub error: Option<String>,
    pub display: DisplayView,
    /// `None` = a black output.
    pub sender: Option<SenderView>,
    /// Since when it shows a frozen picture (Unix ms, #48).
    #[serde(default)]
    pub frozen_since_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct DisplayView {
    pub specialized: bool,
    pub target_acquired: bool,
    pub width: u32,
    pub height: u32,
    pub hz: f64,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct TopologyView {
    pub matches: bool,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct SenderView {
    pub name: String,
    pub connected: bool,
    pub width: u32,
    pub height: u32,
    pub last_picture_age_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct PacingView {
    pub new: u64,
    pub repeats: u64,
    pub missed_vblanks: u64,
    pub arrival_ms_p50: f64,
    pub arrival_ms_p90: f64,
}

fn state_label(state: &str) -> &'static str {
    match state {
        "ok" => "Stena OK",
        "degraded" => "Stena beží, ale niečo nesedí",
        _ => "Stena nie je na mostíku",
    }
}

fn reason_text(r: &Value) -> String {
    match r {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// The state line: (CSS class, text).
pub fn headline(s: &StatusView) -> (String, String) {
    let mut text = state_label(&s.state).to_string();
    if !s.reasons.is_empty() {
        let reasons: Vec<String> = s.reasons.iter().map(reason_text).collect();
        text.push_str(" — ");
        text.push_str(&reasons.join(", "));
    }
    (s.state.clone(), text)
}

/// What the page says about the running preset: (CSS class, text, why the last wanted one is
/// not running). `None` from an engine without presets.
pub fn preset_line(s: &StatusView) -> Option<(&'static str, String, Option<String>)> {
    let p = &s.preset;
    if p.running.is_empty() {
        return None;
    }
    let all = s.outputs.len();
    let lit = s
        .outputs
        .iter()
        .filter(|o| o.display.target_acquired)
        .count();
    let (class, text) = if p.switching {
        ("degraded", format!("Zapína sa: {}", p.running))
    } else if lit == 0 {
        (
            "failed",
            format!("Zapnutý preset: {}, žiadny výstup nesvieti", p.running),
        )
    } else if lit < all {
        (
            "degraded",
            format!("Beží: {}, svieti {lit} z {all} výstupov", p.running),
        )
    } else {
        ("ok", format!("Beží: {}", p.running))
    };
    Some((class, text, p.error.clone()))
}

/// The mark in the list of presets: (the running preset, CSS class, text).
pub fn preset_mark(s: &StatusView) -> Option<(String, &'static str, &'static str)> {
    let (class, _, _) = preset_line(s)?;
    let (class, text) = match class {
        _ if s.preset.switching => ("warn", "zapína sa"),
        "failed" => ("warn", "nesvieti"),
        _ => ("on", "beží"),
    };
    Some((s.preset.running.clone(), class, text))
}

/// Which outputs show a frozen picture and since when (#48); `None` = none does. `clock` writes
/// a Unix ms as the reader's local time.
pub fn frozen_line(s: &StatusView, clock: impl Fn(u64) -> String) -> Option<String> {
    let frozen = || {
        let since = |(i, o): (usize, &OutputView)| Some((i + 1, o.frozen_since_ms?));
        s.outputs.iter().enumerate().filter_map(since)
    };
    let since = clock(frozen().map(|(_, ms)| ms).min()?);
    let mut text = format!("Obraz je zmrazený od {since}");
    if s.outputs.len() > 1 {
        let numbers: Vec<String> = frozen().map(|(n, _)| n.to_string()).collect();
        text.push_str(&format!(", výstup {}", numbers.join(", ")));
    }
    Some(text)
}

/// "LED0001: 1920×1080 @ 60.000 Hz, Arena - 4K".
fn output_line(o: &OutputView) -> String {
    let d = &o.display;
    let mut text = if d.target_acquired {
        let picture = match &o.sender {
            None => "čierna".to_string(),
            Some(s) if s.connected => s.name.clone(),
            Some(s) => format!("{} chýba", s.name),
        };
        format!(
            "{}: {}×{} @ {:.3} Hz, {picture}",
            o.monitor, d.width, d.height, d.hz
        )
    } else {
        format!("{}: nezískaný", o.monitor)
    };
    if let Some(e) = &o.error {
        text.push_str(&format!(" ({e})"));
    }
    text
}

/// The table, in display order: (label, value). A multi-line value uses `\n`.
pub fn rows(s: &StatusView) -> Vec<(String, String)> {
    let d = &s.display;
    let snd = &s.sender;
    let p = &s.pacing;
    let mut out = vec![
        (
            "Displej",
            if d.target_acquired {
                format!("{}×{} @ {:.3} Hz", d.width, d.height, d.hz)
            } else {
                "nezískaný".to_string()
            },
        ),
        (
            "Mimo desktopu",
            if d.specialized { "áno" } else { "nie" }.to_string(),
        ),
        (
            "Zdroj (Spout)",
            if snd.connected {
                format!("{} — pripojený {}×{}", snd.name, snd.width, snd.height)
            } else {
                format!("{} — chýba", snd.name)
            },
        ),
        (
            "Posledný nový obraz",
            snd.last_picture_age_ms
                .map_or("—".to_string(), |ms| format!("{ms} ms")),
        ),
        (
            "Nové / opakované (10 s)",
            format!("{} / {}", p.new, p.repeats),
        ),
        ("Zmeškané vblanky (10 s)", p.missed_vblanks.to_string()),
        (
            "Príchod p50 / p90",
            format!("{:.1} / {:.1} ms", p.arrival_ms_p50, p.arrival_ms_p90),
        ),
        (
            "Surround",
            if s.topology.matches {
                "podľa definície"
            } else {
                "nezhoduje sa"
            }
            .to_string(),
        ),
        ("Beží", format!("{} s", s.uptime_s)),
    ];
    // One output is described by the rows above.
    if s.outputs.len() > 1 {
        let lines: Vec<String> = s
            .outputs
            .iter()
            .enumerate()
            .map(|(i, o)| format!("{}. {}", i + 1, output_line(o)))
            .collect();
        out.push(("Výstupy", lines.join("\n")));
    }
    if !s.warnings.is_empty() {
        out.push(("Upozornenia", s.warnings.join("\n")));
    }
    out.into_iter().map(|(l, v)| (l.to_string(), v)).collect()
}
