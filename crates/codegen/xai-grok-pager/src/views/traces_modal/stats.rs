//! Text charts the board's inspector (and the deck, later) draw: duration bars and a context sparkline.

const EIGHTHS: [char; 8] = ['▏', '▎', '▍', '▌', '▋', '▊', '▉', '█'];
const SPARK: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];

/// A bar `width` cells wide at most, `ms` against the longest call `max_ms`; `*` follows the slowest.
pub(crate) fn duration_bar(ms: Option<i64>, max_ms: i64, width: usize) -> String {
    let Some(ms) = ms.filter(|m| *m > 0) else { return " ".repeat(width) };
    let max = max_ms.max(1);
    let eighths = ((ms as f64 / max as f64) * (width.saturating_sub(1) * 8) as f64).round() as usize;
    let eighths = eighths.max(1);
    let (full, part) = (eighths / 8, eighths % 8);
    let mut out = "█".repeat(full);
    if part > 0 {
        out.push(EIGHTHS[part - 1]);
    }
    if ms == max_ms {
        out.push('*');
    }
    let used = out.chars().count();
    out.push_str(&" ".repeat(width.saturating_sub(used)));
    out
}

/// One cell per bucket: the values are cut into `width` buckets (their mean), each scaled to the range seen.
pub(crate) fn sparkline(values: &[i64], width: usize) -> String {
    if values.is_empty() || width == 0 {
        return String::new();
    }
    let buckets = width.min(values.len());
    let means: Vec<f64> = (0..buckets)
        .map(|b| {
            let (lo, hi) = (b * values.len() / buckets, ((b + 1) * values.len() / buckets).max(b * values.len() / buckets + 1));
            let slice = &values[lo..hi.min(values.len())];
            slice.iter().sum::<i64>() as f64 / slice.len() as f64
        })
        .collect();
    let (min, max) = means.iter().fold((f64::MAX, f64::MIN), |(lo, hi), v| (lo.min(*v), hi.max(*v)));
    means
        .iter()
        .map(|v| {
            let t = if max > min { (v - min) / (max - min) } else { 0.5 };
            SPARK[((t * 7.0).round() as usize).min(7)]
        })
        .collect()
}

/// `1.2s`, `340ms`, `2m05s`.
pub(crate) fn fmt_ms(ms: i64) -> String {
    match ms {
        ..1000 => format!("{ms}ms"),
        1000..60_000 => format!("{:.1}s", ms as f64 / 1000.0),
        _ => format!("{}m{:02}s", ms / 60_000, (ms / 1000) % 60),
    }
}

/// `132k`, `1.4M`.
pub(crate) fn fmt_tokens(n: i64) -> String {
    match n {
        ..1000 => n.to_string(),
        1000..1_000_000 => format!("{}k", n / 1000),
        _ => format!("{:.1}M", n as f64 / 1_000_000.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_longest_call_fills_the_bar_and_carries_a_star() {
        let full = duration_bar(Some(1000), 1000, 10);
        assert!(full.starts_with("█████████") && full.contains('*'), "{full:?}");
        assert_eq!(full.chars().count(), 10);
        let half = duration_bar(Some(500), 1000, 10);
        assert!(!half.contains('*'));
        assert!(half.matches('█').count() < full.matches('█').count());
    }

    #[test]
    fn a_call_without_a_duration_draws_blank() {
        assert_eq!(duration_bar(None, 1000, 6), "      ");
    }

    #[test]
    fn a_sparkline_rises_with_its_values() {
        let s = sparkline(&[1, 2, 3, 4, 5, 6, 7, 8], 8);
        assert_eq!(s.chars().next(), Some('▁'));
        assert_eq!(s.chars().last(), Some('█'));
        assert_eq!(sparkline(&[1, 2, 3, 4, 5, 6, 7, 8], 4).chars().count(), 4);
        assert_eq!(sparkline(&[], 4), "");
    }

    #[test]
    fn durations_and_tokens_read_short() {
        assert_eq!(fmt_ms(340), "340ms");
        assert_eq!(fmt_ms(1200), "1.2s");
        assert_eq!(fmt_ms(125_000), "2m05s");
        assert_eq!(fmt_tokens(132_400), "132k");
    }
}
