use chrono::{DateTime, Utc};
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

pub fn relative_time(t: DateTime<Utc>, now: DateTime<Utc>) -> String {
    let secs = (now - t).num_seconds();
    if secs < 45 {
        return "just now".to_string();
    }
    let mins = secs / 60;
    if mins < 60 {
        return format!("{}m ago", mins.max(1));
    }
    let hours = mins / 60;
    if hours < 24 {
        return format!("{hours}h ago");
    }
    let days = hours / 24;
    if days < 30 {
        return format!("{days}d ago");
    }
    if days < 365 {
        return format!("{}mo ago", days / 30);
    }
    format!("{}y ago", days / 365)
}

/// Truncates to at most `max` terminal columns, adding `…` when something was cut.
pub fn truncate(s: &str, max: usize) -> String {
    if s.width() <= max {
        return s.to_string();
    }
    if max == 0 {
        return String::new();
    }
    let mut out = String::new();
    let mut w = 0;
    for c in s.chars() {
        let cw = c.width().unwrap_or(0);
        if w + cw + 1 > max {
            break;
        }
        out.push(c);
        w += cw;
    }
    out.push('…');
    out
}

pub fn spans_width(spans: &[Span<'_>]) -> usize {
    spans.iter().map(|s| s.content.width()).sum()
}

fn truncate_spans(spans: Vec<Span<'static>>, max: usize) -> Vec<Span<'static>> {
    if spans_width(&spans) <= max {
        return spans;
    }
    let mut out = Vec::new();
    let mut used = 0;
    for span in spans {
        let w = span.content.width();
        if used + w <= max.saturating_sub(1) {
            used += w;
            out.push(span);
        } else {
            let room = max.saturating_sub(used);
            let cut = truncate(&span.content, room);
            out.push(Span::styled(cut, span.style));
            return out;
        }
    }
    out
}

/// Left-aligned and right-aligned spans on one line of `width` columns. The right side is kept
/// intact; the left side is truncated to make room.
pub fn split_line(
    left: Vec<Span<'static>>,
    right: Vec<Span<'static>>,
    width: usize,
) -> Line<'static> {
    let rw = spans_width(&right);
    let avail = width.saturating_sub(rw + usize::from(rw > 0));
    let mut left = truncate_spans(left, avail);
    let lw = spans_width(&left);
    if rw > 0 && lw + rw <= width {
        left.push(Span::raw(" ".repeat(width - lw - rw)));
        left.extend(right);
    }
    Line::from(left)
}

pub fn centered_rect(width: u16, height: u16, area: Rect) -> Rect {
    let w = width.min(area.width);
    let h = height.min(area.height);
    Rect {
        x: area.x + (area.width - w) / 2,
        y: area.y + (area.height - h) / 2,
        width: w,
        height: h,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;

    fn text(l: &Line<'_>) -> String {
        l.spans.iter().map(|s| s.content.as_ref()).collect()
    }

    #[test]
    fn relative_time_buckets() {
        let now = Utc::now();
        assert_eq!(relative_time(now - Duration::seconds(5), now), "just now");
        assert_eq!(relative_time(now - Duration::minutes(3), now), "3m ago");
        assert_eq!(relative_time(now - Duration::hours(5), now), "5h ago");
        assert_eq!(relative_time(now - Duration::days(2), now), "2d ago");
        assert_eq!(relative_time(now - Duration::days(65), now), "2mo ago");
        assert_eq!(relative_time(now - Duration::days(800), now), "2y ago");
        assert_eq!(relative_time(now + Duration::hours(1), now), "just now");
    }

    #[test]
    fn truncate_respects_width_and_wide_chars() {
        assert_eq!(truncate("hello", 10), "hello");
        assert_eq!(truncate("hello world", 6), "hello…");
        assert_eq!(truncate("日本語です", 5), "日本…");
        assert_eq!(truncate("abc", 0), "");
    }

    #[test]
    fn split_line_aligns_right_and_truncates_left() {
        let l = split_line(vec![Span::raw("title")], vec![Span::raw("3m")], 12);
        assert_eq!(text(&l), "title     3m");
        let l = split_line(
            vec![Span::raw("a very long title")],
            vec![Span::raw("3m")],
            12,
        );
        assert_eq!(text(&l).width(), 12);
        assert!(text(&l).ends_with(" 3m") || text(&l).ends_with("…3m") || text(&l).ends_with("3m"));
        assert!(text(&l).contains('…'));
    }

    #[test]
    fn centered_rect_is_clamped() {
        let r = centered_rect(100, 100, Rect::new(0, 0, 40, 20));
        assert_eq!((r.width, r.height), (40, 20));
        let r = centered_rect(20, 10, Rect::new(0, 0, 40, 20));
        assert_eq!((r.x, r.y), (10, 5));
    }
}
