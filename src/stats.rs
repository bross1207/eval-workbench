//! The small amount of statistics an eval needs: how sure a pass rate is,
//! and how much two graders agree beyond what chance would give.

/// A share with the range the true value plausibly lies in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Interval {
    pub value: f64,
    pub low: f64,
    pub high: f64,
    pub n: usize,
}

impl Interval {
    /// The Wilson score interval at 95% for `hits` out of `n`.
    ///
    /// With 28 of 32 cases passing, the pass rate is 87.5%, but a different
    /// 32 questions could easily have given 75% or 95%. This is that range.
    /// It is the usual choice for small samples because, unlike the simple
    /// "plus or minus" formula, it never leaves 0..1 and still means
    /// something at 0% or 100%.
    pub fn wilson(hits: usize, n: usize) -> Interval {
        if n == 0 {
            return Interval { value: 0.0, low: 0.0, high: 1.0, n };
        }
        const Z: f64 = 1.959964; // 95%
        let (n_f, p) = (n as f64, hits as f64 / n as f64);
        let denominator = 1.0 + Z * Z / n_f;
        let centre = (p + Z * Z / (2.0 * n_f)) / denominator;
        let half = Z * (p * (1.0 - p) / n_f + Z * Z / (4.0 * n_f * n_f)).sqrt() / denominator;
        Interval { value: p, low: (centre - half).max(0.0), high: (centre + half).min(1.0), n }
    }

    /// "87.5% (72–95%)".
    pub fn text(&self) -> String {
        if self.n == 0 {
            return "–".into();
        }
        format!("{:.1}% ({:.0}–{:.0}%)", self.value * 100.0, self.low * 100.0, self.high * 100.0)
    }

    /// Could the two shares be the same underlying rate? True when the ranges overlap.
    pub fn overlaps(&self, other: &Interval) -> bool {
        self.low <= other.high && other.low <= self.high
    }
}

/// Two graders' pass/fail verdicts on the same answers: a person and the eval.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Confusion {
    pub both_pass: usize,
    pub both_fail: usize,
    /// The eval passed what the person failed.
    pub eval_lenient: usize,
    /// The eval failed what the person passed.
    pub eval_strict: usize,
}

impl Confusion {
    pub fn add(&mut self, person_passed: bool, eval_passed: bool) {
        match (person_passed, eval_passed) {
            (true, true) => self.both_pass += 1,
            (false, false) => self.both_fail += 1,
            (false, true) => self.eval_lenient += 1,
            (true, false) => self.eval_strict += 1,
        }
    }

    pub fn total(&self) -> usize {
        self.both_pass + self.both_fail + self.eval_lenient + self.eval_strict
    }

    pub fn agreed(&self) -> usize {
        self.both_pass + self.both_fail
    }

    pub fn agreement(&self) -> Interval {
        Interval::wilson(self.agreed(), self.total())
    }

    /// Cohen's kappa: agreement beyond what chance alone would produce.
    ///
    /// If both graders pass 90% of answers, they agree 82% of the time by
    /// luck. Kappa rescales so that 0 is "no better than that luck" and 1 is
    /// perfect. None when it is undefined: no cases, or both graders gave
    /// every answer the same verdict (nothing to tell apart).
    pub fn kappa(&self) -> Option<f64> {
        let n = self.total() as f64;
        if n == 0.0 {
            return None;
        }
        let observed = self.agreed() as f64 / n;
        let person_pass = (self.both_pass + self.eval_strict) as f64 / n;
        let eval_pass = (self.both_pass + self.eval_lenient) as f64 / n;
        let by_chance = person_pass * eval_pass + (1.0 - person_pass) * (1.0 - eval_pass);
        if (1.0 - by_chance).abs() < 1e-12 {
            return None;
        }
        Some((observed - by_chance) / (1.0 - by_chance))
    }

    /// The conventional words for a kappa value (Landis and Koch).
    pub fn kappa_words(kappa: f64) -> &'static str {
        match kappa {
            k if k < 0.0 => "worse than chance",
            k if k < 0.21 => "slight",
            k if k < 0.41 => "fair",
            k if k < 0.61 => "moderate",
            k if k < 0.81 => "substantial",
            _ => "almost perfect",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wilson_matches_known_values() {
        // 28 of 32: 0.875, interval about 0.719 to 0.950.
        let rate = Interval::wilson(28, 32);
        assert!((rate.value - 0.875).abs() < 1e-12);
        assert!((rate.low - 0.7193).abs() < 5e-4, "{}", rate.low);
        assert!((rate.high - 0.9503).abs() < 5e-4, "{}", rate.high);
        assert_eq!(rate.text(), "87.5% (72–95%)");
        // 100% of a small sample is still uncertain, and stays inside 0..1.
        let all = Interval::wilson(10, 10);
        assert!(all.high > 0.9999 && all.low > 0.69 && all.low < 0.73);
        assert_eq!(Interval::wilson(0, 0).text(), "–");
    }

    #[test]
    fn overlap_says_when_a_difference_may_be_noise() {
        assert!(Interval::wilson(28, 32).overlaps(&Interval::wilson(30, 32)));
        assert!(!Interval::wilson(10, 100).overlaps(&Interval::wilson(60, 100)));
    }

    #[test]
    fn kappa_discounts_agreement_by_chance() {
        // 20 answers: both pass 9, both fail 7, 2 too lenient, 2 too strict.
        let c = Confusion { both_pass: 9, both_fail: 7, eval_lenient: 2, eval_strict: 2 };
        assert_eq!((c.total(), c.agreed()), (20, 16));
        // observed 0.8; each grader passes 11/20; chance = 0.55² + 0.45² = 0.505.
        assert!((c.kappa().unwrap() - (0.8 - 0.505) / (1.0 - 0.505)).abs() < 1e-12);
        assert_eq!(Confusion::kappa_words(c.kappa().unwrap()), "moderate");
        // High raw agreement can hide a useless grader: the eval passes everything.
        let lazy = Confusion { both_pass: 18, both_fail: 0, eval_lenient: 2, eval_strict: 0 };
        assert!((lazy.agreement().value - 0.9).abs() < 1e-12);
        assert!(lazy.kappa().unwrap().abs() < 1e-9, "90% agreement, kappa 0");
        assert_eq!(Confusion { both_pass: 5, ..Default::default() }.kappa(), None);
        assert_eq!(Confusion::default().kappa(), None);
    }

    #[test]
    fn adding_verdicts_fills_the_right_cell() {
        let mut c = Confusion::default();
        for (person, eval) in [(true, true), (false, false), (false, true), (true, false), (false, true)] {
            c.add(person, eval);
        }
        assert_eq!(c, Confusion { both_pass: 1, both_fail: 1, eval_lenient: 2, eval_strict: 1 });
    }
}
