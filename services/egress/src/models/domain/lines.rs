//! The lines a model call is answered with, in the order the provider said them, with the key
//! struck from every one, in every form `calls` strikes a credential in. A form may come split
//! across pieces of text, so the text's last bytes wait, as many as the longest form but one, until
//! more text, a choice or the end shows whether a form runs past them; a choice that comes while
//! text waits waits behind it, so the order holds. The answer kept as the outcome is the text and
//! the choices exactly as the lines told them, and the provider's replay, struck too.

use std::collections::VecDeque;

use protocol::{Choice, ModelAnswer, ModelLine, TextPiece};
use serde_json::{Map, Value};

use super::Ended;
use super::Said;
use crate::calls::credential_forms;

/// The most text waits for what follows, in bytes: past it, a key so long that its forms outgrow
/// it is still struck where it comes whole, but may pass split between two lines.
const MAX_WAITING: usize = 64 * 1024;

/// What replaces the key wherever it appears.
const STRUCK: &str = "[credential]";

/// The lines of one call, struck of one key.
#[derive(Debug)]
pub struct Lines {
    forms: Vec<String>,
    /// How many of the text's last bytes wait for what follows.
    held: usize,
    /// The text not yet told.
    waiting: String,
    /// Each choice not yet told, after how many bytes of the waiting text it came.
    choices: VecDeque<(usize, Choice)>,
    /// The text told so far.
    told: String,
    /// The choices told so far.
    chosen: Vec<Choice>,
}

impl Lines {
    /// The lines of a call that carried `key`.
    #[must_use]
    pub fn new(key: &str) -> Self {
        let forms = credential_forms(key);
        let longest = forms.iter().map(String::len).max().unwrap_or(0);
        Self {
            forms,
            held: longest.saturating_sub(1).min(MAX_WAITING),
            waiting: String::new(),
            choices: VecDeque::new(),
            told: String::new(),
            chosen: Vec::new(),
        }
    }

    /// Takes what the provider said, and gives the lines now safe to tell.
    pub fn said(&mut self, said: Said) -> Vec<ModelLine> {
        match said {
            Said::Text(text) => self.waiting.push_str(&text),
            Said::Choice(choice) => {
                let struck = Choice {
                    id: self.strike(&choice.id),
                    tool: self.strike(&choice.tool),
                    input: self.strike_value(choice.input),
                };
                self.choices.push_back((self.waiting.len(), struck));
            }
        }
        self.release(false)
    }

    /// Every line still waiting, and the answer as it is kept: the text and the choices the lines
    /// told, with `ended`'s replay struck.
    pub fn answered(&mut self, ended: Ended) -> (Vec<ModelLine>, ModelAnswer) {
        let lines = self.release(true);
        let answer = ModelAnswer {
            text: self.told.clone(),
            choices: self.chosen.clone(),
            replay: self.strike_value(ended.replay),
            finish: ended.finish,
            usage: ended.usage,
        };
        (lines, answer)
    }

    /// Every line still waiting, before the call's failure.
    pub fn failed(&mut self) -> Vec<ModelLine> {
        self.release(true)
    }

    /// The lines safe to tell: the waiting text up to where it may be cut, every choice that came
    /// before that point in its place, and the rest kept; all of it at the `last`.
    fn release(&mut self, last: bool) -> Vec<ModelLine> {
        let covered = covered(&self.forms, &self.waiting);
        let cut = if last {
            self.waiting.len()
        } else {
            self.cut(&covered)
        };
        let mut lines = Vec::new();
        let mut start = 0;
        while let Some((at, _)) = self.choices.front() {
            // A choice inside a form waits until the form's end, so the form stays one line.
            let at = covered
                .iter()
                .find(|(from, to)| from < at && at < to)
                .map_or(*at, |(_, to)| *to);
            if at > cut {
                break;
            }
            let Some((_, choice)) = self.choices.pop_front() else {
                break;
            };
            self.tell_text(&covered, (start, at), &mut lines);
            start = start.max(at);
            self.chosen.push(choice.clone());
            lines.push(ModelLine::Choice(choice));
        }
        self.tell_text(&covered, (start, cut), &mut lines);
        self.waiting.drain(..cut);
        for (at, _) in &mut self.choices {
            *at = at.saturating_sub(cut);
        }
        lines
    }

    /// Where the waiting text may be cut: before its held bytes, at a character's start, and
    /// never inside a form.
    fn cut(&self, covered: &[(usize, usize)]) -> usize {
        let mut end = self.waiting.len().saturating_sub(self.held);
        while !self.waiting.is_char_boundary(end) {
            end -= 1;
        }
        covered
            .iter()
            .find(|(from, to)| *from < end && end < *to)
            .map_or(end, |(from, _)| *from)
    }

    /// Tells the waiting text from `start` to `end`, struck, when there is any.
    fn tell_text(
        &mut self,
        covered: &[(usize, usize)],
        (start, end): (usize, usize),
        lines: &mut Vec<ModelLine>,
    ) {
        if end <= start {
            return;
        }
        let text = struck(&self.waiting, covered, start, end);
        self.told.push_str(&text);
        lines.push(ModelLine::Text(TextPiece { text }));
    }

    /// `text` with every form of the key replaced.
    fn strike(&self, text: &str) -> String {
        struck(text, &covered(&self.forms, text), 0, text.len())
    }

    /// `value` with every form of the key replaced in each of its strings and keys.
    fn strike_value(&self, value: Value) -> Value {
        match value {
            Value::String(text) => Value::String(self.strike(&text)),
            Value::Array(items) => Value::Array(
                items
                    .into_iter()
                    .map(|item| self.strike_value(item))
                    .collect(),
            ),
            Value::Object(fields) => Value::Object(
                fields
                    .into_iter()
                    .map(|(name, field)| (self.strike(&name), self.strike_value(field)))
                    .collect::<Map<String, Value>>(),
            ),
            other => other,
        }
    }
}

/// Where the forms of the key are in `text`: each run of bytes some form covers, overlapping
/// forms joined, in order.
fn covered(forms: &[String], text: &str) -> Vec<(usize, usize)> {
    let mut found: Vec<(usize, usize)> = forms
        .iter()
        .flat_map(|form| {
            text.match_indices(form.as_str())
                .map(|(at, _)| (at, at + form.len()))
        })
        .collect();
    found.sort_unstable();
    let mut joined: Vec<(usize, usize)> = Vec::with_capacity(found.len());
    for (from, to) in found {
        match joined.last_mut() {
            Some(last) if from < last.1 => last.1 = last.1.max(to),
            _ => joined.push((from, to)),
        }
    }
    joined
}

/// The bytes of `text` from `start` to `end`, each covered run inside them replaced.
fn struck(text: &str, covered: &[(usize, usize)], start: usize, end: usize) -> String {
    let mut written = String::with_capacity(end - start);
    let mut at = start;
    for &(from, to) in covered
        .iter()
        .filter(|(from, to)| start <= *from && *to <= end)
    {
        written.push_str(&text[at..from]);
        written.push_str(STRUCK);
        at = to;
    }
    written.push_str(&text[at..end]);
    written
}

#[cfg(test)]
mod tests {
    use protocol::{Finish, Usage};
    use serde_json::json;

    use super::*;

    const KEY: &str = "sk-live-0123456789";

    fn text(text: &str) -> ModelLine {
        ModelLine::Text(TextPiece {
            text: text.to_owned(),
        })
    }

    fn choice(id: &str, input: Value) -> Choice {
        Choice {
            id: id.to_owned(),
            tool: "add_note".to_owned(),
            input,
        }
    }

    fn ended(replay: Value) -> Ended {
        Ended {
            replay,
            finish: Finish::Stop,
            usage: Usage::default(),
        }
    }

    /// Every line of an answer whose pieces are `said`, in order, and the answer kept.
    fn answer(said: Vec<Said>) -> (Vec<ModelLine>, ModelAnswer) {
        let mut lines = Lines::new(KEY);
        let mut all: Vec<ModelLine> = said.into_iter().flat_map(|said| lines.said(said)).collect();
        let (rest, answer) = lines.answered(ended(Value::Null));
        all.extend(rest);
        (all, answer)
    }

    fn pieces(pieces: &[&str]) -> Vec<Said> {
        pieces
            .iter()
            .map(|piece| Said::Text((*piece).to_owned()))
            .collect()
    }

    #[test]
    fn the_key_split_across_pieces_at_every_byte_never_reaches_a_line_or_the_outcome() {
        for cut in 1..KEY.len() {
            let said = pieces(&["the key is ", &KEY[..cut], &KEY[cut..], " and that is all"]);
            let (lines, answer) = answer(said);
            let written = serde_json::to_string(&lines).unwrap();
            assert!(!written.contains(&KEY[..KEY.len() - 1]), "{written}");
            assert!(!written.contains(&KEY[1..]), "{written}");
            assert_eq!(answer.text, "the key is [credential] and that is all");
        }
    }

    #[test]
    fn every_form_of_the_key_is_struck_from_text_and_choices() {
        let forms = credential_forms(KEY);
        assert!(forms.len() > 3);
        for form in &forms {
            let said = vec![
                Said::Text(format!("echo {form}!")),
                Said::Choice(choice(form, json!({"q": form, form.as_str(): 1}))),
            ];
            let (lines, answer) = answer(said);
            let written = serde_json::to_string(&(lines, &answer)).unwrap();
            assert!(!written.contains(form.as_str()), "{form}: {written}");
            assert_eq!(answer.text, "echo [credential]!");
        }
    }

    #[test]
    fn a_choice_waits_its_turn_behind_the_text_before_it() {
        let said = vec![
            Said::Text("I add it".to_owned()),
            Said::Choice(choice("c1", json!({"text": "hello"}))),
        ];
        let (lines, answer) = answer(said);
        assert_eq!(
            lines,
            vec![
                text("I add it"),
                ModelLine::Choice(choice("c1", json!({"text": "hello"})))
            ]
        );
        assert_eq!(answer.choices.len(), 1);
    }

    #[test]
    fn text_is_told_as_soon_as_enough_follows_it() {
        let mut lines = Lines::new(KEY);
        assert_eq!(lines.said(Said::Text("Hello, ".to_owned())), vec![]);
        // The longest form of the key is 24 bytes, so the last 23 wait.
        let later = lines.said(Said::Text("how are you today, my friend?".to_owned()));
        assert_eq!(later, vec![text("Hello, how ar")]);
    }

    #[test]
    fn no_more_than_the_bound_waits() {
        let mut lines = Lines::new(&"k".repeat(MAX_WAITING));
        let run = "a".repeat(2 * MAX_WAITING);
        let told = lines.said(Said::Text(run));
        assert_eq!(told, vec![text(&"a".repeat(MAX_WAITING))]);
    }

    #[test]
    fn the_replay_carries_no_form_of_the_key() {
        let mut lines = Lines::new(KEY);
        let (_, answer) = lines.answered(ended(json!({"blocks": [{"text": KEY}]})));
        assert_eq!(answer.replay, json!({"blocks": [{"text": STRUCK}]}));
    }
}
