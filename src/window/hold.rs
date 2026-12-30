//! A weighty card's button held down, where the system offers no unlock: the
//! card is sent once its button, or its key, has been held for [`HOLD`], and
//! nothing goes where it is let go earlier or the card changes under it. The
//! sends are `asks.rs`'s, which ask [`Footplate::held`] before they take
//! anything typed from its field.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, Context, Div, KeyUpEvent, KeystrokeEvent, ModifiersChangedEvent, MouseButton,
    MouseMoveEvent, Task, Window, div, prelude::*, px, relative,
};
use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants as _};

use super::Footplate;
use super::ask::{Approval, still_button};
use super::metrics::RADIUS_CONTROL;
use crate::api;
use crate::model::AnswerAction;
use crate::theme::Palette;

/// How long a weighty card's button is held before the card is sent.
pub(super) const HOLD: Duration = Duration::from_millis(1500);

/// The longest a key that is kept down goes without the system repeating it.
/// Enter pressed again later than this after the last one is a new press,
/// though its release was never told: it came up over another window or a
/// dialog, or with cmd down on a Mac, which tells of none.
const REPEATS: Duration = Duration::from_secs(2);

/// What the window says of a press let go early.
pub(super) const LET_GO: &str = "Hold for a moment longer: nothing was sent";

/// What a hold sends once it is complete.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum HeldSend {
    Approve,
    Give,
    Answer,
}

/// What holds the card.
enum HeldBy {
    Key,
    /// The pointer, on the button of this id. `drawn` is set by each frame
    /// that paints the button: one that is gone from under the pointer has
    /// been left.
    Pointer {
        button: String,
        drawn: Rc<Cell<bool>>,
    },
}

/// What the card shows that its person holds it for. A card that shows
/// something else than at the press is not the one they meant.
#[derive(PartialEq)]
struct Showing {
    /// Whether it is the open card, or one in a conversation, which can be
    /// the same ask's.
    open: bool,
    weight: Vec<api::AskWeight>,
    run: Option<api::Run>,
    follows: Vec<api::Follow>,
    identity: Option<api::Identity>,
    options: Vec<api::AskOption>,
    pick: Option<AnswerAction>,
    secret: Option<api::Secret>,
    /// How many of a secret ask's values are typed so far.
    typed: usize,
    declining: bool,
}

/// One card's hold, underway or just complete. Its timer is its own:
/// dropping the hold ends it.
pub(super) struct Hold {
    /// The session, the bead and the ask: two yards can have the same ask.
    at: (u64, String, u64),
    send: HeldSend,
    by: HeldBy,
    began: Instant,
    showing: Showing,
    done: bool,
    _timer: Task<()>,
}

/// Enter as the window last knew it: when it was last told down, and
/// whether that was the system repeating a key that never came up. X11
/// marks no repeat, so it is told from the release.
#[derive(Default)]
pub(super) struct EnterKey {
    down: Option<Instant>,
    repeated: bool,
    /// This press began a hold: it sends that card or none, and the
    /// system's repeats of it do nothing.
    spent: bool,
}

impl EnterKey {
    fn pressed(&mut self, now: Instant) {
        self.repeated = self.down.is_some_and(|last| now - last < REPEATS);
        self.down = Some(now);
        self.spent &= self.repeated;
    }
}

/// How much of the button is filled after `held`: evenly, or in four steps
/// where the person asked for less motion. It
/// is full only as the card is sent.
fn filled(held: Duration, reduced: bool) -> f32 {
    let whole = (held.as_secs_f32() / HOLD.as_secs_f32()).min(1.);
    match reduced {
        true => (whole * 4.).floor() / 4.,
        false => whole,
    }
}

/// What a button that is held reads, from what it reads where one press
/// sends: `Approve in home` as `Hold to approve in home`, `Answer: 1 · Yes`
/// as `Hold to answer 1 · Yes`.
pub(super) fn hold_label(label: &str) -> String {
    let label = label.replacen(": ", " ", 1);
    let mut rest = label.chars();
    match rest.next() {
        Some(first) => format!("Hold to {}{}", first.to_lowercase(), rest.as_str()),
        None => String::new(),
    }
}

impl Footplate {
    /// Whether the ask's hold is complete, which uses it up: each card, and
    /// each send of one, asks for its own. Where it is not, the press that
    /// asked begins one, and the send goes no further.
    pub(super) fn held(
        &mut self,
        send: HeldSend,
        bead: &str,
        ask: u64,
        cx: &mut Context<Self>,
    ) -> bool {
        let at = (self.session, bead.to_string(), ask);
        let complete = (self.hold.as_ref())
            .is_some_and(|hold| hold.done && hold.send == send && hold.at == at);
        match complete {
            true => self.hold = None,
            false => self.begin_hold(send, at, cx),
        }
        complete
    }

    fn begin_hold(&mut self, send: HeldSend, at: (u64, String, u64), cx: &mut Context<Self>) {
        let by = match self.hold_press.take() {
            Some(button) => HeldBy::Pointer {
                button,
                drawn: Rc::new(Cell::new(true)),
            },
            // A key kept down since an earlier card is no press of this one.
            None if self.enter_key.repeated => return,
            None => {
                self.enter_key.spent = true;
                HeldBy::Key
            }
        };
        if self.hold.is_some() {
            return;
        }
        let Some(showing) = self.showing(&at.1, at.2) else {
            return;
        };
        self.notice(String::new(), cx);
        let (timer, handle) = (cx.background_executor().timer(HOLD), self.handle);
        self.hold = Some(Hold {
            at,
            send,
            by,
            began: cx.background_executor().now(),
            showing,
            done: false,
            _timer: cx.spawn(async move |this, cx| {
                timer.await;
                // A window that is closed has no card to send.
                let _ = handle.update(cx, |_, window, cx| {
                    this.update(cx, |this, cx| this.hold_complete(window, cx))
                });
            }),
        });
        cx.notify();
    }

    /// What the ask's card shows, while it is in view and can be sent by a
    /// hold; none where it is not.
    fn showing(&self, bead: &str, ask: u64) -> Option<Showing> {
        let model = self.model.as_ref()?;
        let at = (bead.to_string(), ask);
        let over = self.covered()
            || self.feedback.is_some()
            || self.about.is_some()
            || self.search.is_some()
            || self.image_open.is_some()
            || self.film_fills()
            || self.switching.is_some()
            || self.switch_question.is_some()
            || self.show_keys;
        let open = self.card().as_ref() == Some(&at);
        let there = open || self.inline_cards.contains_key(&at);
        if over
            || !there
            || self.client.is_none()
            || self.reconnecting()
            || self.approving.is_some()
            || self.write_sending(bead, ask).is_some()
            || self.card_approval(bead, ask) != Approval::Hold
        {
            return None;
        }
        Some(Showing {
            open,
            weight: model.weight(bead, ask).to_vec(),
            run: model.approving(bead, ask).cloned(),
            follows: model.follows(bead, ask).to_vec(),
            identity: model.identity(bead, ask).cloned(),
            options: (model.bead_ask(bead, ask)).map_or(Vec::new(), |a| a.options.clone()),
            pick: model.answer_action(bead, ask, ""),
            secret: model.giving(bead, ask).cloned(),
            typed: self.secret_typed.len(),
            declining: self.declining.as_ref() == Some(&at),
        })
    }

    /// Whether the hold's card is as it was when the hold began.
    fn hold_stands(&self) -> bool {
        self.hold.as_ref().is_some_and(|hold| {
            let (session, bead, ask) = &hold.at;
            *session == self.session && self.showing(bead, *ask).as_ref() == Some(&hold.showing)
        })
    }

    /// The hold is complete: the press that began it is made again, and
    /// finds it so. What is sent is read from the card now.
    pub(super) fn hold_complete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.hold_stands() {
            return self.end_hold(false, cx);
        }
        let Some(hold) = self.hold.as_mut() else {
            return;
        };
        hold.done = true;
        let (send, (_, bead, ask)) = (hold.send, hold.at.clone());
        match send {
            HeldSend::Approve => self.approve_for(bead, ask, cx),
            HeldSend::Give => self.give_for(bead, ask, window, cx),
            HeldSend::Answer if self.card() == Some((bead.clone(), ask)) => self.decide(window, cx),
            HeldSend::Answer => self.answer_inline(bead, ask, cx),
        }
        self.hold = None;
        cx.notify();
    }

    /// A hold that is not complete ends, and nothing is sent. `let_go` says
    /// so, where the person let the press go.
    pub(super) fn end_hold(&mut self, let_go: bool, cx: &mut Context<Self>) {
        if self.hold.take().is_none() {
            return;
        }
        if let_go {
            self.notice(LET_GO.to_string(), cx);
        }
        cx.notify();
    }

    /// At each frame's start: a hold whose card was left or shows something
    /// else is over, and so is one whose button the last frame did not draw.
    /// One that stands is drawn again as it fills.
    pub(super) fn sync_hold(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        #[cfg(debug_assertions)]
        self.shot_hold(cx);
        let left = match self.hold.as_ref().map(|hold| &hold.by) {
            None => return,
            Some(HeldBy::Key) => false,
            Some(HeldBy::Pointer { drawn, .. }) => !drawn.replace(false),
        };
        if left || !self.hold_stands() {
            return self.end_hold(left, cx);
        }
        window.request_animation_frame();
    }

    /// Every keystroke, before a binding of the window's sees it: Enter is
    /// known to be down, and does nothing more once its press has held a
    /// card; Esc ends a hold and does nothing else.
    pub(super) fn hold_key(&mut self, event: &KeystrokeEvent, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "enter" => {
                self.enter_key.pressed(cx.background_executor().now());
                if self.enter_key.spent {
                    cx.stop_propagation();
                }
            }
            "escape" if self.hold.is_some() => {
                self.end_hold(false, cx);
                cx.stop_propagation();
            }
            _ => {}
        }
    }

    pub(super) fn hold_key_up(
        &mut self,
        event: &KeyUpEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.keystroke.key != "enter" {
            return;
        }
        self.enter_key = EnterKey::default();
        if self.held_by_key() {
            self.end_hold(true, cx);
        }
    }

    /// A run ask's key is Enter with a modifier: the hold ends with either.
    pub(super) fn hold_modifiers(
        &mut self,
        event: &ModifiersChangedEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let approves = (self.hold.as_ref()).is_some_and(|hold| hold.send == HeldSend::Approve);
        if approves && self.held_by_key() && !event.modifiers.secondary(cx) {
            self.end_hold(true, cx);
        }
    }

    /// The left button came up, on the card's button or anywhere else.
    pub(super) fn hold_pointer_up(&mut self, cx: &mut Context<Self>) {
        if self.hold.is_some() && !self.held_by_key() {
            self.end_hold(true, cx);
        }
    }

    fn held_by_key(&self) -> bool {
        (self.hold.as_ref()).is_some_and(|hold| matches!(hold.by, HeldBy::Key))
    }

    /// Whether Enter on the ask, with these words, sends a pick that is
    /// held first: words alone go at once.
    pub(super) fn pick_holds(&self, bead: &str, ask: u64, words: &str) -> bool {
        let action = (self.model.as_ref()).and_then(|m| m.answer_action(bead, ask, words));
        self.card_approval(bead, ask) == Approval::Hold
            && match action {
                Some(AnswerAction::Answer { option, .. }) => option != 0,
                Some(AnswerAction::Picks { .. }) => true,
                _ => false,
            }
    }

    /// Whether the next value typed for a secret ask is its last, which
    /// sends them all, and the card is held for that.
    pub(super) fn give_holds(&self, bead: &str, ask: u64) -> bool {
        let names = (self.model.as_ref())
            .and_then(|m| m.giving(bead, ask))
            .map_or(0, |secret| secret.env.len());
        self.card_approval(bead, ask) == Approval::Hold && self.secret_typed.len() + 1 >= names
    }

    /// The filled button that sends a card by `press`, exactly as its key
    /// does: `Give NAME` on a secret ask, `Approve in plantime` on a run
    /// ask, `Answer: 1 · Move them now` with an option (`Change to: 2 · …` on
    /// one dealt with). It takes a click, or is held where the card `holds`,
    /// which its label says. `dress` is what the card adds to it.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn sending_button(
        &self,
        id: String,
        at: (&str, u64),
        label: String,
        key: Option<String>,
        (enabled, holds): (bool, bool),
        press: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        dress: impl FnOnce(Button) -> Button,
        palette: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if holds {
            let button = dress(still_button(&id, hold_label(&label), key, enabled));
            return self
                .hold_button(&id, at, button, enabled, press, palette, cx)
                .into_any_element();
        }
        dress(still_button(&id, label, key, enabled))
            .primary()
            .when(enabled, |el| {
                el.on_click(cx.listener(move |this, _, window, cx| press(this, window, cx)))
            })
            .into_any_element()
    }

    /// `button`, which has no click of its own, as the button of a card that
    /// is held: a left press on it begins the hold by `press`, what a click
    /// does elsewhere. While its ask is held a fill grows behind its label,
    /// whether the pointer holds it or the key.
    #[allow(clippy::too_many_arguments)]
    fn hold_button(
        &self,
        id: &str,
        (bead, ask): (&str, u64),
        button: Button,
        enabled: bool,
        press: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        palette: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let hold = (self.hold.as_ref()).filter(|hold| {
            hold.at.0 == self.session && hold.at.1 == bead && hold.at.2 == ask && enabled
        });
        let press_id = id.to_string();
        let around = div().relative().flex_none().when(enabled, |el| {
            el.capture_any_mouse_down(cx.listener(
                move |this, event: &gpui::MouseDownEvent, window, cx| {
                    if event.button != MouseButton::Left {
                        return;
                    }
                    this.hold_press = Some(press_id.clone());
                    press(this, window, cx);
                    this.hold_press = None;
                },
            ))
        });
        let Some(hold) = hold else {
            return around.child(button.primary());
        };
        #[allow(unused_mut)]
        let mut part = filled(
            cx.background_executor().now() - hold.began,
            cx.reduce_motion(),
        );
        #[cfg(debug_assertions)]
        if shot_held() {
            part = 0.5;
        }
        let fill = format!("{id} fill");
        // The button's own ground gives way to the two under it. Its label,
        // its size and its place are what they were.
        let clear = ButtonCustomVariant::new(cx).foreground(palette.on_button.into());
        around
            .rounded(px(RADIUS_CONTROL))
            .bg(palette.button)
            .child(
                div()
                    .debug_selector(move || fill.clone())
                    .absolute()
                    .left_0()
                    .top_0()
                    .bottom_0()
                    .w(relative(part))
                    .rounded(px(RADIUS_CONTROL))
                    .bg(palette.button_pressed),
            )
            .child(button.custom(clear))
            .children(match &hold.by {
                HeldBy::Pointer { button, drawn } if button == id => {
                    Some(Self::hold_watch(drawn.clone(), cx))
                }
                _ => None,
            })
    }

    /// Over the button the pointer holds: ends the hold as the pointer
    /// leaves it, or as it moves from under a pointer that stands still.
    fn hold_watch(drawn: Rc<Cell<bool>>, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let this = cx.weak_entity();
        gpui::canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let seen = bounds.intersect(&window.content_mask().bounds);
                drawn.set(seen.contains(&window.mouse_position()));
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase.capture() && !seen.contains(&event.position) {
                        // A window that is closed holds nothing.
                        let _ = this.update(cx, |this, cx| this.hold_pointer_up(cx));
                    }
                });
            },
        )
        .absolute()
        .inset_0()
    }

    /// The `weighty-held` shot stands half way through a hold for good.
    #[cfg(debug_assertions)]
    fn shot_hold(&mut self, cx: &mut Context<Self>) {
        if self.hold.is_some() || !shot_held() {
            return;
        }
        let Some((bead, ask)) = self.card() else {
            return;
        };
        if let Some(showing) = self.showing(&bead, ask) {
            self.hold = Some(Hold {
                at: (self.session, bead, ask),
                send: HeldSend::Approve,
                by: HeldBy::Key,
                began: cx.background_executor().now(),
                showing,
                done: false,
                _timer: Task::ready(()),
            });
        }
    }
}

#[cfg(debug_assertions)]
fn shot_held() -> bool {
    std::env::var("FOOTPLATE_SHOT").as_deref() == Ok("weighty-held")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_button_fills_evenly_or_in_four_steps() {
        let at = |ms| Duration::from_millis(ms);
        for (ms, even, stepped) in [
            (0, 0., 0.),
            (374, 0.2493, 0.),
            (375, 0.25, 0.25),
            (750, 0.5, 0.5),
            (1125, 0.75, 0.75),
            (1499, 0.9993, 0.75),
            (1500, 1., 1.),
            (9000, 1., 1.),
        ] {
            assert!((filled(at(ms), false) - even).abs() < 0.001, "{ms}");
            assert_eq!(filled(at(ms), true), stepped, "{ms}");
        }
    }

    #[test]
    fn a_held_button_says_so_before_what_it_does() {
        for (label, held) in [
            ("Approve in home", "Hold to approve in home"),
            ("Give BOOKS_TOKEN", "Hold to give BOOKS_TOKEN"),
            ("Answer: 1 · Land: now", "Hold to answer 1 · Land: now"),
            ("Answer: 1, 3", "Hold to answer 1, 3"),
            ("Change to: 2 · hal", "Hold to change to 2 · hal"),
        ] {
            assert_eq!(hold_label(label), held);
        }
    }

    /// A key kept down is told again and again until it comes up. One that
    /// was silent for longer than any system waits to repeat it came up
    /// where the window was not told.
    #[test]
    fn enter_kept_down_is_no_new_press() {
        let (mut enter, start) = (EnterKey::default(), Instant::now());
        for (ms, repeated) in [(0, false), (500, true), (530, true), (2600, false)] {
            enter.pressed(start + Duration::from_millis(ms));
            assert_eq!(enter.repeated, repeated, "{ms}");
        }
        enter = EnterKey::default();
        enter.pressed(start + Duration::from_millis(2700));
        assert!(!enter.repeated);
    }
}
