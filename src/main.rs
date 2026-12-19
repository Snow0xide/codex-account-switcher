#![windows_subsystem = "windows"]

mod codex;
mod login;
mod store;
mod theme;

use eframe::egui::{
    self, Align, Button, CentralPanel, CursorIcon, Frame, Key, Label, Layout, Margin, Modal, Panel,
    RichText, ScrollArea, Sense, TextEdit, Ui, UiBuilder, ViewportBuilder,
};
use login::Login;
use std::{
    process::Command,
    thread::{self, JoinHandle},
    time::Duration,
};
use store::{Account, Store};

const ROW_HEIGHT: f32 = 46.0;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_inner_size([600.0, 620.0])
            .with_min_inner_size([480.0, 360.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Codex Account Switcher",
        options,
        Box::new(|cc| {
            theme::apply(&cc.egui_ctx);
            Ok(Box::new(App::new(Store::locate()?)))
        }),
    )
}

enum Dialog {
    Rename { name: String, input: String },
    Delete { name: String },
}

/// Action requested by the interface, run after it has been drawn.
enum Action {
    Activate(String),
    Rename(String, String),
    Delete(String),
    Reload,
    StartLogin,
    CancelLogin,
    OpenFolder,
}

struct App {
    store: Store,
    accounts: Vec<Account>,
    status: Result<String, String>,
    dialog: Option<Dialog>,
    login: Option<Login>,
    /// Account switch in progress: stopping the Codex server can take a while.
    switch: Option<JoinHandle<Result<String, String>>>,
    focused: bool,
}

impl App {
    fn new(store: Store) -> Self {
        let mut app = Self {
            store,
            accounts: Vec::new(),
            status: Ok(String::new()),
            dialog: None,
            login: None,
            switch: None,
            focused: true,
        };
        app.status = app.reload().map(|()| String::new());
        app
    }

    /// Archives the current credentials and reloads the list.
    fn reload(&mut self) -> Result<(), String> {
        let synced = self.store.sync();
        self.accounts = self.store.list()?;
        synced
    }

    fn run(&mut self, action: Action) {
        let result = match action {
            Action::Activate(name) => {
                self.status = Ok(format!("Switching to \"{name}\"..."));
                let store = self.store.clone();
                self.switch = Some(thread::spawn(move || switch(&store, &name)));
                return;
            }
            Action::Rename(old, new) => self
                .store
                .rename(&old, &new)
                .map(|()| "Account renamed".to_owned()),
            Action::Delete(name) => self
                .store
                .delete(&name)
                .map(|()| format!("\"{name}\" deleted")),
            Action::Reload => Ok("List refreshed".to_owned()),
            Action::StartLogin => {
                Login::start(self.store.accounts_dir().join(".login")).map(|login| {
                    self.login = Some(login);
                    String::new()
                })
            }
            Action::CancelLogin => {
                self.login = None;
                Ok("Login cancelled".to_owned())
            }
            Action::OpenFolder => open_folder(&self.store).map(|()| String::new()),
        };
        self.status = result.and_then(|message| self.reload().map(|()| message));
    }

    fn poll_switch(&mut self, ctx: &egui::Context) {
        if let Some(switch) = self.switch.take_if(|s| s.is_finished()) {
            let result = switch
                .join()
                .unwrap_or_else(|_| Err("The switch stopped unexpectedly".to_owned()));
            let reloaded = self.reload();
            self.status = result.and_then(|message| reloaded.map(|()| message));
        } else if self.switch.is_some() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }

    fn poll_login(&mut self, ctx: &egui::Context) {
        let Some(login) = &mut self.login else {
            return;
        };
        match login.poll() {
            None => ctx.request_repaint_after(Duration::from_millis(400)),
            Some(result) => {
                let imported = result.and_then(|auth| self.store.import(&auth));
                self.login = None;
                self.login_done(imported);
            }
        }
    }

    fn login_done(&mut self, imported: Result<String, String>) {
        let reloaded = self.reload();
        if let Ok(name) = &imported
            && self.accounts.iter().any(|a| a.active && a.name == *name)
        {
            // New tokens for the account in use: Codex has to load them.
            return self.run(Action::Activate(name.clone()));
        }
        self.status = imported
            .and_then(|name| reloaded.map(|()| format!("\"{name}\" added: click it to use it")));
    }

    fn header(&self, ui: &mut Ui, action: &mut Option<Action>) {
        ui.label(theme::title("Codex accounts", 28.0));
        ui.label(RichText::new("Click an account to use it in Codex").weak());
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if theme::primary_button(ui, self.login.is_none(), "Add account").clicked() {
                *action = Some(Action::StartLogin);
            }
            if ui.button("Open folder").clicked() {
                *action = Some(Action::OpenFolder);
            }
            if ui.button("Refresh").clicked() {
                *action = Some(Action::Reload);
            }
        });
    }

    fn login_banner(&self, ui: &mut Ui, action: &mut Option<Action>) {
        let Some(login) = &self.login else {
            return;
        };
        ui.add_space(6.0);
        theme::card(theme::TEXT, theme::SURFACE).show(ui, |ui| {
            ui.take_available_width();
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().size(16.0).color(theme::TEXT));
                ui.label(theme::title("Complete the login in your browser", 14.0));
            });
            ui.add(
                Label::new(
                    "If the browser signs in to the wrong account by itself, \
                     copy the link and open it in a private window.",
                )
                .wrap(),
            );
            ui.horizontal(|ui| {
                let url = login.url();
                if ui
                    .add_enabled(url.is_some(), Button::new("Copy link"))
                    .clicked()
                    && let Some(url) = url
                {
                    ui.ctx().copy_text(url);
                }
                if ui.button("Cancel").clicked() {
                    *action = Some(Action::CancelLogin);
                }
            });
        });
    }

    fn account_list(&mut self, ui: &mut Ui, action: &mut Option<Action>) {
        if self.accounts.is_empty() {
            ui.add_space(40.0);
            ui.vertical_centered(|ui| {
                ui.label(theme::title("No saved accounts", 16.0));
                ui.label(RichText::new("Use \"Add account\" to sign in").weak());
            });
            return;
        }
        for account in &self.accounts {
            if let Some(dialog) = account_row(ui, account, action) {
                self.dialog = Some(dialog);
            }
        }
    }

    fn show_dialog(&mut self, ctx: &egui::Context, action: &mut Option<Action>) {
        let Some(dialog) = &mut self.dialog else {
            return;
        };
        let mut close = false;
        let modal = Modal::new(egui::Id::unique("dialog"))
            .frame(theme::card(theme::LINE_HOVER, theme::SURFACE).inner_margin(20))
            .show(ctx, |ui| {
                ui.set_width(340.0);
                match dialog {
                    Dialog::Rename { name, input } => {
                        ui.heading("Rename account");
                        let edit = ui.add(TextEdit::singleline(input).desired_width(f32::INFINITY));
                        if !edit.has_focus() && !edit.lost_focus() {
                            edit.request_focus();
                        }
                        let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                        ui.horizontal(|ui| {
                            let valid = !input.trim().is_empty();
                            let save = theme::primary_button(ui, valid, "Save").clicked();
                            if save || (enter && valid) {
                                *action = Some(Action::Rename(name.clone(), input.clone()));
                                close = true;
                            }
                            close |= ui.button("Cancel").clicked();
                        });
                    }
                    Dialog::Delete { name } => {
                        ui.heading("Delete account?");
                        ui.add(
                            Label::new(format!(
                                "The credentials for \"{name}\" will be deleted from this computer. \
                                 To use it again you will have to sign in."
                            ))
                            .wrap(),
                        );
                        ui.horizontal(|ui| {
                            if theme::danger_button(ui, "Delete").clicked() {
                                *action = Some(Action::Delete(name.clone()));
                                close = true;
                            }
                            close |= ui.button("Cancel").clicked();
                        });
                    }
                }
            });
        if close || modal.should_close() {
            self.dialog = None;
        }
    }

    fn show(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();

        // When the app regains focus, pick up logins or token refreshes made by Codex.
        let focused = ctx.input(|i| i.focused);
        if focused
            && !self.focused
            && self.login.is_none()
            && self.switch.is_none()
            && let Err(error) = self.reload()
        {
            self.status = Err(error);
        }
        self.focused = focused;
        self.poll_switch(&ctx);
        if self.switch.is_none() {
            self.poll_login(&ctx);
        }

        let mut action = None;
        let (message, color) = match &self.status {
            Ok(message) => (message, theme::TEXT_DIM),
            Err(message) => (message, theme::DANGER),
        };
        let panel = Frame::new().fill(theme::BACKGROUND);
        if !message.is_empty() {
            Panel::bottom("status")
                .frame(panel.inner_margin(Margin::symmetric(24, 14)))
                .show(ui, |ui| {
                    ui.add(Label::new(RichText::new(message).color(color)).wrap());
                });
        }
        CentralPanel::default()
            .frame(panel.inner_margin(Margin::same(24)))
            .show(ui, |ui| {
                if self.switch.is_some() {
                    ui.disable();
                }
                self.header(ui, &mut action);
                self.login_banner(ui, &mut action);
                ui.add_space(6.0);
                ScrollArea::vertical()
                    .auto_shrink(false)
                    .show(ui, |ui| self.account_list(ui, &mut action));
            });
        self.show_dialog(&ctx, &mut action);

        if let Some(action) = action {
            self.run(action);
            ctx.request_repaint();
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.show(ui);
    }
}

/// Makes the account active for the Codex app and for the CLI.
fn switch(store: &Store, name: &str) -> Result<String, String> {
    // Stopped first, so it cannot write the old account's tokens over the new ones.
    let stopped = codex::stop_daemon(store.home());
    store.activate(name)?;
    match stopped {
        Ok(()) => Ok(format!(
            "\"{name}\" is active. Restart Codex: sessions that are already open still use the previous account."
        )),
        Err(error) => Err(format!(
            "\"{name}\" is active, but Codex CLI may still use the previous account. {error}"
        )),
    }
}

fn account_row(ui: &mut Ui, account: &Account, action: &mut Option<Action>) -> Option<Dialog> {
    let mut dialog = None;
    let selectable = !account.active && account.error.is_none();
    let sense = if selectable {
        Sense::click()
    } else {
        Sense::hover()
    };
    let builder = UiBuilder::new().id_salt(&account.name).sense(sense);
    let row = ui.scope_builder(builder, |ui| {
        let hovered = selectable && ui.response().contains_pointer();
        let (border, fill) = match (account.active, hovered) {
            (true, _) => (theme::TEXT, theme::SURFACE),
            (false, true) => (theme::LINE_HOVER, theme::SURFACE_HOVER),
            (false, false) => (theme::LINE, theme::SURFACE),
        };
        theme::card(border, fill).show(ui, |ui| {
            let size = egui::vec2(ui.available_width(), ROW_HEIGHT);
            ui.allocate_ui_with_layout(size, Layout::right_to_left(Align::Center), |ui| {
                // The active account would be archived again at once: switch away first.
                let delete = ui
                    .add_enabled(!account.active, Button::new("Delete"))
                    .on_disabled_hover_text("Switch to another account before deleting this one");
                if delete.clicked() {
                    dialog = Some(Dialog::Delete {
                        name: account.name.clone(),
                    });
                }
                if ui.button("Rename").clicked() {
                    dialog = Some(Dialog::Rename {
                        name: account.name.clone(),
                        input: account.name.clone(),
                    });
                }
                ui.with_layout(Layout::top_down(Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    ui.add(Label::new(theme::title(&account.name, 15.0)).truncate());
                    let (text, color) = match &account.error {
                        Some(error) => (error.clone(), theme::DANGER),
                        None if account.active => (describe(account), theme::TEXT),
                        None => (describe(account), theme::TEXT_DIM),
                    };
                    ui.add(Label::new(RichText::new(text).color(color)).truncate());
                });
            });
        });
    });
    let mut row = row.response;
    if account.active {
        let bar = row.rect.with_max_x(row.rect.left() + 4.0);
        ui.painter().rect_filled(bar, 0.0, theme::TEXT);
    }
    if selectable {
        row = row.on_hover_cursor(CursorIcon::PointingHand);
    }
    if row.clicked() {
        *action = Some(Action::Activate(account.name.clone()));
    }
    dialog
}

/// Second line: state, email if it differs from the name, plan.
fn describe(account: &Account) -> String {
    let email = account.email.as_deref().filter(|e| *e != account.name);
    let plan = account.plan.as_deref().map(|p| format!("{p} plan"));
    let kind = account.is_api_key.then_some("API key");
    let parts: Vec<&str> = [
        account.active.then_some("Active"),
        email,
        plan.as_deref(),
        kind,
    ]
    .into_iter()
    .flatten()
    .collect();
    if parts.is_empty() {
        "Codex account".to_owned()
    } else {
        parts.join(" · ")
    }
}

fn open_folder(store: &Store) -> Result<(), String> {
    let program = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    Command::new(program)
        .arg(store.accounts_dir())
        .spawn()
        .map(drop)
        .map_err(|e| format!("Could not open the folder: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Context, Event, PointerButton, Pos2, RawInput, Rect, Shape, vec2};
    use std::{fs, path::PathBuf};

    /// Runs the interface without a window, on a temporary `.codex`.
    struct Harness {
        ctx: Context,
        app: App,
        home: PathBuf,
        texts: Vec<(String, Rect)>,
        time: f64,
        _dir: tempfile::TempDir,
    }

    impl Harness {
        /// Three accounts: "gamma" is active, "alpha" and "beta" are not.
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let home = dir.path().join(".codex");
            let store = Store::open(home.clone()).unwrap();
            for name in ["alpha", "beta", "gamma"] {
                let auth = format!(r#"{{"OPENAI_API_KEY":"{name}"}}"#);
                fs::write(store.accounts_dir().join(format!("{name}.json")), &auth).unwrap();
                if name == "gamma" {
                    fs::write(home.join("auth.json"), &auth).unwrap();
                }
            }
            let ctx = Context::default();
            theme::apply(&ctx);
            let mut harness = Self {
                ctx,
                app: App::new(store),
                home,
                texts: Vec::new(),
                time: 0.0,
                _dir: dir,
            };
            harness.settle();
            harness
        }

        fn frame(&mut self, events: Vec<Event>) {
            self.time += 0.1;
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(600.0, 620.0))),
                time: Some(self.time),
                events,
                ..Default::default()
            };
            let mut output = self.ctx.run_ui(input, |ui| self.app.show(ui));
            // Nothing is painted: egui wants unused textures dropped explicitly.
            output.textures_delta.clear();
            self.texts.clear();
            for shape in output.shapes {
                collect_texts(&shape.shape, &mut self.texts);
            }
        }

        fn settle(&mut self) {
            while self.app.switch.is_some() {
                self.frame(Vec::new());
                thread::sleep(Duration::from_millis(5));
            }
            for _ in 0..5 {
                self.frame(Vec::new());
            }
        }

        /// Presses and releases on the nth text equal to `text`.
        fn click(&mut self, text: &str, nth: usize) {
            let mut found = self.texts.iter().filter(|(t, _)| t == text);
            let pos = found.nth(nth).expect(text).1.center();
            let button = |pressed| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            self.frame(vec![Event::PointerMoved(pos), button(true), button(false)]);
            self.settle();
        }

        fn key(&mut self, key: Key) {
            let event = |pressed| Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Default::default(),
            };
            self.frame(vec![event(true), event(false)]);
            self.settle();
        }

        fn shows(&self, text: &str) -> bool {
            self.texts.iter().any(|(t, _)| t.contains(text))
        }

        fn active(&self) -> String {
            fs::read_to_string(self.home.join("auth.json")).unwrap()
        }

        fn has_account(&self, name: &str) -> bool {
            self.home.join(format!("accounts/{name}.json")).exists()
        }
    }

    fn collect_texts(shape: &Shape, out: &mut Vec<(String, Rect)>) {
        match shape {
            Shape::Text(text) => {
                out.push((text.galley.text().to_owned(), text.visual_bounding_rect()));
            }
            Shape::Vec(shapes) => shapes.iter().for_each(|s| collect_texts(s, out)),
            _ => {}
        }
    }

    // Row order: alpha, beta, gamma.

    #[test]
    fn clicking_a_row_switches_account() {
        let mut ui = Harness::new();
        ui.click("beta", 0);
        assert!(ui.active().contains("beta"));
        assert!(ui.shows("Restart Codex"));
    }

    #[test]
    fn nothing_can_be_clicked_during_a_switch() {
        let mut ui = Harness::new();
        let (done, wait) = std::sync::mpsc::channel::<()>();
        ui.app.switch = Some(thread::spawn(move || {
            let _ = wait.recv();
            Ok("switched".to_owned())
        }));
        ui.frame(Vec::new());
        let beta = ui.texts.iter().find(|(t, _)| t == "beta").unwrap().1;
        let button = |pressed| Event::PointerButton {
            pos: beta.center(),
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        ui.frame(vec![Event::PointerMoved(beta.center()), button(true)]);
        ui.frame(vec![button(false)]);
        assert!(ui.app.switch.is_some());

        drop(done);
        ui.settle();
        assert!(ui.shows("switched") && ui.active().contains("gamma"));
    }

    #[test]
    fn only_a_login_to_the_active_account_restarts_codex() {
        let mut ui = Harness::new();
        ui.app.login_done(Ok("beta".to_owned()));
        ui.settle();
        assert!(ui.shows("click it to use it") && ui.active().contains("gamma"));

        ui.app.login_done(Ok("gamma".to_owned()));
        ui.settle();
        assert!(ui.shows("Restart Codex") && ui.active().contains("gamma"));
    }

    #[test]
    fn rename_waits_for_confirmation() {
        let mut ui = Harness::new();
        ui.click("Rename", 0);
        assert!(ui.shows("Rename account"), "the dialog closed by itself");
        assert!(
            ui.active().contains("gamma"),
            "the button activated the row"
        );

        ui.frame(vec![Event::Text(" renamed".to_owned())]);
        ui.key(Key::Enter);
        assert!(!ui.shows("Rename account"));
        assert!(ui.has_account("alpha renamed") && !ui.has_account("alpha"));
    }

    #[test]
    fn delete_waits_for_confirmation() {
        let mut ui = Harness::new();
        ui.click("Delete", 0);
        assert!(ui.shows("Delete account?"), "the dialog closed by itself");
        ui.key(Key::Escape);
        assert!(!ui.shows("Delete account?") && ui.has_account("alpha"));

        ui.click("Delete", 0);
        // The last "Delete" is the one in the dialog, after the three in the rows.
        ui.click("Delete", 3);
        assert!(!ui.has_account("alpha"));
    }

    #[test]
    fn active_account_cannot_be_deleted() {
        let mut ui = Harness::new();
        ui.click("Delete", 2);
        assert!(!ui.shows("Delete account?"));
        assert!(ui.has_account("gamma"));
    }
}
