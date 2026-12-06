//! The assistant pane: a conversation with a model run by Ollama on this
//! computer, which builds and changes the open site through the editor's
//! own operations.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use eframe::egui::{self, Align, Frame, Key, Layout, Margin, RichText, Stroke, Ui};
use serde_json::Value;
use tables_assist::ollama::{self, Found, Ollama};
use tables_assist::{Ask, Event, Model};
use tables_server::Shared;

use crate::inspector::{caption, hint, small_button};
use crate::theme::{body, mono, semi, PAL};

/// One entry of the conversation as the pane shows it.
#[derive(Debug, Clone, PartialEq)]
pub enum Line {
    You(String),
    Assistant(String),
    /// Something the assistant did to the site.
    Did {
        line: String,
        failed: bool,
    },
    Problem(String),
    /// The assistant asks to publish; the person decides.
    Publish {
        answered: bool,
    },
}

/// What the worker sends to the pane.
enum Incoming {
    Found(Found),
    NotFound(String),
    Event(Event),
    Problem(String),
    Finished,
}

#[derive(Default)]
struct Inbox {
    items: Vec<Incoming>,
}

/// What the pane asks of the window after a frame.
#[derive(Default)]
pub struct ChatAsk {
    /// The project was changed: take a fresh look at it.
    pub changed: bool,
    pub preview: bool,
    pub publish: bool,
    pub hide: bool,
    /// The address or the model was changed in the pane.
    pub model: Option<String>,
}

/// The conversation about one site.
pub struct Chat {
    pub lines: Vec<Line>,
    input: String,
    inbox: Arc<Mutex<Inbox>>,
    /// The conversation as the model reads it.
    messages: Arc<Mutex<Vec<Value>>>,
    stop: Arc<AtomicBool>,
    pub busy: bool,
    looking: bool,
    looked: bool,
    pub found: Option<Found>,
    problem: Option<String>,
    /// Never look for Ollama unasked: for tests and pictures of the window.
    pub offline: bool,
}

impl Chat {
    pub fn new(offline: bool) -> Self {
        Chat {
            lines: Vec::new(),
            input: String::new(),
            inbox: Arc::new(Mutex::new(Inbox::default())),
            messages: Arc::new(Mutex::new(tables_assist::conversation())),
            stop: Arc::new(AtomicBool::new(false)),
            busy: false,
            looking: false,
            looked: false,
            found: None,
            problem: None,
            offline,
        }
    }

    /// A conversation for pictures of the window.
    pub fn sample() -> Self {
        let mut chat = Chat::new(true);
        chat.looked = true;
        chat.found = Some(Found {
            base: "http://127.0.0.1:11434".into(),
            place: ollama::Place::Local,
            models: vec!["qwen3:8b".into()],
        });
        chat.lines = vec![
            Line::You("Add a page about my open source projects, with a card for each of the three biggest.".into()),
            Line::Did { line: "Read the site".into(), failed: false },
            Line::Did { line: "Looked at the fields of Cards".into(), failed: false },
            Line::Did { line: "Added page Open source".into(), failed: false },
            Line::Did { line: "Added section Title to Open source".into(), failed: false },
            Line::Did { line: "Added section Cards to Open source".into(), failed: false },
            Line::Did { line: "Changed page Open source".into(), failed: false },
            Line::Assistant("There is a new page, Open source, in the menu. It opens with a title and has three cards: ProcExp, AIV vocal chain and TABLES CMS, each linking to its project page. I also wrote its title and description for search engines. Shall I publish it?".into()),
            Line::You("Yes, publish it.".into()),
            Line::Publish { answered: false },
        ];
        chat
    }

    /// Forgets the conversation: another site was opened.
    pub fn reset(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let (offline, found, looked) = (self.offline, self.found.take(), self.looked);
        *self = Chat::new(offline);
        self.found = found;
        self.looked = looked;
    }

    /// Looks for Ollama afresh the next time the pane shows: its address
    /// may have been changed in the settings.
    pub fn look_again(&mut self) {
        if !self.offline {
            self.looked = false;
        }
    }

    fn send_to_inbox(inbox: &Arc<Mutex<Inbox>>, ctx: &egui::Context, item: Incoming) {
        if let Ok(mut inbox) = inbox.lock() {
            inbox.items.push(item);
        }
        ctx.request_repaint();
    }

    /// Looks for Ollama on a thread of its own.
    pub fn look(&mut self, ctx: &egui::Context, address: &str) {
        if self.looking {
            return;
        }
        self.looking = true;
        self.looked = true;
        self.problem = None;
        let (inbox, ctx, address) = (self.inbox.clone(), ctx.clone(), address.to_string());
        std::thread::spawn(move || {
            let item = match ollama::discover(&address) {
                Ok(found) => Incoming::Found(found),
                Err(error) => Incoming::NotFound(error.to_string()),
            };
            Chat::send_to_inbox(&inbox, &ctx, item);
        });
    }

    /// The model the next message goes to.
    pub fn model(&self, wanted: &str) -> Option<String> {
        ollama::pick_model(&self.found.as_ref()?.models, wanted)
    }

    /// Sends what the person wrote to `model` and lets it work on the site.
    pub fn send(
        &mut self,
        ctx: &egui::Context,
        shared: Shared,
        model: Box<dyn Model + Send>,
        said: String,
    ) -> std::thread::JoinHandle<()> {
        self.lines.push(Line::You(said.clone()));
        self.busy = true;
        self.stop = Arc::new(AtomicBool::new(false));
        let (inbox, messages, stop, ctx) = (
            self.inbox.clone(),
            self.messages.clone(),
            self.stop.clone(),
            ctx.clone(),
        );
        std::thread::spawn(move || {
            let mut messages = messages
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let result = tables_assist::turn(
                model.as_ref(),
                &shared,
                &mut messages,
                &said,
                &stop,
                &mut |event| Chat::send_to_inbox(&inbox, &ctx, Incoming::Event(event)),
            );
            if let Err(error) = result {
                Chat::send_to_inbox(&inbox, &ctx, Incoming::Problem(error.to_string()));
            }
            Chat::send_to_inbox(&inbox, &ctx, Incoming::Finished);
        })
    }

    /// Takes in what the worker has sent since the last frame.
    pub fn poll(&mut self) -> ChatAsk {
        let mut ask = ChatAsk::default();
        let items: Vec<Incoming> = self
            .inbox
            .lock()
            .map(|mut inbox| std::mem::take(&mut inbox.items))
            .unwrap_or_default();
        for item in items {
            match item {
                Incoming::Found(found) => {
                    self.looking = false;
                    self.problem = found
                        .models
                        .is_empty()
                        .then(|| tables_assist::AssistError::NoModels.to_string());
                    self.found = Some(found);
                }
                Incoming::NotFound(problem) => {
                    self.looking = false;
                    self.found = None;
                    self.problem = Some(problem);
                }
                Incoming::Event(Event::Said(words)) => self.lines.push(Line::Assistant(words)),
                Incoming::Event(Event::Did {
                    line,
                    failed,
                    changed,
                }) => {
                    ask.changed |= changed;
                    self.lines.push(Line::Did { line, failed });
                }
                Incoming::Event(Event::Asked(Ask::Preview)) => ask.preview = true,
                Incoming::Event(Event::Asked(Ask::Publish)) => {
                    self.lines.push(Line::Publish { answered: false });
                }
                Incoming::Problem(problem) => self.lines.push(Line::Problem(problem)),
                Incoming::Finished => self.busy = false,
            }
        }
        ask
    }

    /// What was typed, if it is to be sent now.
    fn take_input(&mut self) -> Option<String> {
        let said = self.input.trim().to_string();
        if said.is_empty() || self.busy {
            return None;
        }
        self.input.clear();
        Some(said)
    }
}

fn bubble(ui: &mut Ui, who: &str, words: &str, fill: egui::Color32) {
    Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0, PAL.line))
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            caption(ui, who);
            ui.add(egui::Label::new(RichText::new(words).font(body(12.5)).color(PAL.text)).wrap());
        });
}

/// What the pane needs to know about the site and the settings.
pub struct Context<'a> {
    /// The open site, if any.
    pub shared: Option<&'a Shared>,
    /// The address of Ollama from the settings; empty to look for it.
    pub address: &'a str,
    /// The model from the settings; empty to pick one.
    pub model: &'a str,
    pub can_publish: bool,
}

/// Draws the pane and starts what was asked for in it.
pub fn show(ui: &mut Ui, chat: &mut Chat, context: &Context) -> ChatAsk {
    let mut ask = chat.poll();
    if !chat.looked && !chat.offline {
        chat.look(ui.ctx(), context.address);
    }
    let mut send: Option<String> = None;

    ui.horizontal(|ui| {
        ui.label(RichText::new("Assistant").font(semi(17.0)).color(PAL.text));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if small_button(ui, "Hide")
                .on_hover_text("Bring it back from the header or the View menu.")
                .clicked()
            {
                ask.hide = true;
            }
        });
    });
    // Where the model runs.
    let chosen = chat.model(context.model);
    match (&chat.found, &chat.problem) {
        _ if chat.looking => {
            hint(ui, "Looking for Ollama on this computer and in WSL, and starting it if it is not running…");
        }
        (Some(found), None) => {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("OLLAMA · {}", found.place.text().to_uppercase()))
                        .font(mono(10.0))
                        .color(PAL.ok),
                );
                let current = chosen.clone().unwrap_or_default();
                egui::ComboBox::from_id_salt("assistant-model")
                    .selected_text(RichText::new(&current).font(mono(10.5)))
                    .width(150.0)
                    .show_ui(ui, |ui| {
                        for model in &found.models {
                            if ui.selectable_label(*model == current, model).clicked() {
                                ask.model = Some(model.clone());
                            }
                        }
                    });
            });
        }
        (_, Some(problem)) => {
            ui.add(
                egui::Label::new(RichText::new(problem).font(body(11.5)).color(PAL.warn)).wrap(),
            );
            if small_button(ui, "Look again").clicked() {
                chat.look(ui.ctx(), context.address);
            }
        }
        (None, None) => {
            hint(
                ui,
                "Runs on a model from Ollama on this computer. Nothing leaves it.",
            );
            if small_button(ui, "Look for Ollama").clicked() {
                chat.look(ui.ctx(), context.address);
            }
        }
    }
    ui.add_space(6.0);

    // The box to write in sits at the bottom; the conversation fills the rest.
    egui::Panel::bottom("assistant-input")
        .frame(Frame::new().inner_margin(Margin {
            left: 0,
            right: 0,
            top: 8,
            bottom: 0,
        }))
        .show(ui, |ui| {
            let ready = context.shared.is_some() && chosen.is_some();
            let response = ui.add_enabled(
                ready,
                egui::TextEdit::multiline(&mut chat.input)
                    .hint_text(if context.shared.is_none() {
                        "Open a site first."
                    } else {
                        "Say what to build or change…"
                    })
                    .desired_rows(3)
                    .desired_width(f32::INFINITY)
                    .return_key(egui::KeyboardShortcut::new(
                        egui::Modifiers::SHIFT,
                        Key::Enter,
                    )),
            );
            let entered = response.has_focus()
                && ui.input(|input| input.key_pressed(Key::Enter) && !input.modifiers.shift);
            ui.horizontal(|ui| {
                if chat.busy {
                    if small_button(ui, "Stop").clicked() {
                        chat.stop.store(true, Ordering::Relaxed);
                    }
                    ui.spinner();
                    ui.label(
                        RichText::new("Working…")
                            .font(body(11.5))
                            .color(PAL.text_soft),
                    );
                } else {
                    let send_button = egui::Button::new(
                        RichText::new("Send")
                            .font(semi(12.0))
                            .color(PAL.accent_text),
                    )
                    .fill(PAL.accent);
                    let can = ready && !chat.input.trim().is_empty();
                    if ui.add_enabled(can, send_button).clicked() || (entered && can) {
                        send = chat.take_input();
                    }
                    ui.label(
                        RichText::new("Enter sends, Shift+Enter starts a new line")
                            .font(body(10.5))
                            .color(PAL.text_faint),
                    );
                }
            });
        });

    egui::ScrollArea::vertical()
        .auto_shrink(false)
        .stick_to_bottom(true)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            if chat.lines.is_empty() {
                hint(
                    ui,
                    "The assistant can do everything the editor does: add and arrange pages and sections, write their text, set the branding, the footer, the languages and the SEO of each page, write blog articles, and open the preview. Every step it takes can be undone.",
                );
                ui.add_space(4.0);
                caption(ui, "Try");
                for example in [
                    "Build a three page site for a bakery: home, bread, contact.",
                    "Write an SEO title and description for every page.",
                    "Add a contact section to the home page.",
                ] {
                    let button = egui::Button::new(
                        RichText::new(example).font(body(12.0)).color(PAL.text_soft),
                    )
                    .wrap();
                    if ui.add_enabled(!chat.busy, button).clicked() {
                        chat.input = example.to_string();
                    }
                }
            }
            for line in &mut chat.lines {
                match line {
                    Line::You(words) => bubble(ui, "You", words, PAL.raised),
                    Line::Assistant(words) => bubble(ui, "Assistant", words, PAL.bg),
                    Line::Did { line, failed } => {
                        // Red for a refused step, amber for one that left
                        // the section without words, green for done.
                        let colour = if *failed {
                            PAL.danger
                        } else if line.ends_with("(it shows no text yet)") {
                            PAL.warn
                        } else {
                            PAL.ok
                        };
                        ui.horizontal_top(|ui| {
                            // A small square: green for done, red for refused.
                            let (rect, _) = ui.allocate_exact_size(
                                egui::vec2(8.0, 14.0),
                                egui::Sense::hover(),
                            );
                            let dot = egui::Rect::from_center_size(
                                rect.center(),
                                egui::vec2(6.0, 6.0),
                            );
                            ui.painter().rect_filled(dot, 0.0, colour);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(line.as_str())
                                        .font(body(11.5))
                                        .color(PAL.text_soft),
                                )
                                .wrap(),
                            );
                        });
                    }
                    Line::Problem(problem) => {
                        ui.add(
                            egui::Label::new(
                                RichText::new(problem.as_str())
                                    .font(body(12.0))
                                    .color(PAL.danger),
                            )
                            .wrap(),
                        );
                    }
                    Line::Publish { answered } => {
                        Frame::new()
                            .stroke(Stroke::new(1.0, PAL.accent))
                            .inner_margin(Margin::symmetric(10, 8))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(
                                    RichText::new("The assistant asks to publish the site to Vercel.")
                                        .font(body(12.0))
                                        .color(PAL.text),
                                );
                                if *answered {
                                    hint(ui, "Answered.");
                                } else if !context.can_publish {
                                    hint(ui, "Publishing needs a Vercel API token; add one under Settings.");
                                } else {
                                    ui.horizontal(|ui| {
                                        if small_button(ui, "Publish").clicked() {
                                            ask.publish = true;
                                            *answered = true;
                                        }
                                        if small_button(ui, "Not now").clicked() {
                                            *answered = true;
                                        }
                                    });
                                }
                            });
                    }
                }
            }
        });

    if let (Some(said), Some(shared), Some(found), Some(model)) =
        (send, context.shared, &chat.found, chosen)
    {
        let model = Ollama::found(found, &model);
        chat.send(ui.ctx(), shared.clone(), Box::new(model), said);
    }
    if chat.busy || chat.looking {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(300));
    }
    ask
}
