// Copyright (c) 2026 Surd contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The window.

use crate::engine::{Engine, Outcome};
use crate::evaluate::FUNCTIONS;
use crate::worker::{Reply, Request, Row};
use gtk::prelude::*;
use gtk::{gdk, gio, glib, pango};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

const APP_ID: &str = "io.github.solesoul.Surd";
const STYLE: &str = include_str!("style.css");

/// How long a calculation may take while typing, and after Enter
const TYPING_TIME: Duration = Duration::from_secs(2);
const ENTER_TIME: Duration = Duration::from_secs(20);
/// How long the typing has to pause
const PAUSE: Duration = Duration::from_millis(40);
const DIGITS: [usize; 5] = [10, 20, 50, 100, 500];

/// What a key shows, and what it types: the cursor or the selection goes
/// where the | is
type Key = (&'static str, &'static str);

const BACKSPACE: &str = "⌫";
const ENTER: &str = "=";
#[rustfmt::skip]
const DIGIT_KEYS: [Key; 20] = [
    ("(", "("), (")", ")"), (",", ", "), (BACKSPACE, ""),
    ("7", "7"), ("8", "8"), ("9", "9"), ("÷", "/"),
    ("4", "4"), ("5", "5"), ("6", "6"), ("×", "*"),
    ("1", "1"), ("2", "2"), ("3", "3"), ("−", "-"),
    ("0", "0"), (".", "."), (ENTER, ""), ("+", "+"),
];
#[rustfmt::skip]
const PAGES: [(&str, [Key; 20]); 3] = [
    ("Functions", [
        ("x<sup>y</sup>", "^"), ("√", "√"), ("∛", "∛"), ("e<sup>x</sup>", "e^"),
        ("ln", "ln(|)"), ("log", "log(|)"), ("log<sub>2</sub>", "log2(|)"), ("log<sub>b</sub>", "log(|, b)"),
        ("sin", "sin(|)"), ("cos", "cos(|)"), ("tan", "tan(|)"), ("π", "π"),
        ("asin", "asin(|)"), ("acos", "acos(|)"), ("atan", "atan(|)"), ("e", "e"),
        ("x!", "!"), ("abs", "abs(|)"), ("°", "°"), ("ans", "ans"),
    ]),
    ("Whole numbers", [
        ("mod", " mod "), ("gcd", "gcd(|, )"), ("lcm", "lcm(|, )"), ("inverse", "modinv(|, )"),
        ("C(n,k)", "C(|, )"), ("P(n,k)", "P(|, )"), ("n!", "!"), ("fib", "fib(|)"),
        ("prime?", "isprime(|)"), ("factor", "factor(|)"), ("φ(n)", "phi(|)"), ("next p", "nextprime(|)"),
        ("floor", "floor(|)"), ("ceil", "ceil(|)"), ("round", "round(|)"), ("%", "%"),
        ("Σ", "sum(k, 1, |, k)"), ("Π", "prod(k, 1, |, k)"), ("k", "k"), ("∞", "∞"),
    ]),
    ("Bits", [
        ("and", " and "), ("or", " or "), ("xor", " xor "), ("not", "not(|)"),
        ("&lt;&lt;", " << "), ("&gt;&gt;", " >> "), ("ones", "popcount(|)"), ("length", "bitlen(|)"),
        ("hex", "hex(|)"), ("bin", "bin(|)"), ("oct", "oct(|)"), ("base", "base(|, )"),
        ("0x", "0x"), ("0b", "0b"), ("int", "int(|, 32)"), ("uint", "uint(|, 32)"),
        ("double", "double(|)"), ("float32", "float32(|)"), ("&lt;", " < "), ("=", " = "),
    ]),
];
/// Typed first, these go on from the last result
const CONTINUES: [&str; 15] =
    ["+", "-", "*", "/", "^", "!", "%", "&", "|", "<", ">", "×", "÷", "−", "°"];
const WRITING: [&str; 5] = [
    "2^10  5!  √2  17 mod 5  2π  30°  5%  1.5e-7",
    "a & b, a | b, a xor b, ~a, 1 << 8, 0xFF, 0b101, 0o17",
    "Compare with = ≠ < ≤ > ≥, as in e^π > π^e",
    "x = 5 names a value; ans is the last result",
    "Up and Down bring back earlier formulas, Esc clears",
];

/// Names and numbers, as the engine writes them
type Variables = Vec<(String, String)>;

#[derive(Clone, Copy, PartialEq)]
enum When {
    Typing,
    Entered,
    /// Entered before a setting changed
    Again,
}

struct Window {
    window: gtk::ApplicationWindow,
    entry: gtk::Entry,
    history: gtk::Box,
    history_scroll: gtk::ScrolledWindow,
    result: gtk::Box,
    display: gtk::Box,
    engine: Engine,
    variables: RefCell<Variables>,
    degrees: Cell<bool>,
    digits: Cell<usize>,
    /// What was entered, for the up and down keys, and the place in it
    typed: RefCell<Vec<String>>,
    place: Cell<usize>,
    /// The formula entered last, with the variables it was worked out with
    entered: RefCell<Option<(String, Variables)>>,
    before: RefCell<String>,
    typing: Cell<Option<glib::SourceId>>,
    /// The buttons that type a character
    buttons: RefCell<HashMap<char, Vec<gtk::Button>>>,
    /// The keyboard's keys that hold buttons down
    held: RefCell<HashMap<u32, Vec<gtk::Button>>>,
}

fn label(text: &str, classes: &[&str]) -> gtk::Label {
    let label = gtk::Label::builder()
        .label(text)
        .xalign(0.0)
        .wrap(true)
        .wrap_mode(pango::WrapMode::WordChar)
        .natural_wrap_mode(gtk::NaturalWrapMode::None)
        .build();
    for class in classes {
        label.add_css_class(class);
    }
    label
}

fn marked_up(text: &str, classes: &[&str]) -> gtk::Label {
    let label = label("", classes);
    label.set_markup(&on_whole_pixels(text, font_height(classes)));
    label
}

fn empty(container: &gtk::Box) {
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }
}

fn scrolled(child: &impl IsA<gtk::Widget>, height: i32) -> gtk::ScrolledWindow {
    gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .min_content_height(height)
        .child(child)
        .build()
}

fn column(spacing: i32) -> gtk::Box {
    gtk::Box::new(gtk::Orientation::Vertical, spacing)
}

/// About the height of the font in pixels, as in the style
fn font_height(classes: &[&str]) -> f64 {
    let Some(settings) = gtk::Settings::default() else { return 13.0 };
    let name = settings.gtk_font_name().unwrap_or_default();
    let font = pango::FontDescription::from_string(&name);
    let size = f64::from(font.size()) / f64::from(pango::SCALE);
    let dpi = f64::from(settings.gtk_xft_dpi()) / 1024.0;
    let dpi = if dpi > 0.0 { dpi } else { 96.0 };
    let height = if font.is_size_absolute() { size } else { size * dpi / 72.0 };
    let scale = match classes {
        c if c.contains(&"surd-line") => 1.45,
        c if c.contains(&"surd-formula") => 1.1,
        _ => 1.0,
    };
    if height > 0.0 { height * scale } else { 13.0 * scale }
}

/// Raises and lowers small text by whole pixels, for a font of this height.
/// Between pixels it's blurred, and GTK doesn't redraw its outer rows
fn on_whole_pixels(markup: &str, height: f64) -> String {
    // how much of its own font's height a raised or lowered part moves
    const UP: f64 = 0.32;
    const DOWN: f64 = 0.1;
    const SMALLER: f64 = 0.78;
    let pixels = |x: f64| x.round().max(1.0) as i32;
    let small = |rise: i32| format!("<span size=\"78%\" rise=\"{}\">", rise * pango::SCALE);
    let (mut out, mut rises, mut rest) = (String::new(), vec![], markup);
    while let Some(start) = rest.find('<') {
        let end = rest[start..].find('>').map_or(rest.len(), |n| start + n + 1);
        let tag = &rest[start..end];
        out += &rest[..start];
        rest = &rest[end..];
        let now = rises.last().copied().unwrap_or(0);
        match tag {
            "<sup>" => {
                rises.push(now + pixels(height * UP));
                out += &small(now + pixels(height * UP));
            }
            "<sub>" => {
                rises.push(now - pixels(height * DOWN));
                out += &small(now - pixels(height * DOWN));
            }
            // a tower's upper floors, which don't get smaller
            r#"<span baseline_shift="superscript">"# => {
                let rise = now + pixels(height * SMALLER * UP);
                rises.push(rise);
                out += &format!("<span rise=\"{}\">", rise * pango::SCALE);
            }
            "</sup>" | "</sub>" | "</span>" => {
                rises.pop();
                out += "</span>";
            }
            _ => {
                rises.push(now);
                out += tag;
            }
        }
    }
    out + rest
}

/// The panel that lists the functions
fn reference() -> gtk::Popover {
    let content = column(4);
    content.set_width_request(440);
    content.set_margin_start(8);
    content.set_margin_end(8);
    content.set_margin_top(8);
    content.set_margin_bottom(8);
    let heading = |text: &str| {
        let label = label(text, &["heading"]);
        label.set_margin_top(8);
        content.append(&label);
    };
    heading("Writing formulas");
    for text in WRITING {
        content.append(&label(text, &[]));
    }
    let mut groups: Vec<&str> = FUNCTIONS.iter().map(|f| f.group).collect();
    groups.dedup();
    for group in groups {
        heading(group);
        let functions: Vec<_> = FUNCTIONS.iter().filter(|f| f.group == group).collect();
        if functions.iter().all(|f| f.about.is_empty()) {
            let names: Vec<_> = functions.iter().map(|f| f.names[0]).collect();
            content.append(&label(&names.join("  "), &[]));
            continue;
        }
        let grid = gtk::Grid::builder().column_spacing(12).row_spacing(2).build();
        for (i, f) in functions.iter().enumerate() {
            grid.attach(&label(f.names[0], &["monospace"]), 0, i as i32, 1, 1);
            let about = label(f.about, &["dim-label"]);
            about.set_hexpand(true);
            grid.attach(&about, 1, i as i32, 1, 1);
        }
        content.append(&grid);
    }
    let popover = gtk::Popover::builder().child(&scrolled(&content, 480)).build();
    popover.add_css_class("surd-reference");
    popover
}

impl Window {
    fn new(app: &gtk::Application) -> Rc<Window> {
        let history = column(6);
        history.set_valign(gtk::Align::End);
        history.add_css_class("surd-history");
        let history_scroll = scrolled(&history, 60);
        history_scroll.set_vexpand(true);
        let entry =
            gtk::Entry::builder().placeholder_text("Type a formula, like 2^100 or ln(e^3)").build();
        entry.add_css_class("surd-entry");
        // with room for the scrollbar beside the copy buttons
        let result = column(4);
        result.set_margin_end(12);

        let this = Rc::new(Window {
            window: gtk::ApplicationWindow::builder()
                .application(app)
                .title("Surd Calculator")
                .default_width(560)
                .default_height(760)
                .build(),
            entry,
            history,
            history_scroll,
            result,
            display: column(6),
            engine: Engine::default(),
            variables: RefCell::default(),
            degrees: Cell::new(false),
            digits: Cell::new(20),
            typed: RefCell::default(),
            place: Cell::new(0),
            entered: RefCell::default(),
            before: RefCell::default(),
            typing: Cell::new(None),
            buttons: RefCell::default(),
            held: RefCell::default(),
        });
        this.engine.start();

        let display = &this.display;
        display.add_css_class("surd-display");
        display.append(&this.history_scroll);
        display.append(&this.entry);
        // of one height, so that the entry stays in place while typing
        display.append(&scrolled(&this.result, 215));
        let body = column(9);
        body.add_css_class("surd-body");
        body.append(&this.toolbar());
        body.append(display);
        body.append(&this.keypad());
        this.window.set_child(Some(&body));
        this.connect();
        this.entry.grab_focus();
        this
    }

    /// A function of the window, for a signal. The window owns the widgets
    /// that hold it, so it holds the window weakly
    fn on<A>(self: &Rc<Self>, f: impl Fn(&Rc<Self>, A) + 'static) -> impl Fn(A) + 'static {
        let this = Rc::downgrade(self);
        move |argument| {
            if let Some(this) = this.upgrade() {
                f(&this, argument);
            }
        }
    }

    fn connect(self: &Rc<Self>) {
        let changed = self.on(|this, ()| this.on_changed());
        self.entry.connect_changed(move |_| changed(()));
        let enter = self.on(|this, ()| this.enter());
        self.entry.connect_activate(move |_| enter(()));
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let this = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, code, _| match this.upgrade() {
            Some(this) => this.on_key(key, code),
            None => glib::Propagation::Proceed,
        });
        let release = self.on(|this, code| this.release(code));
        keys.connect_key_released(move |_, _, code, _| release(code));
        self.entry.add_controller(keys);
        // what is typed goes to the formula, wherever the focus is
        let others = gtk::EventControllerKey::new();
        let this = Rc::downgrade(self);
        others.connect_key_pressed(move |keys, key, code, _| {
            let Some(this) = this.upgrade() else { return glib::Propagation::Proceed };
            let Some(text) = this.entry.delegate().and_downcast::<gtk::Text>() else {
                return glib::Propagation::Proceed;
            };
            if text.has_focus() {
                return glib::Propagation::Proceed;
            }
            if this.on_key(key, code) == glib::Propagation::Proceed && !keys.forward(&text) {
                return glib::Propagation::Proceed;
            }
            this.entry.grab_focus_without_selecting();
            glib::Propagation::Stop
        });
        self.window.add_controller(others);
        let release_all = self.on(|this, ()| {
            let codes: Vec<u32> = this.held.borrow().keys().copied().collect();
            codes.into_iter().for_each(|code| this.release(code));
        });
        set_sharp_text(self.window.scale_factor() == 1);
        self.window.connect_scale_factor_notify(|w| set_sharp_text(w.scale_factor() == 1));
        self.window.connect_is_active_notify(move |_| release_all(()));
        // this keeps the window's data for as long as the window is there
        let this = RefCell::new(Some(self.clone()));
        self.window.connect_close_request(move |_| {
            if let Some(this) = this.take() {
                this.engine.stop();
            }
            glib::Propagation::Proceed
        });
    }

    // ---- the parts

    fn toolbar(self: &Rc<Self>) -> gtk::Box {
        let bar = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let angle = gtk::DropDown::from_strings(&["Radians", "Degrees"]);
        angle.set_tooltip_text(Some("What sin, cos and tan take"));
        let on_angle = self.on(|this, selected| {
            this.degrees.set(selected == 1);
            this.on_setting();
        });
        angle.connect_selected_notify(move |d| on_angle(d.selected()));
        let texts = DIGITS.map(|n| format!("{n} digits"));
        let digits = gtk::DropDown::from_strings(&texts.each_ref().map(String::as_str));
        digits.set_selected(1);
        digits.set_tooltip_text(Some("How many digits to work out of numbers that don't end"));
        let on_digits = self.on(|this, selected: u32| {
            this.digits.set(DIGITS.get(selected as usize).copied().unwrap_or(20));
            this.on_setting();
        });
        digits.connect_selected_notify(move |d| on_digits(d.selected()));
        let clear = gtk::Button::from_icon_name("edit-clear-all-symbolic");
        clear.set_tooltip_text(Some("Clear the history"));
        let on_clear = self.on(|this, ()| {
            empty(&this.history);
            this.typed.borrow_mut().clear();
            this.place.set(0);
            this.entry.grab_focus();
        });
        clear.connect_clicked(move |_| on_clear(()));
        let reference = reference();
        let on_closed = self.on(|this, ()| {
            this.entry.grab_focus_without_selecting();
        });
        reference.connect_closed(move |_| on_closed(()));
        let functions = gtk::MenuButton::builder().label("Reference").popover(&reference).build();
        let space = gtk::Box::builder().hexpand(true).build();
        let parts: [&gtk::Widget; 5] = [
            angle.upcast_ref(),
            digits.upcast_ref(),
            space.upcast_ref(),
            clear.upcast_ref(),
            functions.upcast_ref(),
        ];
        for part in parts {
            if part != &space {
                part.add_css_class("surd-tool");
            }
            bar.append(part);
        }
        bar
    }

    fn keypad(self: &Rc<Self>) -> gtk::Box {
        let stack = gtk::Stack::builder().hexpand(true).build();
        for (title, keys) in &PAGES {
            stack.add_titled(&self.keys(keys, false), Some(title), title);
        }
        let switcher = gtk::StackSwitcher::builder().stack(&stack).build();
        switcher.add_css_class("surd-pages");
        let pads = gtk::Box::builder().spacing(12).homogeneous(true).build();
        pads.append(&stack);
        pads.append(&self.keys(&DIGIT_KEYS, true));
        let keypad = column(6);
        keypad.append(&switcher);
        keypad.append(&pads);
        keypad
    }

    fn keys(self: &Rc<Self>, keys: &'static [Key], digits: bool) -> gtk::Grid {
        let grid = gtk::Grid::builder()
            .row_spacing(5)
            .column_spacing(6)
            .column_homogeneous(true)
            .row_homogeneous(true)
            .build();
        for (i, &(text, typed)) in keys.iter().enumerate() {
            let button = gtk::Button::builder().focus_on_click(false).hexpand(true).build();
            button.set_child(Some(&{
                let label = gtk::Label::new(None);
                label.set_markup(&on_whole_pixels(text, font_height(&[])));
                label
            }));
            button.add_css_class("surd-key");
            if digits {
                button.add_css_class("surd-digit");
                if text == ENTER {
                    button.add_css_class("surd-equals");
                } else if !text.starts_with(|c: char| c.is_ascii_digit() || c == '.') {
                    button.add_css_class("surd-operator");
                }
            }
            let press = self.on(move |this, ()| match (text, typed) {
                (BACKSPACE, "") => this.backspace(),
                (_, "") => this.enter(),
                _ => this.type_text(typed),
            });
            button.connect_clicked(move |_| press(()));
            let types = match (text, typed) {
                (BACKSPACE, "") => "\u{8}",
                (_, "") => "\r",
                _ => typed.trim(),
            };
            let mut characters = types.chars();
            if let (Some(c), None) = (characters.next(), characters.next()) {
                self.buttons.borrow_mut().entry(c).or_default().push(button.clone());
            }
            grid.attach(&button, i as i32 % 4, i as i32 / 4, 1, 1);
        }
        grid
    }

    // ---- typing

    /// The formula, without the spaces around it
    fn text(&self) -> String {
        self.entry.text().trim().to_string()
    }

    /// Types what a key says, around the selection if it's a function
    fn type_text(&self, text: &str) {
        let mut chosen = String::new();
        if let Some((start, end)) = self.entry.selection_bounds() {
            chosen = self.entry.chars(start, end).into();
            self.entry.delete_selection();
        }
        let mut at = self.entry.position();
        let (text, cursor) = match text.split_once('|') {
            Some((before, after)) if text.len() > 1 => {
                let before = format!("{before}{chosen}");
                let cursor = before.chars().count();
                (before + after, cursor)
            }
            _ => (text.to_string(), text.chars().count()),
        };
        let start = at;
        self.entry.insert_text(&text, &mut at);
        self.entry.grab_focus_without_selecting();
        self.entry.set_position(start + cursor as i32);
    }

    fn backspace(&self) {
        if self.entry.selection_bounds().is_some() {
            self.entry.delete_selection();
        } else {
            let at = self.entry.position();
            if at > 0 {
                self.entry.delete_text(at - 1, at);
            }
        }
        self.entry.grab_focus_without_selecting();
    }

    /// The key on the screen goes down with the one on the keyboard
    fn press(&self, key: gdk::Key, code: u32) {
        let c = match key {
            gdk::Key::BackSpace => Some('\u{8}'),
            gdk::Key::Return | gdk::Key::KP_Enter => Some('\r'),
            key => key.to_unicode(),
        };
        let buttons = c.and_then(|c| self.buttons.borrow().get(&c).cloned());
        if let Some(buttons) = buttons
            && !self.held.borrow().contains_key(&code)
        {
            buttons.iter().for_each(|b| b.add_css_class("surd-pressed"));
            self.held.borrow_mut().insert(code, buttons);
        }
    }

    fn release(&self, code: u32) {
        let buttons = self.held.borrow_mut().remove(&code);
        for button in buttons.into_iter().flatten() {
            button.remove_css_class("surd-pressed");
        }
    }

    fn on_key(&self, key: gdk::Key, code: u32) -> glib::Propagation {
        self.press(key, code);
        match key {
            gdk::Key::Escape => self.entry.set_text(""),
            gdk::Key::Up | gdk::Key::Down if !self.typed.borrow().is_empty() => {
                let last = self.typed.borrow().len();
                let place = self.place.get();
                let place = if key == gdk::Key::Up {
                    place.saturating_sub(1)
                } else {
                    (place + 1).min(last)
                };
                self.place.set(place);
                let text = self.typed.borrow().get(place).cloned().unwrap_or_default();
                self.entry.set_text(&text);
                self.entry.set_position(-1);
            }
            _ => return glib::Propagation::Proceed,
        }
        glib::Propagation::Stop
    }

    fn on_changed(self: &Rc<Self>) {
        let text = self.entry.text().to_string();
        let before = self.before.replace(text.clone());
        let has_answer = self.variables.borrow().iter().any(|(name, _)| name == "ans");
        if before.is_empty() && has_answer && CONTINUES.contains(&text.trim()) {
            // not while the entry is in the middle of this change
            let go_on = self.on(|this, text: String| {
                if this.entry.text().starts_with(&text) {
                    let at = this.entry.position();
                    this.entry.insert_text("ans", &mut 0);
                    this.entry.set_position(at + 3);
                }
            });
            glib::idle_add_local_once(move || go_on(text));
        }
        self.stop_typing();
        let calculate = self.on(|this, ()| {
            this.typing.set(None);
            let text = this.text();
            if !text.is_empty() {
                this.calculate(text, When::Typing);
            }
        });
        let timer = glib::timeout_add_local_once(PAUSE, move || calculate(()));
        self.typing.set(Some(timer));
    }

    fn stop_typing(&self) {
        if let Some(timer) = self.typing.take() {
            timer.remove();
        }
    }

    // ---- calculating

    fn calculate(self: &Rc<Self>, text: String, when: When) {
        let variables = match &*self.entered.borrow() {
            Some((_, variables)) if when == When::Again => variables.clone(),
            _ => self.variables.borrow().clone(),
        };
        let request = Request {
            text: text.clone(),
            degrees: self.degrees.get(),
            digits: self.digits.get(),
            variables: variables.clone(),
        };
        let time = if when == When::Typing { TYPING_TIME } else { ENTER_TIME };
        let on_outcome =
            self.on(move |this, outcome| this.on_outcome(&text, &variables, when, outcome));
        self.engine.ask(request, time, on_outcome);
    }

    fn enter(self: &Rc<Self>) {
        let text = self.text();
        if !text.is_empty() {
            self.stop_typing();
            self.calculate(text, When::Entered);
        }
    }

    fn on_setting(self: &Rc<Self>) {
        self.again();
        // so that typing goes on, once the menu gave the focus back
        let focus = self.on(|this, ()| {
            this.entry.grab_focus_without_selecting();
        });
        glib::timeout_add_local_once(Duration::from_millis(50), move || focus(()));
    }

    fn again(self: &Rc<Self>) {
        let text = self.text();
        if !text.is_empty() {
            return self.calculate(text, When::Typing);
        }
        let last = self.entered.borrow().as_ref().map(|(text, _)| text.clone());
        if let Some(text) = last {
            self.calculate(text, When::Again);
        }
    }

    fn on_outcome(
        self: &Rc<Self>,
        text: &str,
        variables: &Variables,
        when: When,
        outcome: Outcome,
    ) {
        let entered = when != When::Typing;
        let seconds = ENTER_TIME.as_secs();
        let reply = match outcome {
            Outcome::Answer(Ok(reply)) => reply,
            Outcome::Answer(Err((why, place))) => return self.show_error(&why, place, entered),
            Outcome::Timeout => {
                let why = if entered {
                    format!("No result after {seconds} seconds, so it was stopped")
                } else {
                    format!("This takes a while. Press Enter to give it {seconds} seconds")
                };
                return self.show_error(&why, None, entered);
            }
        };
        // an operator after Enter goes on from the result, which is of the
        // variables before it
        let typed = self.text();
        if !entered || typed == text || typed.is_empty() {
            self.show_result(&reply);
        }
        match when {
            When::Typing => return,
            When::Entered => {
                self.entered.replace(Some((text.into(), variables.clone())));
                self.typed.borrow_mut().push(text.into());
                self.place.set(self.typed.borrow().len());
            }
            // in place of the result with the other setting
            When::Again => {
                if let Some(last) = self.history.last_child() {
                    self.history.remove(&last);
                }
            }
        }
        self.add_history(text, &reply);
        if !reply.value.is_empty() {
            for name in ["ans", &reply.name] {
                if !name.is_empty() {
                    let mut variables = self.variables.borrow_mut();
                    variables.retain(|(n, _)| n != name);
                    variables.push((name.into(), reply.value.clone()));
                }
            }
        }
        if self.text() == text {
            self.entry.set_text("");
            self.stop_typing();
        }
    }

    /// Draws all of the display again. GTK draws only what it takes for
    /// changed, which can leave a row of pixels of the last result, or miss
    /// one of the new. Once for each result: twice in a frame is no change
    fn redraw(&self) {
        // its color with it can't be told from the one without
        if self.display.has_css_class("surd-other") {
            self.display.remove_css_class("surd-other");
        } else {
            self.display.add_css_class("surd-other");
        }
    }

    fn show_error(&self, why: &str, place: Option<usize>, entered: bool) {
        self.redraw();
        empty(&self.result);
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        if entered {
            row.append(&gtk::Image::from_icon_name("dialog-warning-symbolic"));
        }
        row.append(&label(why, if entered { &[] } else { &["dim-label"] }));
        self.result.append(&row);
        if let Some(place) = place.filter(|_| entered) {
            // in the text as it was typed, with the spaces before it
            let text = self.entry.text();
            let spaces = text.chars().take_while(|c| c.is_whitespace()).count();
            self.entry.set_position((place + spaces) as i32);
        }
    }

    fn show_result(&self, reply: &Reply) {
        self.redraw();
        empty(&self.result);
        self.result.append(&marked_up(&reply.formula, &["dim-label", "surd-formula"]));
        let grid = gtk::Grid::builder().column_spacing(10).build();
        for (i, row) in reply.lines.iter().enumerate() {
            let relation = gtk::Label::builder().label(&row[0]).valign(gtk::Align::Start).build();
            relation.add_css_class("surd-relation");
            grid.attach(&relation, 0, i as i32, 1, 1);
            self.value_row(&grid, i as i32, row, &["surd-line"]);
        }
        self.result.append(&grid);
        for note in &reply.notes {
            self.result.append(&label(note, &["dim-label"]));
        }
        if reply.rows.is_empty() {
            return;
        }
        let grid = gtk::Grid::builder().column_spacing(12).build();
        for (i, row) in reply.rows.iter().enumerate() {
            let name = label(&row[0], &["dim-label"]);
            name.set_wrap(false);
            // beside the first line of a long value
            name.set_valign(gtk::Align::Baseline);
            name.set_yalign(0.0);
            grid.attach(&name, 0, i as i32, 1, 1);
            self.value_row(&grid, i as i32, row, &[]);
        }
        self.result.append(&grid);
    }

    fn value_row(&self, grid: &gtk::Grid, i: i32, [_, markup, copy]: &Row, classes: &[&str]) {
        let value = marked_up(markup, classes);
        value.set_selectable(true);
        value.set_focusable(false);
        value.set_hexpand(true);
        value.set_valign(gtk::Align::Baseline);
        grid.attach(&value, 1, i, 1, 1);
        let button = gtk::Button::builder()
            .icon_name("edit-copy-symbolic")
            .tooltip_text("Copy")
            .focus_on_click(false)
            .valign(gtk::Align::Start)
            .build();
        button.add_css_class("flat");
        button.add_css_class("surd-copy");
        let copy = copy.clone();
        button.connect_clicked(move |b| b.clipboard().set_text(&copy));
        grid.attach(&button, 2, i, 1, 1);
    }

    // ---- the history

    fn add_history(self: &Rc<Self>, text: &str, reply: &Reply) {
        let entry = column(0);
        let part = |markup: &str, typed: String, tooltip: &str, classes: &[&str]| {
            let button = gtk::Button::builder()
                .child(&marked_up(markup, classes))
                .tooltip_text(tooltip)
                .focus_on_click(false)
                .build();
            button.add_css_class("flat");
            // without type_text's meaning of |
            let insert = self.on(move |this, ()| this.insert(&typed));
            button.connect_clicked(move |_| insert(()));
            entry.append(&button);
        };
        part(&reply.formula, text.into(), "Type this formula again", &["dim-label"]);
        let results: Vec<String> = reply
            .lines
            .iter()
            .map(|[relation, markup, _]| format!("{relation} {markup}").trim().to_string())
            .collect();
        let results = results.join("  ");
        let exact = reply.lines.first().map(|l| l[2].clone()).unwrap_or_default();
        if exact.chars().count() <= 60 && !reply.value.is_empty() {
            let simple = exact.chars().all(|c| c.is_alphanumeric() || c == '.');
            let typed = if simple { exact } else { format!("({exact})") };
            part(&results, typed, "Type this result", &[]);
        } else {
            let label = marked_up(&results, &[]);
            label.set_margin_start(9);
            entry.append(&label);
        }
        self.history.append(&entry);
        // after it has its size
        let scroll = self.on(|this, ()| {
            let place = this.history_scroll.vadjustment();
            place.set_value(place.upper());
        });
        glib::timeout_add_local_once(Duration::from_millis(50), move || scroll(()));
    }

    fn insert(&self, text: &str) {
        self.entry.delete_selection();
        let mut at = self.entry.position();
        self.entry.insert_text(text, &mut at);
        self.entry.grab_focus_without_selecting();
        self.entry.set_position(at);
    }
}

/// On screens with large pixels, lines of text begin on whole ones: small text
/// is blurred between them
fn set_sharp_text(sharp: bool) {
    let Some(settings) = gtk::Settings::default() else { return };
    settings.set_gtk_hint_font_metrics(sharp);
    // since GTK 4.16 it takes that setting only when told to
    let rendering = settings
        .find_property("gtk-font-rendering")
        .and_then(|p| glib::EnumClass::with_type(p.value_type()))
        .and_then(|values| values.to_value_by_nick(if sharp { "manual" } else { "automatic" }));
    if let Some(rendering) = rendering {
        settings.set_property_from_value("gtk-font-rendering", &rendering);
    }
}

fn on_startup(app: &gtk::Application) {
    if let Some(settings) = gtk::Settings::default() {
        // GTK fades the cursor in and out, which keeps the processor busy
        settings.set_gtk_cursor_blink(false);
    }
    let style = gtk::CssProvider::new();
    style.load_from_data(STYLE);
    if let Some(display) = gdk::Display::default() {
        let priority = gtk::STYLE_PROVIDER_PRIORITY_APPLICATION;
        gtk::style_context_add_provider_for_display(&display, &style, priority);
    }
    gtk::Window::set_default_icon_name(APP_ID);
    // formulas go from left to right in every language
    gtk::Widget::set_default_direction(gtk::TextDirection::Ltr);
    let quit = gio::SimpleAction::new("quit", None);
    let weak = app.downgrade();
    quit.connect_activate(move |_, _| {
        for window in weak.upgrade().iter().flat_map(|app| app.windows()) {
            window.close();
        }
    });
    app.add_action(&quit);
    app.set_accels_for_action("app.quit", &["<Control>q"]);
    let new = gio::SimpleAction::new("new", None);
    let weak = app.downgrade();
    new.connect_activate(move |_, _| {
        if let Some(app) = weak.upgrade() {
            app.activate();
        }
    });
    app.add_action(&new);
    app.set_accels_for_action("app.new", &["<Control>n"]);
}

pub fn run() -> glib::ExitCode {
    if std::env::var_os("GSK_RENDERER").is_none() {
        // Drawn by the processor, this small window opens sooner and takes a
        // fraction of the memory, also where the graphics are old
        // SAFETY: there is no other thread yet
        unsafe { std::env::set_var("GSK_RENDERER", "cairo") };
    }
    if let Err(why) = gio::resources_register_include!("surd.gresource") {
        eprintln!("surd: its icon is missing: {why}");
    }
    // GTK finds the icon under this path
    let app = gtk::Application::builder()
        .application_id(APP_ID)
        .resource_base_path("/io/github/solesoul/Surd")
        .build();
    app.connect_startup(on_startup);
    app.connect_activate(|app| Window::new(app).window.present());
    app.run_with_args::<&str>(&[])
}

#[cfg(test)]
mod tests {
    use super::on_whole_pixels;

    #[test]
    fn raised_text_is_on_whole_pixels() {
        let floor = r#"<span baseline_shift="superscript">"#;
        let got = on_whole_pixels(&format!("9<sup>9{floor}9</span></sup> a<sub>2</sub>"), 13.33);
        let wanted = "9<span size=\"78%\" rise=\"4096\">9<span rise=\"7168\">9</span></span> \
                      a<span size=\"78%\" rise=\"-1024\">2</span>";
        assert_eq!(got, wanted);
    }
}
