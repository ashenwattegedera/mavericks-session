use std::cell::RefCell;
use std::path::Path;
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
use mavericks_motion::{Spring, SpringState};
use tracing_subscriber::EnvFilter;

fn main() -> glib::ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let app = adw::Application::builder()
        .application_id("dev.mavericks.Lock")
        .build();

    app.connect_activate(|app| {
        if !gtk4_session_lock::is_supported() {
            tracing::error!(
                "ext_session_lock_manager_v1 is not supported on this Wayland display. \
                 Launch inside nested labwc via scripts/run-lock-lab.sh (not host GNOME)."
            );
            app.quit();
            return;
        }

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

        let username = std::env::var("USER")
            .ok()
            .filter(|u| !u.trim().is_empty())
            .unwrap_or_else(|| "user".to_string());

        let instance = gtk4_session_lock::Instance::new();
        let hold = app.hold();
        let hold_cell: Rc<RefCell<Option<gtk4::gio::ApplicationHoldGuard>>> =
            Rc::new(RefCell::new(Some(hold)));

        let app_weak = app.downgrade();
        let hold_unlocked = Rc::clone(&hold_cell);
        instance.connect_unlocked(move |_| {
            tracing::info!("ext-session-lock-v1 unlocked; exiting lock screen");
            *hold_unlocked.borrow_mut() = None;
            if let Some(a) = app_weak.upgrade() {
                a.quit();
            }
        });

        let app_failed = app.downgrade();
        let hold_failed = Rc::clone(&hold_cell);
        instance.connect_failed(move |_| {
            tracing::error!("failed to acquire ext-session-lock-v1 lock");
            *hold_failed.borrow_mut() = None;
            if let Some(a) = app_failed.upgrade() {
                a.quit();
            }
        });

        instance.connect_locked(|_| {
            tracing::info!("ext-session-lock-v1 session locked");
        });

        let wallpaper = config.desktop.wallpaper_path.clone();
        let reduced_motion = config.animation.reduced_motion;
        let user_clone = username.clone();

        instance.connect_monitor(move |lock_inst, monitor| {
            let win =
                build_lock_window(lock_inst, &user_clone, wallpaper.as_deref(), reduced_motion);
            // Window must remain unrealized prior to assign_window_to_monitor.
            lock_inst.assign_window_to_monitor(&win, monitor);
        });

        if !instance.lock() {
            tracing::error!("immediate lock acquisition failure");
            *hold_cell.borrow_mut() = None;
            app.quit();
        }
    });

    app.run()
}

fn build_lock_window(
    lock_instance: &gtk4_session_lock::Instance,
    username: &str,
    wallpaper_path: Option<&str>,
    reduced_motion: bool,
) -> gtk4::Window {
    let window = gtk4::Window::builder()
        .title("Mavericks Lock Screen")
        .decorated(false)
        .build();

    let overlay = gtk4::Overlay::new();
    let backdrop = build_backdrop(wallpaper_path);
    overlay.set_child(Some(&backdrop));

    let center_box = gtk4::Box::new(gtk4::Orientation::Vertical, 28);
    center_box.set_halign(gtk4::Align::Center);
    center_box.set_valign(gtk4::Align::Center);

    // Top clock + date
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

    // Frosted lock card
    let card = gtk4::Box::new(gtk4::Orientation::Vertical, 14);
    card.add_css_class("mavericks-lock-card");
    card.set_halign(gtk4::Align::Center);
    card.set_size_request(340, -1);

    let avatar = gtk4::Image::from_icon_name("avatar-default-symbolic");
    avatar.set_pixel_size(48);
    avatar.add_css_class("lock-avatar");
    avatar.set_halign(gtk4::Align::Center);

    let user_label = gtk4::Label::new(Some(username));
    user_label.add_css_class("title-3");
    user_label.set_halign(gtk4::Align::Center);

    let entry = gtk4::PasswordEntry::new();
    entry.set_show_peek_icon(true);
    entry.set_placeholder_text(Some("Enter password"));
    entry.add_css_class("lock-password-entry");

    let action_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    action_row.set_halign(gtk4::Align::Center);

    let unlock_btn = gtk4::Button::with_label("Unlock");
    unlock_btn.add_css_class("suggested-action");
    unlock_btn.add_css_class("pill");

    let spinner = gtk4::Spinner::new();
    spinner.set_visible(false);

    action_row.append(&unlock_btn);
    action_row.append(&spinner);

    let error_label = gtk4::Label::new(None);
    error_label.add_css_class("lock-error-label");
    error_label.set_visible(false);
    error_label.set_wrap(true);
    error_label.set_halign(gtk4::Align::Center);

    card.append(&avatar);
    card.append(&user_label);
    card.append(&entry);
    card.append(&action_row);
    card.append(&error_label);

    center_box.append(&clock_box);
    center_box.append(&card);
    overlay.add_overlay(&center_box);
    window.set_child(Some(&overlay));

    let busy = Rc::new(RefCell::new(false));
    let submit = {
        let user = username.to_string();
        let entry_w = entry.downgrade();
        let btn_w = unlock_btn.downgrade();
        let spin_w = spinner.downgrade();
        let err_w = error_label.downgrade();
        let card_w = card.downgrade();
        let inst = lock_instance.clone();
        let busy = Rc::clone(&busy);

        Rc::new(move || {
            if *busy.borrow() {
                return;
            }
            let Some(e) = entry_w.upgrade() else {
                return;
            };
            let password = e.text().to_string();
            if password.is_empty() {
                return;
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
            let user_bg = user.clone();
            thread::spawn(move || {
                let client = AuthClient::discover();
                let res = client.verify(&user_bg, &password, "system-auth");
                let _ = tx.send(res);
            });

            let entry_done = entry_w.clone();
            let btn_done = btn_w.clone();
            let spin_done = spin_w.clone();
            let err_done = err_w.clone();
            let card_done = card_w.clone();
            let inst_done = inst.clone();
            let busy_done = Rc::clone(&busy);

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
                            inst_done.unlock();
                        }
                        Ok(auth) => {
                            if let Some(lbl) = err_done.upgrade() {
                                lbl.set_text(&auth.message);
                                lbl.set_visible(true);
                            }
                            if let Some(c) = card_done.upgrade() {
                                trigger_shake(&c, reduced_motion);
                            }
                        }
                        Err(err) => {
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
    unlock_btn.connect_clicked(move |_| {
        submit_click();
    });

    entry.grab_focus();
    window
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
