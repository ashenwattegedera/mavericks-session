use std::cell::RefCell;
use std::path::Path;
use std::process::Command;
use std::rc::Rc;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use libadwaita as adw;
use mavericks_auth::AuthClient;
use mavericks_config::MavericksConfig;
use mavericks_design::DesignTokens;
use mavericks_ipc::handoff::{DisplayLayoutHint, HandoffState};
use mavericks_ipc::session::DesktopState;
use mavericks_motion::{Spring, SpringState};
use mavericks_session_broker::{HandoffStore, SessionStateMachine};
use tracing_subscriber::EnvFilter;

fn main() -> glib::ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let raw_args: Vec<String> = std::env::args().collect();
    let windowed = raw_args.iter().any(|a| a == "--windowed");
    let gtk_args: Vec<String> = raw_args.into_iter().filter(|a| a != "--windowed").collect();

    let app = adw::Application::builder()
        .application_id("dev.mavericks.Greeter")
        .build();

    app.connect_activate(move |app| {
        let (config, _) = MavericksConfig::load_from_default_path()
            .unwrap_or_else(|_| (MavericksConfig::default(), false));
        let tokens = DesignTokens::dark();

        if let Some(display) = gdk::Display::default() {
            let provider = gtk4::CssProvider::new();
            provider.load_from_string(&mavericks_design::base_css(&tokens));
            gtk4::style_context_add_provider_for_display(
                &display,
                &provider,
                gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
        }

        let state_machine = Rc::new(RefCell::new(SessionStateMachine::new(
            DesktopState::Booting,
        )));
        let _ = state_machine.borrow_mut().transition(DesktopState::Login);

        let window = build_greeter_window(app, &config, windowed, state_machine);
        window.present();
    });

    app.run_with_args(&gtk_args)
}

/// Extracts interactive human user accounts (`uid >= 1000`, non-nologin shell) from `/etc/passwd`.
pub fn parse_login_users(passwd_content: &str) -> Vec<String> {
    let mut users = Vec::new();
    for line in passwd_content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let parts: Vec<&str> = trimmed.split(':').collect();
        if parts.len() < 7 {
            continue;
        }
        let username = parts[0];
        let Ok(uid) = parts[2].parse::<u32>() else {
            continue;
        };
        let shell = parts[6];
        if uid < 1000
            || username == "nobody"
            || shell.ends_with("/nologin")
            || shell.ends_with("/false")
        {
            continue;
        }
        users.push(username.to_string());
    }
    users
}

fn discover_login_users() -> Vec<String> {
    let mut users = std::fs::read_to_string("/etc/passwd")
        .map(|raw| parse_login_users(&raw))
        .unwrap_or_default();

    if users.is_empty()
        && let Ok(current) = std::env::var("USER")
        && !current.trim().is_empty()
    {
        users.push(current);
    }
    if users.is_empty() {
        users.push("user".to_string());
    }
    users
}

fn build_greeter_window(
    app: &adw::Application,
    config: &MavericksConfig,
    windowed: bool,
    state_machine: Rc<RefCell<SessionStateMachine>>,
) -> gtk4::ApplicationWindow {
    let window = gtk4::ApplicationWindow::builder()
        .application(app)
        .title("Mavericks Greeter")
        .default_width(1120)
        .default_height(700)
        .decorated(windowed)
        .build();

    if !windowed {
        window.fullscreen();
    }

    let overlay = gtk4::Overlay::new();
    let backdrop = build_backdrop(config.desktop.wallpaper_path.as_deref());
    overlay.set_child(Some(&backdrop));

    let center_box = gtk4::Box::new(gtk4::Orientation::Vertical, 28);
    center_box.set_halign(gtk4::Align::Center);
    center_box.set_valign(gtk4::Align::Center);

    let clock_box = gtk4::Box::new(gtk4::Orientation::Vertical, 4);
    clock_box.set_halign(gtk4::Align::Center);

    let (time_str, date_str) = current_clock_parts();
    let time_label = gtk4::Label::new(Some(&time_str));
    time_label.add_css_class("lock-clock-time");
    let date_label = gtk4::Label::new(Some(&date_str));
    date_label.add_css_class("lock-clock-date");
    clock_box.append(&time_label);
    clock_box.append(&date_label);

    let time_w = time_label.downgrade();
    let date_w = date_label.downgrade();
    glib::timeout_add_seconds_local(1, move || {
        let (Some(tl), Some(dl)) = (time_w.upgrade(), date_w.upgrade()) else {
            return glib::ControlFlow::Break;
        };
        let (t, d) = current_clock_parts();
        tl.set_text(&t);
        dl.set_text(&d);
        glib::ControlFlow::Continue
    });

    let card = gtk4::Box::new(gtk4::Orientation::Vertical, 14);
    card.add_css_class("mavericks-greeter-card");
    card.set_halign(gtk4::Align::Center);
    card.set_size_request(360, -1);

    let avatar = gtk4::Image::from_icon_name("avatar-default-symbolic");
    avatar.set_pixel_size(48);
    avatar.add_css_class("lock-avatar");
    avatar.set_halign(gtk4::Align::Center);

    let users = discover_login_users();
    let user_refs: Vec<&str> = users.iter().map(String::as_str).collect();
    let user_model = gtk4::StringList::new(&user_refs);
    let user_dropdown = gtk4::DropDown::new(Some(user_model), gtk4::Expression::NONE);
    if let Ok(current) = std::env::var("USER")
        && let Some(idx) = users.iter().position(|u| u == &current)
    {
        user_dropdown.set_selected(idx as u32);
    }

    let entry = gtk4::PasswordEntry::new();
    entry.set_show_peek_icon(true);
    entry.set_placeholder_text(Some("Password"));
    entry.add_css_class("lock-password-entry");

    let action_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    action_row.set_halign(gtk4::Align::Center);

    let sign_in_btn = gtk4::Button::with_label("Sign In");
    sign_in_btn.add_css_class("suggested-action");
    sign_in_btn.add_css_class("pill");

    let spinner = gtk4::Spinner::new();
    spinner.set_visible(false);

    action_row.append(&sign_in_btn);
    action_row.append(&spinner);

    let status_label = gtk4::Label::new(None);
    status_label.add_css_class("lock-error-label");
    status_label.set_visible(false);
    status_label.set_wrap(true);
    status_label.set_halign(gtk4::Align::Center);

    card.append(&avatar);
    card.append(&user_dropdown);
    card.append(&entry);
    card.append(&action_row);
    card.append(&status_label);

    center_box.append(&clock_box);
    center_box.append(&card);
    overlay.add_overlay(&center_box);

    // Bottom-right power controls
    let power_bar = build_power_bar(app, windowed, &state_machine);
    overlay.add_overlay(&power_bar);

    window.set_child(Some(&overlay));

    let busy = Rc::new(RefCell::new(false));
    let reduced_motion = config.animation.reduced_motion;
    let cfg_clone = config.clone();

    let submit = {
        let dropdown_w = user_dropdown.downgrade();
        let entry_w = entry.downgrade();
        let btn_w = sign_in_btn.downgrade();
        let spin_w = spinner.downgrade();
        let err_w = status_label.downgrade();
        let card_w = card.downgrade();
        let app_w = app.downgrade();
        let sm = Rc::clone(&state_machine);
        let busy = Rc::clone(&busy);

        Rc::new(move || {
            if *busy.borrow() {
                return;
            }
            let (Some(dd), Some(e)) = (dropdown_w.upgrade(), entry_w.upgrade()) else {
                return;
            };
            let username = dd
                .selected_item()
                .and_then(|o| o.downcast::<gtk4::StringObject>().ok())
                .map(|s| s.string().to_string())
                .unwrap_or_else(|| "user".to_string());
            let password = e.text().to_string();
            if password.is_empty() {
                return;
            }

            if let Err(err) = sm.borrow_mut().transition(DesktopState::Authenticating) {
                tracing::warn!(%err, "unexpected greeter state transition");
            }

            *busy.borrow_mut() = true;
            e.set_sensitive(false);
            if let Some(b) = btn_w.upgrade() {
                b.set_sensitive(false);
            }
            if let Some(s) = spin_w.upgrade() {
                s.set_visible(true);
                s.start();
            }
            if let Some(lbl) = err_w.upgrade() {
                lbl.set_visible(false);
            }

            let (tx, rx) = mpsc::channel();
            let user_bg = username.clone();
            thread::spawn(move || {
                let client = AuthClient::discover();
                let res = client.verify(&user_bg, &password, "login");
                let _ = tx.send(res);
            });

            let entry_done = entry_w.clone();
            let btn_done = btn_w.clone();
            let spin_done = spin_w.clone();
            let err_done = err_w.clone();
            let card_done = card_w.clone();
            let app_done = app_w.clone();
            let sm_done = Rc::clone(&sm);
            let busy_done = Rc::clone(&busy);
            let cfg_done = cfg_clone.clone();

            glib::timeout_add_local(Duration::from_millis(25), move || match rx.try_recv() {
                Ok(res) => {
                    *busy_done.borrow_mut() = false;
                    if let Some(s) = spin_done.upgrade() {
                        s.stop();
                        s.set_visible(false);
                    }
                    if let Some(b) = btn_done.upgrade() {
                        b.set_sensitive(true);
                    }
                    if let Some(e) = entry_done.upgrade() {
                        e.set_sensitive(true);
                        e.set_text("");
                        e.grab_focus();
                    }

                    match res {
                        Ok(auth) if auth.authenticated => {
                            let _ = sm_done
                                .borrow_mut()
                                .transition(DesktopState::SessionStarting);
                            write_option_a_handoff(&cfg_done);
                            if let Some(a) = app_done.upgrade() {
                                a.quit();
                            }
                        }
                        Ok(auth) => {
                            let _ = sm_done.borrow_mut().transition(DesktopState::Login);
                            if let Some(lbl) = err_done.upgrade() {
                                lbl.set_text(&auth.message);
                                lbl.set_visible(true);
                            }
                            if let Some(c) = card_done.upgrade() {
                                trigger_shake(&c, reduced_motion);
                            }
                        }
                        Err(err) => {
                            let _ = sm_done.borrow_mut().transition(DesktopState::Login);
                            if let Some(lbl) = err_done.upgrade() {
                                lbl.set_text(&err.to_string());
                                lbl.set_visible(true);
                            }
                            if let Some(c) = card_done.upgrade() {
                                trigger_shake(&c, reduced_motion);
                            }
                        }
                    }
                    glib::ControlFlow::Break
                }
                Err(mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
                Err(mpsc::TryRecvError::Disconnected) => {
                    *busy_done.borrow_mut() = false;
                    glib::ControlFlow::Break
                }
            });
        })
    };

    let submit_enter = Rc::clone(&submit);
    entry.connect_activate(move |_| {
        submit_enter();
    });

    let submit_click = submit;
    sign_in_btn.connect_clicked(move |_| {
        submit_click();
    });

    entry.grab_focus();
    window
}

fn write_option_a_handoff(config: &MavericksConfig) {
    let wallpaper_id = config
        .desktop
        .wallpaper_path
        .clone()
        .unwrap_or_else(|| "mavericks-gradient-default".to_string());
    let mut state = HandoffState::new(wallpaper_id, "v1-default");
    state.accent_color = config.appearance.accent_color.clone();
    state.theme = config.appearance.theme.clone();
    state.transition_style = config.animation.style.clone();

    if let Some(display) = gdk::Display::default() {
        let monitors = display.monitors();
        for idx in 0..monitors.n_items() {
            if let Some(mon) = monitors
                .item(idx)
                .and_then(|o| o.downcast::<gdk::Monitor>().ok())
            {
                let geo = mon.geometry();
                state.display_layout.push(DisplayLayoutHint {
                    output_name: mon
                        .connector()
                        .map(|s| s.to_string())
                        .unwrap_or_else(|| format!("output-{idx}")),
                    x: geo.x(),
                    y: geo.y(),
                    width: geo.width().max(0) as u32,
                    height: geo.height().max(0) as u32,
                    scale: f64::from(mon.scale_factor()),
                });
            }
        }
    }

    match HandoffStore::from_runtime_dir() {
        Ok(store) => {
            if let Err(err) = store.write_handoff(&state) {
                tracing::warn!(%err, "failed to write Option A HandoffState");
            } else {
                tracing::info!(
                    path = %store.handoff_path().display(),
                    outputs = state.display_layout.len(),
                    "wrote Option A presentation HandoffState"
                );
            }
        }
        Err(err) => tracing::warn!(%err, "could not resolve HandoffStore runtime dir"),
    }
}

fn build_power_bar(
    app: &adw::Application,
    windowed: bool,
    state_machine: &Rc<RefCell<SessionStateMachine>>,
) -> gtk4::Box {
    let bar = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    bar.set_halign(gtk4::Align::End);
    bar.set_valign(gtk4::Align::End);
    bar.set_margin_end(24);
    bar.set_margin_bottom(24);

    for (icon_name, tooltip, action) in [
        ("system-suspend-symbolic", "Suspend", "suspend"),
        ("system-reboot-symbolic", "Reboot", "reboot"),
        ("system-shutdown-symbolic", "Power Off", "poweroff"),
    ] {
        let btn = gtk4::Button::from_icon_name(icon_name);
        btn.add_css_class("panel-button");
        btn.set_tooltip_text(Some(tooltip));
        let app_w = app.downgrade();
        let sm = Rc::clone(state_machine);
        btn.connect_clicked(move |_| {
            if windowed {
                tracing::info!(
                    action,
                    "power action skipped in --windowed preview mode (closing greeter preview)"
                );
                if let Some(a) = app_w.upgrade() {
                    a.quit();
                }
                return;
            }
            let _ = sm.borrow_mut().transition(DesktopState::ShuttingDown);
            let _ = Command::new("systemctl").arg(action).spawn();
        });
        bar.append(&btn);
    }

    bar
}

fn trigger_shake(card: &gtk4::Box, reduced_motion: bool) {
    if reduced_motion {
        return;
    }
    let spring = Spring::bouncy();
    let state = Rc::new(RefCell::new(SpringState {
        position: 22.0,
        velocity: -260.0,
        target: 0.0,
    }));
    let last_us: Rc<RefCell<Option<i64>>> = Rc::new(RefCell::new(None));

    card.add_tick_callback(move |widget, clock| {
        let now_us = clock.frame_time();
        let mut prev_opt = last_us.borrow_mut();
        let dt_secs = match *prev_opt {
            Some(prev) if now_us > prev => (now_us - prev) as f64 / 1_000_000.0,
            _ => 1.0 / 60.0,
        };
        *prev_opt = Some(now_us);

        let mut st = state.borrow_mut();
        let settled = spring.step_and_settle(&mut st, dt_secs, false, 0.25, 1.0);
        let offset = st.position.round() as i32;
        widget.set_margin_start(offset.max(-40) + 40);
        widget.set_margin_end(40 - offset.min(40));

        if settled {
            widget.set_margin_start(0);
            widget.set_margin_end(0);
            glib::ControlFlow::Break
        } else {
            glib::ControlFlow::Continue
        }
    });
}

fn build_backdrop(wallpaper_path: Option<&str>) -> gtk4::Box {
    let container = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    container.add_css_class("mavericks-desktop-bg");
    container.set_hexpand(true);
    container.set_vexpand(true);

    if let Some(raw_path) = wallpaper_path {
        let path = Path::new(raw_path);
        if path.is_file() {
            let picture = gtk4::Picture::for_filename(path);
            picture.set_content_fit(gtk4::ContentFit::Cover);
            picture.set_can_shrink(true);
            picture.set_hexpand(true);
            picture.set_vexpand(true);
            container.append(&picture);
        }
    }

    container
}

fn current_clock_parts() -> (String, String) {
    match glib::DateTime::now_local() {
        Ok(dt) => {
            let time = dt
                .format("%H:%M")
                .map(|s| s.to_string())
                .unwrap_or_else(|_| "--:--".to_string());
            let date = dt
                .format("%A, %B %e")
                .map(|s| s.to_string())
                .unwrap_or_else(|_| String::new());
            (time, date)
        }
        Err(_) => ("--:--".to_string(), String::new()),
    }
}

#[cfg(test)]
mod tests {
    use super::parse_login_users;

    #[test]
    fn filters_human_login_users_from_passwd() {
        let passwd = "\
root:x:0:0:root:/root:/bin/bash
daemon:x:2:2:daemon:/sbin:/sbin/nologin
nobody:x:65534:65534:Kernel Overflow User:/:/sbin/nologin
ashen:x:1000:1000:Ashen:/home/ashen:/bin/bash
guest:x:1001:1001:Guest:/home/guest:/bin/zsh
svc:x:1002:1002:Service:/var/lib/svc:/bin/false
";
        assert_eq!(
            parse_login_users(passwd),
            vec!["ashen".to_string(), "guest".to_string()]
        );
    }
}
