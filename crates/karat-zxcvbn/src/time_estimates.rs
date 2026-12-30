//! Port `zxcvbn/time_estimates.py` (zxcvbn-python 4.5.0).

use crate::decimal::Dec;
use crate::pyval::Num;
use std::cmp::Ordering;

/// The four scenarios of `estimate_attack_times` (dict order) and their guesses per second (float).
pub const SCENARIOS: [(&str, f64); 4] = [
    ("online_throttling_100_per_hour", 100.0 / 3600.0),
    ("online_no_throttling_10_per_second", 10.0),
    ("offline_slow_hashing_1e4_per_second", 1e4),
    ("offline_fast_hashing_1e10_per_second", 1e10),
];

/// `estimate_attack_times(guesses)`: `Decimal(guesses) / float_to_decimal(rate)` per scenario, its text, and the score.
pub(crate) fn estimate_attack_times(guesses: &Num) -> ([Dec; 4], [String; 4], u8) {
    let g = guesses.to_dec();
    let seconds = SCENARIOS.map(|(_, rate)| g.div(&Dec::from_f64(rate)));
    let display = [
        display_time(&seconds[0]),
        display_time(&seconds[1]),
        display_time(&seconds[2]),
        display_time(&seconds[3]),
    ];
    (seconds, display, guesses_to_score(&g))
}

/// `guesses_to_score`: thresholds `1e3 + 5`, `1e6 + 5`, `1e8 + 5`, `1e10 + 5` (exact Decimal vs float comparison).
pub(crate) fn guesses_to_score(g: &Dec) -> u8 {
    let lt = |v: u64| g.cmp_value(&Dec::from_u64(v)) == Ordering::Less;
    if lt(1_005) {
        0
    } else if lt(1_000_005) {
        1
    } else if lt(100_000_005) {
        2
    } else if lt(10_000_000_005) {
        3
    } else {
        4
    }
}

/// `display_time(seconds)`.
pub(crate) fn display_time(seconds: &Dec) -> String {
    const MINUTE: u64 = 60;
    const HOUR: u64 = MINUTE * 60;
    const DAY: u64 = HOUR * 24;
    const MONTH: u64 = DAY * 31;
    const YEAR: u64 = MONTH * 12;
    const CENTURY: u64 = YEAR * 100;
    let lt = |v: u64| seconds.cmp_value(&Dec::from_u64(v)) == Ordering::Less;
    let per = |unit: u64| seconds.div(&Dec::from_u64(unit)).round_half_even();
    let (num, unit) = if lt(1) {
        return "less than a second".into();
    } else if lt(MINUTE) {
        (seconds.round_half_even(), "second")
    } else if lt(HOUR) {
        (per(MINUTE), "minute")
    } else if lt(DAY) {
        (per(HOUR), "hour")
    } else if lt(MONTH) {
        (per(DAY), "day")
    } else if lt(YEAR) {
        (per(MONTH), "month")
    } else if lt(CENTURY) {
        (per(YEAR), "year")
    } else {
        return "centuries".into();
    };
    // `if display_num and display_num != 1: display_str += 's'`
    if num != 0 && num != 1 {
        format!("{num} {unit}s")
    } else {
        format!("{num} {unit}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Oracle example of `docs/m5/auth.md` 3.2 (`admin`, guesses 716).
    #[test]
    fn admin_time() {
        let (secs, display, score) = estimate_attack_times(&Num::Dec(Dec::from_u64(716)));
        let f: Vec<f64> = secs.iter().map(Dec::to_f64).collect();
        assert_eq!(f, vec![25776.0, 71.6, 0.0716, 7.16e-08]);
        assert_eq!(
            display,
            [
                "7 hours",
                "1 minute",
                "less than a second",
                "less than a second"
            ]
        );
        assert_eq!(score, 0);
    }
}
