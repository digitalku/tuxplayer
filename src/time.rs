use std::time::Duration;

/// `75 s` → `1:15`, `3725 s` → `1:02:05`.
pub fn format_time(d: Duration) -> String {
    let total = d.as_secs();
    let (h, m, s) = (total / 3600, (total / 60) % 60, total % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// `77 s` → `1m17s`, untuk nama berkas (tanpa titik dua).
pub fn format_time_for_file(d: Duration) -> String {
    let total = d.as_secs();
    let (h, m, s) = (total / 3600, (total / 60) % 60, total % 60);
    if h > 0 {
        format!("{h}h{m:02}m{s:02}s")
    } else {
        format!("{m}m{s:02}s")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_minutes_and_hours() {
        assert_eq!(format_time(Duration::ZERO), "0:00");
        assert_eq!(format_time(Duration::from_secs(75)), "1:15");
        assert_eq!(format_time(Duration::from_millis(754_900)), "12:34");
        assert_eq!(format_time(Duration::from_secs(3725)), "1:02:05");
    }

    #[test]
    fn formats_for_file_names() {
        assert_eq!(format_time_for_file(Duration::ZERO), "0m00s");
        assert_eq!(format_time_for_file(Duration::from_secs(77)), "1m17s");
        assert_eq!(format_time_for_file(Duration::from_secs(3725)), "1h02m05s");
    }
}
