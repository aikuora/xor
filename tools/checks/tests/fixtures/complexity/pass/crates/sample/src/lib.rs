//! Sample crate at the complexity limit.

/// Scores a value against nine thresholds.
#[must_use]
pub fn classify(value: u32) -> u32 {
    let mut score = 0;
    if value > 10 {
        score += 1;
    }
    if value > 20 {
        score += 1;
    }
    if value > 30 {
        score += 1;
    }
    if value > 40 {
        score += 1;
    }
    if value > 50 {
        score += 1;
    }
    if value > 60 {
        score += 1;
    }
    if value > 70 {
        score += 1;
    }
    if value > 80 {
        score += 1;
    }
    if value > 90 {
        score += 1;
    }
    score
}

#[cfg(test)]
mod tests {
    /// Scores a value against twelve thresholds.
    #[must_use]
    pub fn score_widely(value: u32) -> u32 {
        let mut score = 0;
        if value > 10 {
            score += 1;
        }
        if value > 20 {
            score += 1;
        }
        if value > 30 {
            score += 1;
        }
        if value > 40 {
            score += 1;
        }
        if value > 50 {
            score += 1;
        }
        if value > 60 {
            score += 1;
        }
        if value > 70 {
            score += 1;
        }
        if value > 80 {
            score += 1;
        }
        if value > 90 {
            score += 1;
        }
        if value > 100 {
            score += 1;
        }
        if value > 110 {
            score += 1;
        }
        if value > 120 {
            score += 1;
        }
        score
    }

    #[test]
    fn scores_zero_low() {
        assert_eq!(score_widely(0), 0);
    }
}
