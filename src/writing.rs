//! A crew member's answer in their conversation as it is written: what the
//! yard's stream of it last said ([`crate::api::WritingLine`]), and what of
//! that stands in the thread. Plain rules, with no call and nothing drawn:
//! `src/window/writing.rs` follows the stream, and `src/model.rs` holds what
//! it said beside the letters, so that the growing letter goes in the change
//! that brings the finished one. The answer itself comes as mail, as ever:
//! nothing here is kept between runs, told of or read aloud.

use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use crate::api::WritingLine;

/// How long a finished text stands with no letter come for it.
pub const LETTER_LATE: Duration = Duration::from_secs(20);

/// What a crew member is doing, as the stream says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Doing {
    Writing,
    /// A tool runs.
    Working,
    /// It waits for a yes: on a card, or at its own chat.
    Asking,
    /// The message is written, or none is.
    Ready,
}

/// What the stream of a crew member last said.
#[derive(Clone, PartialEq)]
pub struct Written {
    pub doing: Doing,
    /// The message as far as it is written, in Markdown.
    pub text: String,
    /// The seq of the mail that `text` answers, 0 where it answers none.
    pub answers: u64,
    /// The seq of the card it waits for, 0 where the stream names none. The
    /// member's own word: the card is the yard's to say.
    pub ask: u64,
    /// The text is not to be shown, any more or at all: it was written before
    /// the stream was followed, or its letter did not come.
    pub over: bool,
    /// Another number for each thing it does in turn: what is pressed while
    /// it does one, a Stop, holds for as long as that stands.
    pub turn: u64,
    /// Another number for each change, so that a frame compares no text.
    pub change: u64,
}

/// What a crew member writes is mail: no log holds it.
impl fmt::Debug for Written {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Written")
            .field("doing", &self.doing)
            .field("answers", &self.answers)
            .field("ask", &self.ask)
            .field("over", &self.over)
            .finish_non_exhaustive()
    }
}

/// A number no other call has had.
fn next() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    NEXT.fetch_add(1, Ordering::Relaxed) + 1
}

/// What stands after `line`, where `before` stood. A beat changes nothing.
pub fn then(before: Option<Written>, line: &WritingLine) -> Option<Written> {
    let doing = match line.state.as_deref() {
        Some("writing") => Doing::Writing,
        Some("working") => Doing::Working,
        Some("asking") => Doing::Asking,
        Some("ready") => Doing::Ready,
        // A word of a newer yard says nothing here.
        _ => before.as_ref()?.doing,
    };
    // A line with a state says the card too: one that names none names none.
    let ask = match line.state {
        Some(_) => line.ask.unwrap_or(0),
        None => before.as_ref().map_or(0, |w| w.ask),
    };
    let turn = before
        .as_ref()
        .filter(|w| w.doing == doing)
        .map_or_else(next, |w| w.turn);
    if let Some(text) = &line.text {
        let answers = line.answers.unwrap_or(0);
        // A finished text that nothing was seen of before is no answer being
        // written: its letter has come, or comes by itself.
        let seen = before
            .as_ref()
            .is_some_and(|w| !w.over && w.answers == answers);
        let over = doing == Doing::Ready && !seen;
        let same = before.as_ref().filter(|w| {
            (w.doing, w.answers, w.ask, w.over) == (doing, answers, ask, over) && w.text == *text
        });
        return Some(Written {
            doing,
            text: text.clone(),
            answers,
            ask,
            over,
            turn,
            change: same.map_or_else(next, |w| w.change),
        });
    }
    let mut after = before?;
    let more = line.more.as_deref().unwrap_or_default();
    if (after.doing, after.ask) != (doing, ask) || !more.is_empty() {
        after.change = next();
    }
    after.text.push_str(more);
    Some(Written {
        doing,
        ask,
        turn,
        ..after
    })
}

/// What of a stream stands in a conversation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stands {
    /// The text stands there as a letter that grows.
    pub letter: bool,
    /// The thread's own line of the member does not speak: the stream says
    /// what they do, and knows it sooner.
    pub quiet: bool,
}

impl Written {
    /// What of it stands in a conversation. Only an answer to a letter of the
    /// person's in that conversation does, which `asked` says: the stream is
    /// the member's and not the conversation's, and what they write to
    /// someone else, or to nobody, would grow here and never become a letter
    /// here. Once a letter of the member's answers the same one, which
    /// `come` says, the answer is that letter.
    pub fn stands(&self, asked: bool, come: bool) -> Stands {
        let ready = self.doing == Doing::Ready;
        let empty = ready && self.text.trim().is_empty();
        let letter = asked && !come && !self.over && !empty;
        Stands {
            letter,
            // The letter can come a moment before the stream says that it is
            // written.
            quiet: letter || ready || (asked && come && self.doing == Doing::Writing),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn line(line: Value) -> WritingLine {
        serde_json::from_value(line).unwrap()
    }

    fn after(lines: &[Value]) -> Option<Written> {
        lines
            .iter()
            .fold(None, |before, said| then(before, &line(said.clone())))
    }

    #[test]
    fn a_text_grows_is_replaced_and_is_over_where_only_its_end_was_seen() {
        let writing = json!({"at": 0, "state": "writing", "answers": 9, "text": "The three"});
        let w = after(&[writing.clone(), json!({"at": 110, "more": " beads"})]).unwrap();
        assert_eq!((w.text.as_str(), w.answers), ("The three beads", 9));
        assert_eq!((w.doing, w.over), (Doing::Writing, false));
        // A beat is no change, and neither is the same said again by another
        // stream.
        let same = json!({"at": 0, "state": "writing", "answers": 9, "text": "The three beads"});
        for said in [json!({"at": 5000}), same] {
            assert_eq!(then(Some(w.clone()), &line(said)), Some(w.clone()));
        }
        // What it does changes with the text standing, and each is another
        // turn; a text with no mail named answers none.
        let on = then(
            Some(w.clone()),
            &line(json!({"state": "working", "tool": "Bash"})),
        )
        .unwrap();
        assert_eq!((on.doing, &on.text), (Doing::Working, &w.text));
        assert!(on.turn != w.turn && on.change != w.change);
        let new = then(Some(on), &line(json!({"text": ""}))).unwrap();
        assert_eq!((new.text.as_str(), new.answers), ("", 0));

        // A card named goes with the next state that names none, and stays
        // under a line that says no state.
        let asking = |ask: &[Value]| {
            let mut lines = vec![writing.clone(), json!({"state": "asking"})];
            lines.extend_from_slice(ask);
            after(&lines).unwrap().ask
        };
        let card = json!({"state": "asking", "ask": 5230});
        assert_eq!(asking(&[]), 0);
        assert_eq!(asking(&[card.clone(), json!({"at": 5000})]), 5230);
        assert_eq!(asking(&[card, json!({"state": "working"})]), 0);

        // Written to its end under the eye it stands; come late to, or about
        // another mail than the one seen, it is over.
        let ready = json!({"state": "ready", "answers": 9, "text": "The three beads."});
        assert!(!after(&[writing, ready.clone()]).unwrap().over);
        assert!(after(std::slice::from_ref(&ready)).unwrap().over);
        assert!(after(&[ready.clone(), ready.clone()]).unwrap().over);
        let other = json!({"state": "writing", "answers": 8, "text": "No"});
        assert!(after(&[other, ready]).unwrap().over);

        // Nothing stands from a line that says too little to begin with, and
        // a state of a newer yard's is passed over.
        assert_eq!(after(&[json!({"at": 1}), json!({"more": "x"})]), None);
        assert_eq!(after(&[json!({"state": "dreaming", "text": "x"})]), None);
        assert!(!format!("{w:?} {:?}", line(json!({"text": "The three"}))).contains("three"));
    }

    #[test]
    fn only_an_answer_to_a_letter_here_stands_until_its_letter_comes() {
        let of = |state: &str, text: &str| {
            let first = json!({"state": "writing", "answers": 9, "text": "T"});
            after(&[first, json!({"state": state, "answers": 9, "text": text})]).unwrap()
        };
        let stands = |w: &Written, asked, come| {
            let stands = w.stands(asked, come);
            (stands.letter, stands.quiet)
        };
        for state in ["writing", "working", "asking"] {
            assert_eq!(stands(&of(state, ""), true, false), (true, true));
            assert_eq!(stands(&of(state, "Two"), false, false), (false, false));
        }
        assert_eq!(stands(&of("ready", "Two."), true, false), (true, true));
        assert_eq!(stands(&of("ready", " \n"), true, false), (false, true));
        // The letter first: while the stream still says writing, and no more
        // once it works on.
        assert_eq!(stands(&of("writing", "Two."), true, true), (false, true));
        assert_eq!(stands(&of("working", "Two."), true, true), (false, false));
        assert_eq!(stands(&of("ready", "Two."), true, true), (false, true));
        let mut late = of("ready", "Two.");
        late.over = true;
        assert_eq!(stands(&late, true, false), (false, true));
    }
}
