//! What a computer with no yard opens on: one question a screen, with no
//! rail, no tiles and no list, until a conversation opens. First the account
//! at my.yardr.dev (1 of 3), which can wait; then where the yard runs
//! (2 of 3): on this computer, where the first run (firstrun.rs) gets it
//! ready in that row and has the pane from the agents on (3 of 3), or one
//! that exists, by the ways the settings add a yard
//! ([`Footplate::yard_asked`]).
//!
//! The account that is signed in to is held in memory for this run of
//! footplate, and its session is sent to the edge it came from alone. It
//! goes into a file only as a hosted yard is added with it, that yard's own.

use gpui::{
    AnyElement, App, Context, Div, Entity, FocusHandle, Focusable, FontWeight, MouseButton,
    ScrollHandle, Window, div, prelude::*, px, rems,
};
use gpui_kit::component::{
    Disableable as _, Selectable as _,
    button::{Button, ButtonVariants as _},
    input::InputState,
    kbd::Kbd,
};

use super::edge::SIGN_UP;
use super::firstrun::{COLUMN, Step, waiting};
use super::providers::meta_line;
use super::state::Adding;
use super::ui::{band, input as kit_input, kit_link, set_input_value, text_measured};
use super::{AwayDetails, Footplate, GoOn, keys};
use crate::api::{self, Address, SignedIn};
use crate::theme::{Palette, TYPE_BODY, TYPE_LABEL, TYPE_META, TYPE_QUESTION};

/// The width of the account's column, in rems: a form of two fields.
const FORM: f32 = 25.;

/// The questions, in their order.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum At {
    #[default]
    Account,
    /// Where the yard runs.
    Yard,
    /// The ways to a yard that exists.
    Connect,
}

/// What the pane holds before there is a conversation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum First {
    At(At),
    /// The first run, from its agents on.
    Run,
    /// A yard is asked for, and has not answered yet.
    Waiting(&'static str),
}

/// Where the first screens stand.
pub(crate) struct Welcome {
    pub(crate) at: At,
    /// Why the account is not signed in to.
    pub(crate) said: Option<String>,
    /// The page an account is made on was opened.
    making: bool,
    /// The hosted yard that was added on Connect, whose device is paired
    /// there next: it is the open one by then.
    pub(crate) pairs: Option<String>,
    /// A yard was made, added or paired from here, and is asked for the
    /// first time.
    pub(crate) opens: bool,
    /// The switch was read for the open yard, so that one that is only
    /// stopped is known.
    pub(crate) read: bool,
    /// The question that has the keys.
    held: Option<At>,
    focus: FocusHandle,
    /// Where the question is scrolled to, in a window lower than it.
    scroll: ScrollHandle,
}

impl Welcome {
    pub(crate) fn new(focus: FocusHandle) -> Welcome {
        Welcome {
            at: At::default(),
            said: None,
            making: false,
            pairs: None,
            opens: false,
            read: false,
            held: None,
            focus,
            scroll: ScrollHandle::new(),
        }
    }

    /// The open yard is another one: it is not known yet what of it runs,
    /// and the ways to a yard were taken from the last.
    pub(crate) fn turned(&mut self) {
        self.read = false;
        if self.at == At::Connect {
            self.at = At::Yard;
        }
    }

    /// The keys go to the question that stands, at the next frame.
    pub(crate) fn hold_again(&mut self) {
        self.held = None;
    }
}

impl Footplate {
    /// What stands in place of the rail, the list and the conversation, or
    /// none once a yard has answered in this run: that one is reconnected to
    /// with its rows on screen. A yard that was not asked yet, or may only
    /// be stopped, is waited for: a person who has one is asked nothing.
    pub(crate) fn first_screen(&self, cx: &App) -> Option<First> {
        if let Some(run) = &self.first_run {
            return Some(match run.read(cx).step {
                Step::Ready => First::At(At::Yard),
                Step::Agents | Step::Start => First::Run,
            });
        }
        self.down.as_ref()?;
        // It answers under a way's fields: they stand until they are left.
        if self.answered_while_adding && self.welcome.at == At::Connect {
            return Some(First::At(At::Connect));
        }
        if self.model.is_some() {
            return None;
        }
        if self.welcome.pairs.as_ref() == Some(&self.yard) {
            return Some(First::At(At::Connect));
        }
        let tried = self.unreached.contains_key(&self.yard);
        if self.welcome.opens && !tried {
            return Some(First::Waiting("Opening the yard"));
        }
        if !self.sets_up_here() {
            return None;
        }
        Some(match tried && (self.welcome.read || !self.switch_reading) {
            true => First::At(self.welcome.at),
            false => First::Waiting("Looking for the yard"),
        })
    }

    /// Whether one of the questions stands, with no first run underway.
    fn asks(&self, cx: &App) -> Option<At> {
        match self.first_screen(cx) {
            Some(First::At(at)) if self.first_run.is_none() => Some(at),
            _ => None,
        }
    }

    /// Before a frame: the keys go to a question as it comes to stand, and
    /// back to the window as the last one goes. A password that is half
    /// typed as a yard answers goes nowhere: not into the line that takes
    /// the screen's place, either.
    pub(crate) fn sync_welcome(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.down.is_none() || self.unreached.contains_key(&self.yard) {
            self.welcome.opens = false;
        }
        if self.down.is_none() {
            self.welcome.pairs = None;
            self.welcome.at = At::default();
        }
        let covered = self.sheet_open()
            || self.about.is_some()
            || self.feedback.is_some()
            || self.search.is_some()
            || self.switching.is_some();
        if covered {
            self.welcome.held = None;
            return;
        }
        let at = self.asks(cx);
        // A way's fields that the settings opened are not these screens'.
        if matches!(at, Some(At::Account | At::Yard)) && self.adding.is_some() {
            self.adding = None;
            self.yard_said = None;
        }
        if at == self.welcome.held {
            return;
        }
        let was = std::mem::replace(&mut self.welcome.held, at);
        let email = self.email.focus_handle(cx);
        match at {
            Some(At::Account) => window.focus(&email, cx),
            // A way's fields have them while they stand open.
            Some(_) if self.adding.is_some() => {}
            Some(_) => window.focus(&self.welcome.focus.clone(), cx),
            None if was.is_none() || self.first_run.is_some() => {}
            None => {
                let password = self.password.focus_handle(cx);
                if email.is_focused(window) || password.is_focused(window) {
                    self.forget_password(cx);
                    window.focus(&self.focus.clone(), cx);
                } else if self.welcome.focus.is_focused(window) {
                    window.focus(&self.line.focus_handle(cx), cx);
                }
            }
        }
    }

    /// Whether what opens a yard now does so from the first screens, with no
    /// settings over them.
    pub(crate) fn opens_first(&self, cx: &App) -> bool {
        !self.settings_open && self.first_run.is_none() && self.first_screen(cx).is_some()
    }

    /// The open yard was made, added or paired from the first screens: it is
    /// waited for, whatever was said of it before. One that could not be
    /// opened says why at once.
    pub(crate) fn opened_first(&mut self) {
        self.welcome.pairs = None;
        if self.client.is_some() {
            self.welcome.opens = true;
            self.unreached.remove(&self.yard);
        }
    }

    fn forget_password(&self, cx: &mut Context<Self>) {
        set_input_value(self.handle, &self.password, String::new(), cx);
    }

    /// Goes to the question `at`. What was typed as a password does not
    /// stay behind.
    pub(crate) fn welcome_to(&mut self, at: At, cx: &mut Context<Self>) {
        self.forget_password(cx);
        self.welcome.at = at;
        self.welcome.scroll.set_offset(gpui::Point::default());
        self.welcome.said = None;
        self.yard_said = None;
        self.adding = None;
        cx.notify();
    }

    /// Esc on a question: back to the one before it, and at the first
    /// nothing. Whether it was a question's.
    pub(crate) fn leave_question(&mut self, cx: &mut Context<Self>) -> bool {
        match self.first_screen(cx) {
            None => return false,
            Some(First::At(At::Connect)) => self.welcome_to(At::Yard, cx),
            Some(First::At(At::Yard)) => self.welcome_to(At::Account, cx),
            Some(_) => {}
        }
        true
    }

    /// Tab on a first screen goes over its fields and controls, since there
    /// is no row to step to. Whether one stands.
    pub(crate) fn step_question(&self, by: isize, window: &mut Window, cx: &mut App) -> bool {
        let stands = self.first_screen(cx).is_some();
        if stands {
            match by > 0 {
                true => window.focus_next(cx),
                false => window.focus_prev(cx),
            }
        }
        stands
    }

    /// Enter in a field of the account, where that is what is asked.
    pub(crate) fn submit_account(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.asks(cx) == Some(At::Account) {
            self.sign_in_account(window, cx);
        }
    }

    /// Enter is the question's filled button.
    fn welcome_enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.asks(cx) {
            Some(At::Account) => self.sign_in_account(window, cx),
            Some(At::Yard) => self.set_up_here(window, cx),
            _ => {}
        }
    }

    /// Signs in to the account, and goes on to where the yard runs. What
    /// the edge answers is held here and written nowhere; the password is
    /// sent and then stands nowhere.
    fn sign_in_account(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.pairing || self.signing_in {
            return;
        }
        cx.notify();
        let (email, password) = match self.typed_account(window, cx) {
            Ok(typed) => typed,
            Err(why) => return self.account_refused(why),
        };
        self.welcome.said = None;
        self.signing_in = true;
        let edge = self.means.edge.clone();
        cx.spawn(async move |this, cx| {
            let answer = cx
                .background_executor()
                .spawn(async move {
                    let edge = Address::parse(&edge)?;
                    api::sign_in(&edge, &email, &password).map_err(|err| err.to_string())
                })
                .await;
            this.update(cx, |this, cx| {
                this.signing_in = false;
                cx.notify();
                this.forget_password(cx);
                match answer {
                    Ok(signed) => {
                        set_input_value(this.handle, &this.email, String::new(), cx);
                        this.account = Some(signed);
                        this.welcome.making = false;
                        if this.welcome.at == At::Account {
                            this.welcome_to(At::Yard, cx);
                        }
                    }
                    Err(why) => this.account_refused(why),
                }
            })
            .ok();
        })
        .detach();
    }

    /// Says why the account is not signed in to, under the button, which a
    /// low window is scrolled to.
    fn account_refused(&mut self, why: String) {
        self.welcome.said = Some(why);
        self.welcome.scroll.scroll_to_bottom();
    }

    /// The account that is signed in to, where `address` is the edge it was
    /// signed in to at. Whoever answers at another could sign in as the
    /// person with its session.
    pub(crate) fn account_at(&self, address: &str) -> Option<&SignedIn> {
        let edge = Address::parse(&self.means.edge).ok()?;
        self.account
            .as_ref()
            .filter(|_| Address::parse(address).is_ok_and(|address| address == edge))
    }

    /// The hosted row says what its address will ask for.
    pub(crate) fn hosted_label(&self, cx: &App) -> &'static str {
        match self.account_at(self.address.read(cx).value().trim()) {
            Some(_) => "Open",
            None => "Sign in",
        }
    }

    /// The pane of the first screens, with the title bar's band over it
    /// where the content reaches up into that.
    pub(crate) fn first_pane(
        &self,
        first: First,
        palette: Palette,
        top: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        let screen = match first {
            First::Run => div().size_full().flex().children(self.first_run.clone()),
            First::Waiting(words) => div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .text_color(palette.faint)
                .child(waiting(words.to_string()).debug_selector(|| "welcome waiting".to_string())),
            First::At(At::Account) => self.account_screen(palette, cx),
            First::At(At::Yard) => self.yard_screen(palette, cx),
            First::At(At::Connect) => self.connect_screen(palette, cx),
        };
        div()
            .debug_selector(|| "welcome pane".to_string())
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .children((top > 0.).then(|| {
                band(top, palette)
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(rems(TYPE_META))
                    .text_color(palette.faint)
                    .child("footplate")
            }))
            // A yardmaster that comes up at a prompt of its harness's holds
            // the start back until it is answered on its screen.
            .children(self.blocked_rows(palette, cx))
            .child(div().flex_1().min_h_0().w_full().child(screen))
    }

    /// A question: `parts` in a column `width` rems wide, in the middle of
    /// the pane, which scrolls where they are higher than it. A `foot` stands
    /// under them and is always in view.
    fn question(
        &self,
        width: f32,
        context: &'static str,
        parts: Vec<AnyElement>,
        foot: Option<Div>,
        cx: &mut Context<Self>,
    ) -> Div {
        let footed = foot.is_some();
        div()
            .size_full()
            .flex()
            .flex_col()
            .key_context(context)
            .track_focus(&self.welcome.focus)
            // A field and a focused control answer Enter themselves.
            .on_action(cx.listener(|this, _: &GoOn, window, cx| {
                match this.welcome.focus.is_focused(window) {
                    true => this.welcome_enter(window, cx),
                    false => cx.propagate(),
                }
            }))
            .on_action(cx.listener(|this, _: &AwayDetails, _, cx| this.toggle_away_details(cx)))
            .child(
                div()
                    .id("welcome")
                    .debug_selector(|| "welcome scroll".to_string())
                    // As high as its parts over a foot, so that the two stand
                    // in the middle together, and lower where there is no room.
                    .map(|el| match footed {
                        true => el.flex_initial().pt_3().pb_5(),
                        false => el.flex_1().py_8(),
                    })
                    .min_h_0()
                    .w_full()
                    .overflow_y_scroll()
                    .track_scroll(&self.welcome.scroll)
                    .flex()
                    .flex_col()
                    .px_6()
                    .child(
                        // Two divs, as the first run's column has it.
                        div().w_full().flex_none().my_auto().child(
                            div()
                                .debug_selector(|| "welcome column".to_string())
                                .w(rems(width))
                                .max_w_full()
                                .mx_auto()
                                .flex()
                                .flex_col()
                                .text_size(rems(TYPE_BODY))
                                .children(parts),
                        ),
                    ),
            )
            .when(footed, |el| el.justify_center())
            .children(foot.map(|foot| {
                div()
                    .flex_none()
                    .w_full()
                    .px_6()
                    .pb_3()
                    .text_size(rems(TYPE_BODY))
                    .child(foot.w(rems(width)).max_w_full().mx_auto())
            }))
    }

    /// A question's step, its head and the line under that. Where other
    /// yards are listed they are a press away: no rail leads to them here.
    fn asked(
        &self,
        step: Option<String>,
        head: &'static str,
        line: &'static str,
        palette: Palette,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let others = self.settings.yards.len() > 1;
        let mut asked: Vec<AnyElement> = Vec::new();
        if step.is_some() || others {
            asked.push(
                div()
                    .pb_2p5()
                    .flex()
                    .flex_wrap()
                    .items_baseline()
                    .justify_between()
                    .gap_x_4()
                    .child(
                        div()
                            .text_size(rems(TYPE_META))
                            .text_color(palette.faint)
                            .child(text_measured("welcome step", step.unwrap_or_default())),
                    )
                    .children(others.then(|| {
                        kit_link("welcome switch".to_string(), "Switch yards").on_click(
                            cx.listener(|this, _, window, cx| this.toggle_switcher(window, cx)),
                        )
                    }))
                    .into_any_element(),
            );
        }
        asked.extend([
            div()
                .text_size(rems(TYPE_QUESTION))
                .font_weight(FontWeight::SEMIBOLD)
                .debug_selector(|| "welcome head".to_string())
                .child(text_measured("welcome head", head))
                .into_any_element(),
            div()
                .pt_2()
                .text_color(palette.faint)
                .debug_selector(|| "welcome lede".to_string())
                .child(text_measured("welcome lede", line))
                .into_any_element(),
        ]);
        asked
    }

    /// The account, with the way past it.
    fn account_screen(&self, palette: Palette, cx: &mut Context<Self>) -> Div {
        let field = |name: &'static str, id: &'static str, field: &Entity<InputState>| {
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(meta_line(name.to_string(), palette))
                .child(
                    div()
                        .debug_selector(move || id.to_string())
                        .child(kit_input(field)),
                )
        };
        let sign_in = Button::new("welcome sign in")
            .primary()
            .w_full()
            .label(match self.signing_in {
                true => "Signing in",
                false => "Sign in",
            })
            .when(!self.signing_in, |el| el.child(Kbd::label("↵")))
            .loading(self.signing_in)
            .disabled(self.signing_in)
            .debug_selector(|| "welcome sign in".to_string())
            .on_click(cx.listener(|this, _, window, cx| this.sign_in_account(window, cx)));
        let make = kit_link("welcome make account".to_string(), "Make an account").on_click(
            cx.listener(|this, _, _, cx| {
                (this.means.open.clone())(SIGN_UP, cx);
                this.welcome.making = true;
                cx.notify();
            }),
        );
        let form = div()
            .pt_6()
            .flex()
            .flex_col()
            .gap_3()
            .child(field("Email", "welcome email", &self.email))
            .child(field("Password", "welcome password", &self.password))
            .child(sign_in)
            .children(self.welcome.said.clone().map(|why| {
                div()
                    .text_color(palette.warn)
                    .debug_selector(|| "welcome said".to_string())
                    .child(text_measured("welcome said", why))
            }))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_baseline()
                            .gap_x_1()
                            .child(meta_line("New to yardr?".to_string(), palette))
                            .child(make),
                    )
                    .children(self.welcome.making.then(|| {
                        meta_line(
                            "Make it on the page that opened, then sign in here.".to_string(),
                            palette,
                        )
                        .debug_selector(|| "welcome making".to_string())
                    })),
            );
        // Come back to, with an account signed in to, it says whose.
        let (words, past) = match &self.account {
            Some(signed) => (format!("Signed in as {}.", signed.account), "Go on"),
            None => (
                "You can sign in later, when you pair your phone.".to_string(),
                "Not now",
            ),
        };
        let past = div()
            .pt_3()
            .border_t_1()
            .border_color(palette.line)
            .flex()
            .items_baseline()
            .justify_between()
            .gap_3()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(rems(TYPE_META))
                    .text_color(palette.faint)
                    .child(text_measured("welcome later", words)),
            )
            .child(
                kit_link("welcome not now".to_string(), past)
                    .text_size(rems(TYPE_BODY))
                    .on_click(cx.listener(|this, _, _, cx| this.welcome_to(At::Yard, cx))),
            );
        let mut parts = self.asked(
            Some("1 of 3".to_string()),
            "Sign in to yardr",
            "Your account at my.yardr.dev lets you reach your yard from your phone, and keeps any hosted yards. A yard on this computer needs no account.",
            palette,
            cx,
        );
        parts.push(form.into_any_element());
        self.question(FORM, keys::SETUP_CONTEXT, parts, Some(past), cx)
    }

    /// Where the yard runs: made here, whose getting ready stands in its
    /// row, or one that exists. At its foot the details of what was looked
    /// for and not found.
    fn yard_screen(&self, palette: Palette, cx: &mut Context<Self>) -> Div {
        let working = self.first_run.is_some();
        let here = Button::new("way here")
            .primary()
            .label("Make a yard here")
            .child(Kbd::label("↵"))
            .debug_selector(|| "way here".to_string())
            .on_click(cx.listener(|this, _, window, cx| this.set_up_here(window, cx)));
        let connect = Button::new("welcome connect")
            .outline()
            .label("Connect")
            .disabled(working)
            .debug_selector(|| "welcome connect".to_string())
            .on_click(cx.listener(|this, _, _, cx| this.welcome_to(At::Connect, cx)));
        let puts = match cfg!(target_os = "macos") {
            true => {
                "Puts yardr and herdr, the program that runs the agents, on this computer when you press. Nothing downloads before that. If git is missing, Apple's own window offers it."
            }
            false => {
                "Puts yardr and herdr, the program that runs the agents, on this computer when you press. Nothing downloads before that."
            }
        };
        let step = match &self.account {
            Some(signed) => format!("2 of 3 · signed in as {}", signed.account),
            None => "2 of 3".to_string(),
        };
        let mut parts = self.asked(
            Some(step),
            "Where should your yard run?",
            "A yard is where your agents work, with a yardmaster you talk to who hands them the work.",
            palette,
            cx,
        );
        parts.push(
            ways(palette)
                .child(way(
                    "On this computer",
                    puts,
                    (!working).then_some(here),
                    self.first_run
                        .clone()
                        .map(IntoElement::into_any_element)
                        .into_iter()
                        .collect(),
                    palette,
                ))
                .child(way(
                    "A yard that exists",
                    "Another one on this computer, one at an address, or a hosted one. It brings its own agents.",
                    Some(connect),
                    Vec::new(),
                    palette,
                ))
                .into_any_element(),
        );
        parts.push(self.details(palette, cx).into_any_element());
        self.question(COLUMN, keys::WELCOME_CONTEXT, parts, None, cx)
    }

    /// The error and where the yard was looked for, shut at first, on a
    /// quiet link with its key.
    fn details(&self, palette: Palette, cx: &mut Context<Self>) -> Div {
        let open = self.away_details;
        let line = |what: &'static str, words: String| {
            meta_line(words.clone(), palette).debug_selector(move || format!("away details {what}"))
        };
        div()
            .pt_4()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        kit_link(
                            "away details".to_string(),
                            format!("{} details", if open { "▾" } else { "▸" }),
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_away_details(cx))),
                    )
                    .child(Kbd::label("d")),
            )
            .children(
                self.down
                    .clone()
                    .filter(|_| open)
                    .map(|why| line("why", why)),
            )
            .children(
                self.client
                    .as_ref()
                    .filter(|_| open)
                    .map(|client| line("place", client.place())),
            )
    }

    /// The ways to a yard that exists, each with its fields under its row
    /// once it is taken. A hosted yard's device is paired there too, after
    /// its sign-in.
    fn connect_screen(&self, palette: Palette, cx: &mut Context<Self>) -> Div {
        let busy = self.pairing || self.signing_in;
        let hosted = self.hosted_label(cx);
        let rows = [
            (
                "way near",
                "Another yard on this computer",
                "One that was made in a folder other than the usual one.",
                "Open",
                Adding::Near,
            ),
            (
                "way far",
                "A yard at an address",
                "Its address, and the code its owner reads you.",
                "Pair",
                Adding::Far,
            ),
            (
                "way hosted",
                "A hosted yard",
                "Kept in an account at my.yardr.dev.",
                hosted,
                Adding::Hosted,
            ),
        ];
        let mut parts = vec![
            div()
                .flex()
                .pb_3()
                .child(
                    kit_link("welcome back".to_string(), "← Where your yard runs").on_click(
                        cx.listener(|this, _, window, cx| {
                            // Out of a way's fields first, as esc is.
                            if this.adding.is_some() {
                                this.leave_adding(window, cx);
                            }
                            if this.asks(cx) == Some(At::Connect) {
                                this.welcome_to(At::Yard, cx);
                            }
                        }),
                    ),
                )
                .into_any_element(),
        ];
        parts.extend(self.asked(
            None,
            "Connect to a yard that exists",
            "It has its agents already, so you go straight to its yardmaster.",
            palette,
            cx,
        ));
        let mut list = ways(palette);
        for (id, name, line, label, adding) in rows {
            // The code of a hosted yard that was just added is its row's.
            let open = self.adding.as_ref() == Some(&adding)
                || (adding == Adding::Hosted && matches!(self.adding, Some(Adding::Again(_))));
            let button =
                Button::new(id)
                    .outline()
                    .label(label)
                    .selected(open)
                    .disabled(busy || self.welcome.pairs.is_some())
                    .debug_selector(move || id.to_string())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.add_yard(adding.clone(), window, cx)
                    }))
                    .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default());
            let under = match open {
                true => self.yard_asked(palette, cx),
                false => Vec::new(),
            };
            list = list.child(way(name, line, Some(button), under, palette));
        }
        parts.push(list.into_any_element());
        if self.answers_under_adding() {
            parts.push(
                meta_line(
                    "This yard answers again: esc opens it.".to_string(),
                    palette,
                )
                .pt_3()
                .debug_selector(|| "away answers".to_string())
                .into_any_element(),
            );
        }
        // What came of a way that stands open no longer.
        if self.adding.is_none() {
            parts.push(
                div()
                    .pt_3()
                    .children(self.yard_asked(palette, cx))
                    .into_any_element(),
            );
        }
        self.question(COLUMN, keys::SETUP_CONTEXT, parts, None, cx)
    }
}

/// The rows of a question, ruled apart from what is over them.
fn ways(palette: Palette) -> Div {
    div()
        .mt_5()
        .border_t_1()
        .border_color(palette.line)
        .flex()
        .flex_col()
}

/// A row: its name with a line under it, its button at the right, or under
/// them where there is no room, and what it opened under those.
fn way(
    name: &'static str,
    line: &'static str,
    button: Option<Button>,
    under: Vec<AnyElement>,
    palette: Palette,
) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_2()
        .py_3()
        .border_b_1()
        .border_color(palette.line)
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap_x_4()
                .gap_y_1p5()
                .child(
                    div()
                        .flex_1()
                        .min_w(rems(14.))
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            div()
                                .text_size(rems(TYPE_LABEL))
                                .font_weight(FontWeight::MEDIUM)
                                .child(name),
                        )
                        .child(
                            div()
                                .text_size(rems(TYPE_META))
                                .text_color(palette.faint)
                                .child(text_measured(name, line)),
                        ),
                )
                .children(button.map(|button| div().flex_none().child(button))),
        )
        .children(under)
}
