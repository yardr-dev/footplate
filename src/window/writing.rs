//! A crew member's answer in the open conversation as it is written: the
//! yard's stream of it, followed while that conversation can be seen; the
//! letter it grows into, drawn as the last of the thread; and the Stop of the
//! turn that writes it. What of a stream stands is `src/writing.rs`'s rules
//! and the model's ([`Model::live_entry`]).

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    AnyElement, Context, InteractiveElement as _, IntoElement as _, ParentElement as _, Pixels,
    Styled as _, Task, div, prelude::FluentBuilder as _, px,
};
use gpui_kit::component::button::Button as KitButton;
use gpui_kit::component::{Disableable as _, Sizable as _};

use super::Footplate;
use super::bead::{ROWS_BEFORE_MAIL, gap_row, working_dots};
use super::metrics::{LETTER_ACTIONS, ROW_LAMP};
use super::panel::reading_row;
use super::screen::{Live, READ_AGAIN};
use crate::api;
use crate::model::{Entry, LiveAt, LiveSays, Model};
use crate::theme::Palette;
use crate::writing::LETTER_LATE;

/// What the stream's thread tells the window.
enum Told {
    Line(api::WritingLine),
    /// The member's session ended.
    Ended,
    /// The stream is gone, with no word of why that counts.
    Cut,
}

/// How what the open conversation's crew member writes is followed.
#[derive(Default)]
pub(crate) struct Following {
    /// The opening of the yard and the member it is for. None where no crew
    /// member's conversation is open.
    of: Option<(u64, String)>,
    /// The newest stream asked for: what an older one says is dropped.
    request: u64,
    /// The yard is asked for it and has not answered.
    asking: bool,
    live: Option<Live>,
    /// The yard said no: it is asked again for a letter that is sent, and
    /// where the conversation comes into view anew.
    refused: bool,
    /// A letter went while the yard was being asked: its no is of before.
    sent: bool,
    /// The wait before it is asked for again.
    next: Option<Task<()>>,
    /// The wait for the letter of the text that was ready at that change.
    late: Option<(u64, Task<()>)>,
    stop: Option<Stopping>,
    /// What the live letter's row was last measured for.
    drawn: Option<Drawn>,
    /// How much of the row stands over the letter's body: the room or the
    /// name, which are rows of their own once the letter is there.
    over: Rc<Cell<Pixels>>,
}

/// A Stop that was pressed.
struct Stopping {
    /// The turn it was pressed in: it says nothing of the next.
    turn: u64,
    /// The yard's words, where it refused.
    refusal: Option<String>,
}

/// What the height of the live letter's row is made by.
#[derive(Clone, PartialEq)]
struct Drawn {
    at: LiveAt,
    change: u64,
    says: Option<LiveSays>,
    stop: bool,
    refusal: Option<String>,
}

/// Reads the stream until it ends or the window lets it go.
fn follow(lines: api::WritingLines, tell: &async_channel::Sender<Told>) {
    for line in lines {
        let told = match line {
            Ok(line) if line.ended.is_some() => Told::Ended,
            Ok(line) => Told::Line(line),
            Err(_) => Told::Cut,
        };
        let more = matches!(told, Told::Line(_));
        if tell.send_blocking(told).is_err() || !more {
            return;
        }
    }
    let _ = tell.send_blocking(Told::Cut);
}

impl Following {
    /// Lets go of the stream, and of the one asked for. What was written
    /// stands.
    fn let_go(&mut self) {
        self.request += 1;
        self.asking = false;
        self.live = None;
        self.refused = false;
        self.sent = false;
        self.next = None;
    }

    /// The yard's words beside Stop.
    #[cfg(test)]
    pub(super) fn refusal(&self) -> Option<String> {
        self.drawn.as_ref()?.refusal.clone()
    }

    /// How much of the live letter's row stands over its body.
    pub(super) fn over(&self) -> Pixels {
        self.over.get()
    }
}

impl Footplate {
    /// Keeps the stream with what the window shows: one is followed while a
    /// crew member's conversation is the open one, the yard answers and the
    /// window can be seen. Leaving the conversation forgets what was written.
    pub(crate) fn sync_writing(&mut self, cx: &mut Context<Self>) {
        let of = self.model.as_ref().and_then(|model| {
            let name = model.thread_name().filter(|name| model.is_crew(name))?;
            Some((self.opening, name.to_string()))
        });
        if of != self.writing.of {
            let request = self.writing.request + 1;
            self.writing = Following {
                of,
                request,
                ..Following::default()
            };
            if let Some(model) = self.model.as_mut() {
                model.written_gone();
            }
        }
        if self.writing.of.is_none() {
            return;
        }
        if self.down.is_some() || self.pages.window_hidden || self.client.is_none() {
            return self.writing.let_go();
        }
        let follow = &self.writing;
        if !follow.asking && !follow.refused && follow.live.is_none() && follow.next.is_none() {
            self.ask_writing(cx);
        }
    }

    /// A letter went to the conversation `with`: a yard that had no stream to
    /// give for it is asked again.
    pub(crate) fn ask_writing_again(&mut self, with: &str, cx: &mut Context<Self>) {
        let of = (self.opening, with);
        if self.writing.of.as_ref().map(|(at, of)| (*at, of.as_str())) != Some(of) {
            return;
        }
        self.writing.sent = self.writing.asking;
        self.writing.refused = false;
        self.sync_writing(cx);
    }

    fn ask_writing(&mut self, cx: &mut Context<Self>) {
        let Some((_, member)) = self.writing.of.clone() else {
            return;
        };
        self.writing.let_go();
        self.writing.asking = true;
        let request = self.writing.request;
        self.ask(
            cx,
            move |client, _| client.writing_stream(&member),
            move |this, answer, cx| this.writing_answered(request, answer, cx),
        );
    }

    /// Takes the answer to a stream asked for: it is followed, or asked for
    /// again in a while where nothing of the yard's answered. The yard's no
    /// is an answer, and said nowhere.
    fn writing_answered(
        &mut self,
        request: u64,
        answer: api::Result<api::WritingLines>,
        cx: &mut Context<Self>,
    ) {
        if self.writing.request != request {
            return;
        }
        self.writing.asking = false;
        match answer {
            Ok(lines) => {
                self.writing.live = Some(Live::new(
                    lines.stop_handle(),
                    move |tell| follow(lines, tell),
                    move |this, told, cx| this.writing_told(request, told, cx),
                    cx,
                ));
            }
            Err(err) if err.passes() => self.ask_writing_later(cx),
            Err(_) => {
                if self.model.as_mut().is_some_and(Model::written_gone) {
                    cx.notify();
                }
                if self.writing.sent {
                    return self.ask_writing(cx);
                }
                self.writing.refused = true;
            }
        }
    }

    fn ask_writing_later(&mut self, cx: &mut Context<Self>) {
        self.writing.next = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(READ_AGAIN).await;
            this.update(cx, |this, cx| {
                this.writing.next = None;
                this.sync_writing(cx);
            })
            .ok();
        }));
    }

    /// Takes in what the stream `request` said since the window last looked.
    fn writing_told(&mut self, request: u64, told: Vec<Told>, cx: &mut Context<Self>) {
        if self.writing.request != request {
            return;
        }
        let Some(((_, member), model)) = self.writing.of.as_ref().zip(self.model.as_mut()) else {
            return;
        };
        let (mut changed, mut over) = (false, false);
        for told in told {
            match told {
                Told::Line(line) => changed |= model.written(member, &line),
                Told::Ended => {
                    changed |= model.written_gone();
                    over = true;
                }
                Told::Cut => over = true,
            }
        }
        let ready = model.written_ready();
        // The live-stop shot shows what a yard says that refuses. A debug
        // build's alone.
        #[cfg(debug_assertions)]
        if std::env::var("FOOTPLATE_SHOT").as_deref() == Ok("live-stop")
            && self.writing.stop.is_none()
        {
            self.stop_turn(cx);
        }
        if changed {
            cx.notify();
        }
        if ready != self.writing.late.as_ref().map(|(change, _)| *change) {
            self.writing.late = ready.map(|change| (change, self.letter_late(change, cx)));
        }
        if over {
            self.writing.live = None;
            self.ask_writing_later(cx);
        }
    }

    /// The wait after which the text that was ready at `change`, and whose
    /// letter did not come, stands no more.
    fn letter_late(&self, change: u64, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(LETTER_LATE).await;
            this.update(cx, |this, cx| {
                if let Some(model) = this.model.as_mut() {
                    model.written_late(change);
                    cx.notify();
                }
            })
            .ok();
        })
    }

    /// What the live letter's row is drawn with now. Nothing is said under
    /// its words while the yard is away.
    fn live_drawn(&self) -> Option<Drawn> {
        let model = self.model.as_ref()?;
        let at = self.mail_seen.borrow().as_ref()?.rows.live()?.clone();
        let (change, turn) = model.live_change()?;
        let says = model.live_says().filter(|_| self.down.is_none());
        let refusal = self.writing.stop.as_ref().filter(|stop| stop.turn == turn);
        Some(Drawn {
            at,
            change,
            says,
            stop: says.is_some() && model.offers_stop(),
            refusal: refusal.and_then(|stop| stop.refusal.clone()),
        })
    }

    /// The letter that came for the one being written.
    pub(super) fn writing_answers(&self) -> Option<u64> {
        let answers = self.writing.drawn.as_ref()?.at.answers;
        self.model.as_ref()?.answer_to(answers)
    }

    /// Measures the live letter's row again where what it shows has changed.
    /// A view at the newest stays there, and one scrolled up is not moved.
    pub(crate) fn sync_live_letter(&mut self) {
        let drawn = self.live_drawn();
        if drawn == self.writing.drawn {
            return;
        }
        let row = drawn.as_ref().map(|drawn| drawn.at.row());
        self.writing.drawn = drawn;
        let Some(item) = row.map(|row| ROWS_BEFORE_MAIL + row) else {
            return;
        };
        if item >= self.mail.item_count() {
            return;
        }
        let follow = self.at_bottom() && self.anchor.is_none();
        self.mail.remeasure_items(item..item + 1);
        if follow {
            self.mail_to_newest();
        }
    }

    /// The letter being written, drawn as the letter it becomes: the room or
    /// the name over it, its words, and in the place of a letter's row of
    /// actions what the member does, with Stop. That row keeps its room where
    /// it says nothing, so that the finished letter takes the same.
    pub(super) fn live_letter(
        &self,
        entry: &Entry,
        palette: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let drawn = self.writing.drawn.as_ref();
        let room = match drawn {
            Some(drawn) if drawn.at.head => {
                Some(reading_row(self.entry_head(entry, None, palette, cx), true))
            }
            Some(drawn) if drawn.at.gap => Some(gap_row(entry.seq)),
            _ => None,
        };
        let says = drawn.and_then(|drawn| drawn.says);
        let refusal = drawn.and_then(|drawn| drawn.refusal.clone());
        let stop = drawn.is_some_and(|drawn| drawn.stop);
        let words = div()
            .debug_selector(|| "live letter".to_string())
            .w_full()
            .flex()
            .flex_col()
            .pb_2()
            .child(div().w_full().child(self.letter_words(entry, palette, cx)))
            .child(
                div()
                    .debug_selector(|| "live says".to_string())
                    .min_h(px(LETTER_ACTIONS))
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_x_2()
                    .text_sm()
                    .text_color(palette.faint)
                    .children(says.map(|says| says_row(says, palette)))
                    .when(stop, |el| {
                        el.child(self.stop_control(entry.from.clone(), cx))
                    })
                    .children(refusal.map(|why| {
                        div()
                            .debug_selector(|| "stop refused".to_string())
                            .min_w_0()
                            .text_color(palette.warn)
                            .child(why)
                    })),
            );
        let over = self.writing.over.clone();
        div()
            .w_full()
            .flex()
            .flex_col()
            .on_children_prepainted(move |bounds, _, _| {
                over.set(match bounds.as_slice() {
                    [room, _] => room.size.height,
                    _ => px(0.),
                });
            })
            // In a column of its own, so that its height has its margins.
            .children(room.map(|room| div().w_full().flex().flex_col().child(room)))
            .child(reading_row(words.into_any_element(), false))
            .into_any_element()
    }

    /// Stops the turn that is being written, at once: off from the press
    /// until the member does something else, or the yard refuses.
    fn stop_control(&self, member: String, cx: &mut Context<Self>) -> KitButton {
        KitButton::new("stop turn")
            .debug_selector(|| "stop turn".to_string())
            .outline()
            .small()
            .label("Stop")
            .accessibility_label(stop_name(&member))
            .disabled(self.stopping())
            .on_click(cx.listener(|this, _, _, cx| this.stop_turn(cx)))
    }

    /// Whether a Stop is with the yard, or was taken, in the turn that
    /// stands.
    fn stopping(&self) -> bool {
        let turn = self.model.as_ref().and_then(Model::live_change);
        self.writing
            .stop
            .as_ref()
            .is_some_and(|stop| stop.refusal.is_none() && turn.is_some_and(|t| t.1 == stop.turn))
    }

    fn stop_turn(&mut self, cx: &mut Context<Self>) {
        let Some(((_, member), (_, turn))) = self
            .writing
            .of
            .clone()
            .zip(self.model.as_ref().and_then(Model::live_change))
        else {
            return;
        };
        if self.stopping() || self.down.is_some() {
            return;
        }
        self.writing.stop = Some(Stopping {
            turn,
            refusal: None,
        });
        cx.notify();
        let of = self.writing.of.clone();
        self.ask(
            cx,
            move |client, _| client.interrupt_session(&member),
            move |this, answer, cx| {
                let Err(err) = answer else {
                    return;
                };
                cx.notify();
                let unserved = crate::model::no_interrupt(&err);
                if unserved && let Some(model) = this.model.as_mut() {
                    model.stop_unserved();
                }
                // Another turn since, or another conversation, has nothing to
                // do with it.
                if let Some(stop) = this.writing.stop.as_mut()
                    && this.writing.of == of
                    && stop.turn == turn
                    && !unserved
                {
                    stop.refusal = Some(err.to_string());
                }
            },
        );
    }
}

/// Stop's name for a screen reader, which says whose turn it stops.
fn stop_name(member: &str) -> String {
    format!("Stop {member}'s turn")
}

/// What the member does, in the look of the working line: three dots that
/// move while they are at work, and a still one while they wait.
fn says_row(says: LiveSays, palette: Palette) -> AnyElement {
    let (words, moves) = match says {
        LiveSays::Writing => ("Writing", true),
        LiveSays::Working => ("Working", true),
        LiveSays::OnYou => ("Waiting on you", false),
        LiveSays::OwnChat => ("Asks at its own chat", false),
        LiveSays::Operator => ("Waits for the operator", false),
    };
    div()
        .flex()
        .items_center()
        .gap_2()
        .whitespace_nowrap()
        .map(|el| match moves {
            true => el.child(working_dots("live working", palette)),
            false => el.child(div().size(px(ROW_LAMP)).rounded_full().bg(palette.faint)),
        })
        .child(
            div()
                .debug_selector(|| "live words".to_string())
                .child(super::ui::text_measured("live words", words)),
        )
        .into_any_element()
}
