//! Metering's rules, without I/O: which meters and kinds exist, and the quantities a model call's
//! usage counts.

use protocol::Usage;

/// What a quantity counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Meter {
    /// A model's tokens, as its provider reported them.
    ModelTokens,
}

impl Meter {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ModelTokens => "model_tokens",
        }
    }
}

/// A kind of a model's tokens. Input counts every token the model read, cache reads and writes
/// included, and output every token it wrote, reasoning included; the other three are parts of
/// those.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenKind {
    Input,
    Output,
    CacheRead,
    CacheWrite,
    Reasoning,
}

impl TokenKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Input => "input",
            Self::Output => "output",
            Self::CacheRead => "cache_read",
            Self::CacheWrite => "cache_write",
            Self::Reasoning => "reasoning",
        }
    }
}

/// One quantity of one meter and kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Quantity {
    pub meter: Meter,
    pub kind: TokenKind,
    pub count: u32,
}

/// The quantities a model call's `usage` counts, one per kind it reports: a kind it does not
/// report, or reports as none, counts nothing, so no quantity is ever a zero standing for one.
pub fn model_tokens(usage: &Usage) -> Vec<Quantity> {
    [
        (TokenKind::Input, usage.input_tokens),
        (TokenKind::Output, usage.output_tokens),
        (TokenKind::CacheRead, usage.cached_input_tokens),
        (TokenKind::CacheWrite, usage.cache_creation_input_tokens),
        (TokenKind::Reasoning, usage.reasoning_tokens),
    ]
    .into_iter()
    .filter_map(|(kind, reported)| {
        reported
            .filter(|quantity| *quantity > 0)
            .map(|quantity| Quantity {
                meter: Meter::ModelTokens,
                kind,
                count: quantity,
            })
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counted(usage: &Usage) -> Vec<(&'static str, u32)> {
        model_tokens(usage)
            .into_iter()
            .map(|each| (each.kind.as_str(), each.count))
            .collect()
    }

    #[test]
    fn an_anthropic_call_meters_its_input_with_cache_reads_and_writes_inside() {
        // 100 new tokens, 900 read from the cache and 50 written to it, as rig reports them.
        let usage = Usage {
            input_tokens: Some(1050),
            cached_input_tokens: Some(900),
            cache_creation_input_tokens: Some(50),
            ..Usage::default()
        };
        assert_eq!(
            counted(&usage),
            [("input", 1050), ("cache_read", 900), ("cache_write", 50)]
        );
    }

    #[test]
    fn an_openai_call_meters_its_output_with_reasoning_inside_and_no_cache_write() {
        let usage = Usage {
            input_tokens: Some(1000),
            output_tokens: Some(300),
            cached_input_tokens: Some(900),
            cache_creation_input_tokens: Some(0),
            reasoning_tokens: Some(200),
        };
        assert_eq!(
            counted(&usage),
            [
                ("input", 1000),
                ("output", 300),
                ("cache_read", 900),
                ("reasoning", 200)
            ]
        );
    }

    #[test]
    fn a_call_that_reported_nothing_meters_nothing() {
        let zero = Usage {
            input_tokens: Some(0),
            output_tokens: Some(0),
            ..Usage::default()
        };
        assert_eq!(counted(&Usage::default()), Vec::new());
        assert_eq!(counted(&zero), Vec::new());
        assert_eq!(Meter::ModelTokens.as_str(), "model_tokens");
    }
}
