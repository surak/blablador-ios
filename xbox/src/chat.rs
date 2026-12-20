//! The chat on the TV: one conversation, the key once, answers from Blablador on a thread of their own so the
//! screen keeps drawing while a model thinks.

use blablador_models::DEFAULT_MODEL;
use serde_json::{json, Value};
use std::sync::mpsc::{channel, Receiver};
use std::time::Duration;

const ENDPOINT: &str = "https://api.blablador.fz-juelich.de/v1";
/// Where the key lives in the Windows credential vault, and under which name.
const VAULT_RESOURCE: &str = "Blablador";
const VAULT_USER: &str = "api-key";
/// A request that hangs must not leave the chat waiting forever.
const TIMEOUT: Duration = Duration::from_secs(120);

struct Message {
    user: bool,
    text: String,
}

pub struct Chat {
    key: String,
    key_draft: String,
    draft: String,
    messages: Vec<Message>,
    waiting: Option<Receiver<Result<String, String>>>,
}

/// The key, from the Windows credential vault, which keeps it per user and encrypted.
fn vault() -> Option<windows::Security::Credentials::PasswordVault> {
    windows::Security::Credentials::PasswordVault::new().ok()
}

fn load_key() -> String {
    let Some(vault) = vault() else { return String::new() };
    let (resource, user) = (windows::core::HSTRING::from(VAULT_RESOURCE), windows::core::HSTRING::from(VAULT_USER));
    vault
        .Retrieve(&resource, &user)
        .and_then(|c| c.Password())
        .map(|p| p.to_string_lossy().trim().to_string())
        .unwrap_or_default()
}

fn save_key(key: &str) -> bool {
    let Some(vault) = vault() else { return false };
    let (resource, user) = (windows::core::HSTRING::from(VAULT_RESOURCE), windows::core::HSTRING::from(VAULT_USER));
    // PasswordVault refuses a second entry for the same resource and user: replace it.
    if let Ok(old) = vault.Retrieve(&resource, &user) {
        let _ = vault.Remove(&old);
    }
    let password = windows::core::HSTRING::from(key);
    match windows::Security::Credentials::PasswordCredential::CreatePasswordCredential(&resource, &user, &password) {
        Ok(credential) => vault.Add(&credential).is_ok(),
        Err(_) => false,
    }
}

fn forget_key() {
    let Some(vault) = vault() else { return };
    let (resource, user) = (windows::core::HSTRING::from(VAULT_RESOURCE), windows::core::HSTRING::from(VAULT_USER));
    if let Ok(old) = vault.Retrieve(&resource, &user) {
        let _ = vault.Remove(&old);
    }
}

fn agent() -> ureq::Agent {
    // Who is asking, for the service's usage counts: app, version and platform, never the person.
    ureq::Agent::config_builder()
        .timeout_global(Some(TIMEOUT))
        .user_agent(concat!("Blablador-Xbox/", env!("CARGO_PKG_VERSION")))
        .build()
        .into()
}

fn ask(key: String, history: Vec<Value>) -> Result<String, String> {
    let body = json!({"model": DEFAULT_MODEL, "messages": history});
    let mut answer = agent()
        .post(&format!("{ENDPOINT}/chat/completions"))
        .header("Authorization", &format!("Bearer {key}"))
        .send_json(&body)
        .map_err(|e| e.to_string())?;
    let value: Value = answer.body_mut().read_json().map_err(|e| e.to_string())?;
    value["choices"][0]["message"]["content"].as_str().map(str::to_string).ok_or_else(|| format!("Unexpected answer: {value}"))
}

impl Chat {
    pub fn load() -> Chat {
        Chat { key: load_key(), key_draft: String::new(), draft: String::new(), messages: Vec::new(), waiting: None }
    }

    fn send(&mut self) {
        let text = self.draft.trim().to_string();
        if text.is_empty() || self.waiting.is_some() {
            return;
        }
        self.draft.clear();
        self.messages.push(Message { user: true, text });
        let history: Vec<Value> = self.messages.iter().map(|m| json!({"role": if m.user { "user" } else { "assistant" }, "content": m.text})).collect();
        let (tx, rx) = channel();
        let key = self.key.clone();
        std::thread::spawn(move || {
            let _ = tx.send(ask(key, history));
        });
        self.waiting = Some(rx);
    }

    pub fn ui(&mut self, ui: &mut egui::Ui) {
        let style = ui.style().clone();
        if let Some(rx) = &self.waiting {
            if let Ok(result) = rx.try_recv() {
                let text = result.unwrap_or_else(|e| format!("Something went wrong: {e}"));
                self.messages.push(Message { user: false, text });
                self.waiting = None;
            }
        }
        // TVs cut off the edges: keep everything inside the title-safe area.
        let margin = egui::Margin::symmetric(48, 27);
        if self.key.is_empty() {
            egui::CentralPanel::default().frame(egui::Frame::central_panel(&style).inner_margin(margin)).show(ui, |ui| {
                ui.heading("Blablador");
                ui.label(format!("Paste or type your Blablador API key. Get one at {}/tokens/new", blablador_models::TOKEN_GENERATOR));
                let field = ui.add(egui::TextEdit::singleline(&mut self.key_draft).password(true).desired_width(f32::INFINITY));
                if ui.button("Save").clicked() || (field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))) {
                    let key = self.key_draft.trim().to_string();
                    if !key.is_empty() && save_key(&key) {
                        self.key = key;
                        self.key_draft.clear();
                    }
                }
            });
            return;
        }
        egui::Panel::bottom("composer").frame(egui::Frame::side_top_panel(&style).inner_margin(margin)).show(ui, |ui| {
            ui.horizontal(|ui| {
                let busy = self.waiting.is_some();
                let send = ui.add_enabled(!busy, egui::Button::new(if busy { "…" } else { "Send" }));
                if ui.add_enabled(!busy, egui::Button::new("Sign out")).clicked() {
                    forget_key();
                    self.key.clear();
                    self.key_draft.clear();
                    self.messages.clear();
                }
                let field = ui.add_sized([ui.available_width(), 40.0], egui::TextEdit::singleline(&mut self.draft).hint_text("Ask Blablador"));
                if send.clicked() || (field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))) {
                    self.send();
                }
            });
        });
        egui::CentralPanel::default().frame(egui::Frame::central_panel(&style).inner_margin(margin)).show(ui, |ui| {
            egui::ScrollArea::vertical().stick_to_bottom(true).auto_shrink(false).show(ui, |ui| {
                if self.messages.is_empty() {
                    ui.heading("How can I help you today?");
                }
                for m in &self.messages {
                    let frame = egui::Frame::default().inner_margin(10).corner_radius(10).fill(if m.user { ui.visuals().faint_bg_color } else { egui::Color32::TRANSPARENT });
                    frame.show(ui, |ui| {
                        ui.label(egui::RichText::new(if m.user { "You" } else { "Blablador" }).strong());
                        ui.label(&m.text);
                    });
                    ui.add_space(8.0);
                }
                if self.waiting.is_some() {
                    ui.spinner();
                }
            });
        });
    }
}
