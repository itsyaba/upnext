//! First-run setup: a short, cinematic walk through picking folders and a player.
//!
//! Welcome (a live demo of the filename parser) → downloads folder → library folder →
//! player + ready check → a filename-only scan that reveals what Up Next found.

use crate::config::{self, cfg, home, Config};
use crate::library;
use crate::parse::{parse, Kind};
use crate::ui::{button, chip, gb, hbox, label, vbox, wlabel};
use adw::prelude::*;
use gtk::{gio, glib, pango};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;

const STEPS: u32 = 5;

/// Messy names the welcome screen cleans up, live, with the real parser.
const DEMO: &[&str] = &[
    "Reacher.S03E01.Persuader.720p.WEB-DL.x264.mkv",
    "[T4TSA.cc] Cowboy Bebop Episode 05 [1080p].mkv",
    "Severance_S02E07_Chikhai.Bardo.1080p.HEVC.mkv",
    "[ΛV] Ep-09 S1 Overgeared.mp4",
    "01. Cyberpunk Edgerunners.mkv",
    "S03-11 The Bear.mkv",
];

#[derive(Default)]
struct Choice {
    downloads: Option<PathBuf>,
    library: Option<PathBuf>,
    player: Option<String>,
}

/// Open setup. `parent` = re-running from the main window; `None` = first run.
/// `done` runs once the new config is saved and live, just before the window closes.
pub fn show(app: &adw::Application, parent: Option<&gtk::Window>, done: impl Fn() + 'static) {
    let win = adw::Window::builder()
        .application(app)
        .title("Set up Up Next")
        .default_width(if parent.is_some() { 1040 } else { 1200 })
        .default_height(if parent.is_some() { 780 } else { 860 })
        .width_request(420)
        .height_request(560)
        .build();
    win.add_css_class("cinema");
    win.add_css_class("setup");
    if let Some(p) = parent {
        win.set_transient_for(Some(p));
        win.set_modal(true);
    }

    let choice = Rc::new(RefCell::new(Choice::default()));
    let carousel = adw::Carousel::builder().interactive(false).vexpand(true).allow_scroll_wheel(false).build();

    let back = button(Some("go-previous-symbolic"), "Back", &["btn-glass"]);
    let next = button(None, "Let's go", &["btn-primary"]);
    let refresh_nav: Rc<dyn Fn()> = {
        let (carousel, choice, back, next) = (carousel.clone(), choice.clone(), back.clone(), next.clone());
        Rc::new(move || {
            let page = carousel.position().round() as u32;
            let c = choice.borrow();
            back.set_opacity(if page == 0 || page == STEPS - 1 { 0.0 } else { 1.0 });
            back.set_sensitive(page > 0 && page < STEPS - 1);
            next.set_visible(page < STEPS - 1);
            let (text, ok) = match page {
                0 => ("Let's go", true),
                1 => ("Continue", c.downloads.is_some()),
                2 => ("Continue", c.library.is_some()),
                _ => ("Finish setup", c.player.is_some()),
            };
            next.set_label(text);
            next.set_sensitive(ok);
        })
    };

    let finale = Finale::new(&win, done);
    carousel.append(&welcome(&win));
    carousel.append(&downloads_page(&win, &choice, &refresh_nav));
    carousel.append(&library_page(&win, &choice, &refresh_nav));
    carousel.append(&player_page(&choice, &refresh_nav));
    carousel.append(&finale.root);

    let go = {
        let carousel = carousel.clone();
        move |delta: i32| {
            let to = (carousel.position().round() as i32 + delta).clamp(0, STEPS as i32 - 1) as u32;
            carousel.scroll_to(&carousel.nth_page(to), true);
        }
    };
    {
        let (go, choice, finale, carousel) = (go.clone(), choice.clone(), finale.clone(), carousel.clone());
        next.connect_clicked(move |_| {
            if carousel.position().round() as u32 == STEPS - 2 {
                finale.start(&choice.borrow());
            }
            go(1);
        });
    }
    back.connect_clicked(move |_| go(-1));
    {
        let (refresh_nav, win) = (refresh_nav.clone(), win.clone());
        carousel.connect_position_notify(move |c| {
            let page = c.position().round() as u32;
            for i in 0..STEPS {
                win.remove_css_class(&format!("step-{i}"));
            }
            win.add_css_class(&format!("step-{page}"));
            refresh_nav();
        });
    }
    win.add_css_class("step-0");
    refresh_nav();

    // ── chrome ──
    let hb = adw::HeaderBar::new();
    hb.add_css_class("clear-bar");
    let brand = hbox(8, &["brand"]);
    let dot = vbox(0, &["brand-dot", "pulse"]);
    dot.set_valign(gtk::Align::Center);
    brand.append(&dot);
    brand.append(&label("UP NEXT", &["mono", "brand-text"]));
    hb.set_title_widget(Some(&brand));

    let bar = hbox(16, &["setup-bar"]);
    back.set_valign(gtk::Align::Center);
    bar.append(&back);
    let dots = adw::CarouselIndicatorLines::builder().carousel(&carousel).hexpand(true).build();
    bar.append(&dots);
    next.set_valign(gtk::Align::Center);
    bar.append(&next);

    let body = vbox(0, &[]);
    body.append(&carousel);
    body.append(&bar);

    let ov = gtk::Overlay::new();
    let ambient = vbox(0, &["ambient"]);
    ambient.set_can_target(false);
    ov.set_child(Some(&ambient));
    ov.add_overlay(&body);

    let tv = adw::ToolbarView::new();
    tv.set_extend_content_to_top_edge(true);
    tv.set_top_bar_style(adw::ToolbarStyle::Flat);
    tv.add_top_bar(&hb);
    tv.set_content(Some(&ov));
    win.set_content(Some(&tv));
    win.set_default_widget(Some(&next));
    win.present();
    next.grab_focus();

    // Dev aid: UPNEXT_SETUP_SNAPSHOT=out.png [UPNEXT_SETUP_PAGE=n] renders a setup step to a PNG and quits.
    if let Ok(out) = std::env::var("UPNEXT_SETUP_SNAPSHOT") {
        let page: u32 = std::env::var("UPNEXT_SETUP_PAGE").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
        let (w, a, c, choice, finale) = (win.clone(), app.clone(), carousel.clone(), choice.clone(), finale.clone());
        glib::timeout_add_seconds_local_once(1, move || {
            if page == STEPS - 1 {
                finale.start(&choice.borrow());
            }
            c.scroll_to(&c.nth_page(page.min(STEPS - 1)), false);
            glib::timeout_add_seconds_local_once(4, move || {
                let snap = gtk::Snapshot::new();
                gtk::WidgetPaintable::new(Some(&w)).snapshot(&snap, w.width() as f64, w.height() as f64);
                if let (Some(node), Some(r)) = (snap.to_node(), w.native().and_then(|n| n.renderer())) {
                    let _ = r.render_texture(node, None).save_to_png(&out);
                }
                a.quit();
            });
        });
    }
}

// ───────────────────────── page scaffolding ─────────────────────────

/// A centred step: eyebrow, big title, a line of explanation, then `body`.
fn step(n: u32, what: &str, title: &str, sub: &str) -> (gtk::ScrolledWindow, gtk::Box) {
    let col = vbox(0, &["step"]);
    col.set_valign(gtk::Align::Center);
    col.append(&label(&format!("STEP {n} OF {} · {what}", STEPS - 2), &["mono", "eyebrow"]));
    col.append(&wlabel(title, &["step-title"]));
    col.append(&wlabel(sub, &["step-sub"]));
    let body = vbox(14, &["step-body"]);
    col.append(&body);
    (scroll(&col), body)
}

fn scroll(child: &impl IsA<gtk::Widget>) -> gtk::ScrolledWindow {
    let clamp = adw::Clamp::builder().maximum_size(940).tightening_threshold(700).child(child).build();
    gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .hexpand(true)
        .vexpand(true)
        .child(&clamp)
        .build()
}

// ───────────────────────── welcome ─────────────────────────

fn welcome(win: &adw::Window) -> gtk::ScrolledWindow {
    let col = vbox(0, &["step", "welcome"]);
    col.set_valign(gtk::Align::Center);
    col.append(&label("FIRST TIME HERE", &["mono", "eyebrow"]));
    col.append(&wlabel("Never lose your\nplace again.", &["welcome-title"]));
    col.append(&wlabel(
        "Up Next watches the folders your shows land in, remembers the exact second you stopped, \
         and drops you back in with one click. Even when the filenames are a mess.",
        &["step-sub"],
    ));

    // Live demo: real filenames through the real parser.
    let demo = vbox(14, &["demo"]);
    demo.append(&label("WATCH IT READ YOUR FILES", &["mono", "eyebrow"]));
    let stack = gtk::Stack::builder()
        .transition_type(gtk::StackTransitionType::SlideUp)
        .transition_duration(450)
        .vhomogeneous(true)
        .build();
    let mut n = 0;
    for name in DEMO {
        let Some(p) = parse(name, "") else { continue };
        let row = vbox(10, &[]);
        let raw = label(name, &["mono", "demo-raw"]);
        raw.set_ellipsize(pango::EllipsizeMode::Middle);
        row.append(&raw);
        let out = hbox(12, &[]);
        let arrow = gtk::Image::from_icon_name("go-next-symbolic");
        arrow.add_css_class("demo-arrow");
        out.append(&arrow);
        out.append(&label(&p.show, &["demo-show"]));
        let code = match p.kind {
            Kind::Episode { season, ep, .. } => format!("S{season} · E{ep}"),
            Kind::Movie => "MOVIE".into(),
        };
        let c = chip(&code, &["chip-light"]);
        c.set_valign(gtk::Align::Center);
        out.append(&c);
        row.append(&out);
        stack.add_named(&row, Some(&n.to_string()));
        n += 1;
    }
    demo.append(&stack);
    col.append(&demo);

    let points = hbox(28, &["points"]);
    for (icon, title, sub) in [
        ("media-playback-start-symbolic", "Resume in VLC", "Right where you left off"),
        ("view-grid-symbolic", "Every episode", "Gaps & watched at a glance"),
        ("drive-harddisk-symbolic", "Tidy library", "One click from downloads"),
    ] {
        let p = hbox(12, &[]);
        let ic = gtk::Image::from_icon_name(icon);
        ic.add_css_class("point-icon");
        ic.set_valign(gtk::Align::Center);
        p.append(&ic);
        let t = vbox(2, &[]);
        t.append(&label(title, &["point-title"]));
        t.append(&label(sub, &["dim", "small"]));
        p.append(&t);
        points.append(&p);
    }
    col.append(&points);

    // Cycle the demo while the window is open.
    let (weak, i) = (stack.downgrade(), Cell::new(0));
    let alive = win.downgrade();
    glib::timeout_add_local(std::time::Duration::from_millis(2600), move || {
        let (Some(s), Some(_)) = (weak.upgrade(), alive.upgrade()) else { return glib::ControlFlow::Break };
        i.set((i.get() + 1) % n.max(1));
        s.set_visible_child_name(&i.get().to_string());
        glib::ControlFlow::Continue
    });
    scroll(&col)
}

// ───────────────────────── folder picking ─────────────────────────

/// A grid of selectable cards. Exactly one is "picked" at a time.
#[derive(Clone)]
struct Picker {
    flow: gtk::FlowBox,
    cards: Rc<RefCell<Vec<(String, gtk::Button)>>>,
    on_pick: Rc<dyn Fn(&str)>,
}

impl Picker {
    fn new(on_pick: impl Fn(&str) + 'static) -> Picker {
        let flow = gtk::FlowBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .homogeneous(true)
            .min_children_per_line(1)
            .max_children_per_line(3)
            .column_spacing(14)
            .row_spacing(14)
            .build();
        Picker { flow, cards: Rc::default(), on_pick: Rc::new(on_pick) }
    }

    /// Add a card; returns its chip row so callers can fill in facts later.
    fn add(&self, value: &str, icon: &str, title: &str, sub: &str) -> gtk::Box {
        let card = gtk::Button::new();
        card.add_css_class("pick");
        let col = vbox(6, &[]);
        let top = hbox(0, &[]);
        let ic = gtk::Image::from_icon_name(icon);
        ic.add_css_class("pick-icon");
        top.append(&ic);
        let sp = vbox(0, &[]);
        sp.set_hexpand(true);
        top.append(&sp);
        let tick = gtk::Image::from_icon_name("object-select-symbolic");
        tick.add_css_class("pick-tick");
        tick.set_valign(gtk::Align::Start);
        top.append(&tick);
        col.append(&top);
        let t = label(title, &["pick-title"]);
        t.set_margin_top(6);
        col.append(&t);
        let s = label(sub, &["mono", "dim", "small"]);
        s.set_ellipsize(pango::EllipsizeMode::Middle);
        s.set_tooltip_text(Some(sub));
        col.append(&s);
        let chips = hbox(6, &["pick-chips"]);
        col.append(&chips);
        card.set_child(Some(&col));

        let (me, v) = (self.clone(), value.to_string());
        card.connect_clicked(move |_| me.pick(&v));
        self.flow.append(&card);
        self.cards.borrow_mut().push((value.to_string(), card));
        chips
    }

    fn has(&self, value: &str) -> bool {
        self.cards.borrow().iter().any(|(v, _)| v == value)
    }

    fn pick(&self, value: &str) {
        for (v, b) in self.cards.borrow().iter() {
            if v == value {
                b.add_css_class("picked");
            } else {
                b.remove_css_class("picked");
            }
        }
        (self.on_pick)(value);
    }
}

fn s(p: &Path) -> String {
    p.display().to_string()
}

fn pretty(p: &Path) -> String {
    match p.strip_prefix(home()) {
        Ok(rel) if rel.as_os_str().is_empty() => "~".into(),
        Ok(rel) => format!("~/{}", rel.display()),
        Err(_) => s(p),
    }
}

fn free_space(p: &Path) -> Option<u64> {
    gio::File::for_path(p)
        .query_filesystem_info("filesystem::free", gio::Cancellable::NONE)
        .ok()
        .map(|i| i.attribute_uint64("filesystem::free"))
}

/// Fill a card's chip row with "N videos" once a quick background count finishes.
fn count_into(chips: &gtk::Box, dir: PathBuf) {
    let c = chip("COUNTING…", &["chip-light", "pick-chip"]);
    chips.append(&c);
    glib::spawn_future_local(async move {
        let n = gio::spawn_blocking(move || library::count_videos(&dir, 30_000)).await.unwrap_or(0);
        c.set_label(&match n {
            0 => "NO VIDEOS YET".into(),
            1 => "1 VIDEO".into(),
            n => format!("{n} VIDEOS"),
        });
        if n > 0 {
            c.add_css_class("hot");
        }
    });
}

fn space_into(chips: &gtk::Box, dir: &Path) {
    if let Some(free) = free_space(dir) {
        chips.append(&chip(&format!("{} FREE", gb(free).replace(".0 ", " ")), &["chip-light", "pick-chip"]));
    }
}

/// "Choose another folder…" card that opens the folder chooser.
fn browse_card(win: &adw::Window, picker: &Picker, kind: &'static str) -> gtk::Button {
    let b = gtk::Button::new();
    b.add_css_class("pick");
    b.add_css_class("pick-browse");
    let col = vbox(8, &[]);
    col.set_valign(gtk::Align::Center);
    col.set_halign(gtk::Align::Center);
    let ic = gtk::Image::from_icon_name("folder-open-symbolic");
    ic.add_css_class("pick-icon");
    ic.set_halign(gtk::Align::Center);
    col.append(&ic);
    col.append(&label("Somewhere else…", &["pick-title"]));
    col.append(&label("BROWSE", &["mono", "eyebrow"]));
    b.set_child(Some(&col));
    let (w, p) = (win.clone(), picker.clone());
    b.connect_clicked(move |b| {
        let dlg = gtk::FileDialog::builder().title(format!("Choose your {kind} folder")).modal(true).build();
        let (p, b) = (p.clone(), b.clone());
        dlg.select_folder(Some(&w), gio::Cancellable::NONE, move |res| {
            let Some(path) = res.ok().and_then(|f| f.path()) else { return };
            let v = s(&path);
            if !p.has(&v) {
                let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| v.clone());
                let chips = p.add(&v, "folder-symbolic", &name, &pretty(&path));
                count_into(&chips, path.clone());
                space_into(&chips, &path);
                // Keep "Somewhere else…" last.
                if let Some(child) = b.parent() {
                    p.flow.remove(&child);
                    p.flow.append(&b);
                }
            }
            p.pick(&v);
        });
    });
    picker.flow.append(&b);
    b
}

fn dedup_dirs(v: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = vec![];
    for p in v {
        if p.is_dir() && !out.contains(&p) {
            out.push(p);
        }
    }
    out
}

fn downloads_page(win: &adw::Window, choice: &Rc<RefCell<Choice>>, nav: &Rc<dyn Fn()>) -> gtk::ScrolledWindow {
    let (page, body) = step(
        1,
        "DOWNLOADS",
        "Where do new episodes land?",
        "Telegram, your browser, a torrent client: wherever fresh downloads show up. \
         Up Next keeps an eye on it and spots new episodes the moment they arrive.",
    );
    let (c, n) = (choice.clone(), nav.clone());
    let picker = Picker::new(move |v| {
        c.borrow_mut().downloads = Some(PathBuf::from(v));
        n();
    });
    let h = home();
    let dl = glib::user_special_dir(glib::UserDirectory::Downloads).unwrap_or_else(|| h.join("Downloads"));
    let mut cands = vec![];
    if !config::first_run() {
        cands.push(cfg().downloads.clone());
    }
    // Telegram and its forks (materialgram, AyuGram, Kotatogram…) and torrent clients.
    if let Ok(rd) = std::fs::read_dir(&dl) {
        let mut subs: Vec<PathBuf> = rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                let n = p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
                ["gram", "torrent", "transmission", "deluge"].iter().any(|k| n.contains(k))
            })
            .collect();
        subs.sort();
        cands.extend(subs);
    }
    cands.push(dl.clone());
    let cands = dedup_dirs(cands);
    for p in &cands {
        let (icon, title) = match p.file_name().map(|n| n.to_string_lossy().to_string()) {
            Some(n) if n.to_lowercase().contains("gram") => (icon_or("chat-bubbles-text-symbolic", "mail-send-symbolic"), n),
            Some(n) if *p == dl => ("folder-download-symbolic".into(), n),
            Some(n) => ("folder-symbolic".into(), n),
            None => ("folder-symbolic".into(), s(p)),
        };
        let chips = picker.add(&s(p), &icon, &title, &pretty(p));
        if !config::first_run() && *p == cfg().downloads {
            chips.append(&chip("CURRENT", &["chip-light", "pick-chip"]));
        }
        count_into(&chips, p.clone());
    }
    browse_card(win, &picker, "downloads");
    if let Some(first) = cands.first() {
        picker.pick(&s(first));
    }
    body.append(&picker.flow);
    body.append(&hint("Subfolders count too, so a parent folder works fine."));
    page
}

/// Mounted drives, and the video-ish folders on them.
fn drives() -> Vec<PathBuf> {
    let user = std::env::var("USER").unwrap_or_default();
    let mut out = vec![];
    for root in [PathBuf::from("/run/media").join(&user), PathBuf::from("/media").join(&user), "/mnt".into(), "/media".into()] {
        let Ok(rd) = std::fs::read_dir(&root) else { continue };
        // Only folders with a drive actually mounted on them (an empty /mnt/x is just a folder).
        use std::os::unix::fs::MetadataExt;
        let root_dev = root.metadata().map(|m| m.dev()).ok();
        let mut mounts: Vec<PathBuf> =
            rd.flatten().map(|e| e.path()).filter(|p| p.is_dir() && p.metadata().map(|m| m.dev()).ok() != root_dev).collect();
        mounts.sort();
        for m in mounts {
            if m == PathBuf::from("/media").join(&user) {
                continue;
            }
            let inner: Vec<PathBuf> = ["Movies", "TV", "TV Shows", "Shows", "Series", "Anime", "Videos", "Media"]
                .iter()
                .map(|n| m.join(n))
                .filter(|p| p.is_dir())
                .collect();
            if inner.is_empty() {
                out.push(m);
            } else {
                out.extend(inner);
            }
        }
    }
    out
}

fn library_page(win: &adw::Window, choice: &Rc<RefCell<Choice>>, nav: &Rc<dyn Fn()>) -> gtk::ScrolledWindow {
    let (page, body) = step(
        2,
        "LIBRARY",
        "Where should shows live for good?",
        "Once something's downloaded, Up Next can file it into its own folder here, ideally on your \
         big drive. Your progress follows the episode, not the file, so nothing is lost.",
    );
    const SAME: &str = "\u{0}same";
    let (c, n) = (choice.clone(), nav.clone());
    let picker = Picker::new(move |v| {
        let mut c = c.borrow_mut();
        c.library = if v == SAME { Some(PathBuf::new()) } else { Some(PathBuf::from(v)) };
        drop(c);
        n();
    });
    let h = home();
    let mut cands = vec![];
    if !config::first_run() && cfg().can_move() {
        cands.push(cfg().library.clone());
    }
    cands.extend(drives());
    cands.push(glib::user_special_dir(glib::UserDirectory::Videos).unwrap_or_else(|| h.join("Videos")));
    for n in ["Movies", "TV", "Shows"] {
        cands.push(h.join(n));
    }
    let cands = dedup_dirs(cands);
    for p in &cands {
        let on_drive = !p.starts_with(&h);
        let icon = if on_drive { "drive-harddisk-symbolic" } else { "folder-videos-symbolic" };
        let title = match (on_drive, p.parent().and_then(|x| x.file_name())) {
            (true, Some(drive)) if p.file_name().is_some_and(|f| ["Movies", "TV", "TV Shows", "Shows", "Series", "Anime", "Videos", "Media"].contains(&&*f.to_string_lossy())) => {
                format!("{} on {}", p.file_name().unwrap().to_string_lossy(), drive.to_string_lossy())
            }
            _ => p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| s(p)),
        };
        let chips = picker.add(&s(p), icon, &title, &pretty(p));
        if !config::first_run() && *p == cfg().library {
            chips.append(&chip("CURRENT", &["chip-light", "pick-chip"]));
        }
        space_into(&chips, p);
        count_into(&chips, p.clone());
    }
    let chips = picker.add(SAME, "edit-select-all-symbolic", "Leave files where they are", "no moving, just tracking");
    chips.append(&chip("SIMPLEST", &["chip-light", "pick-chip"]));
    browse_card(win, &picker, "library");
    let pre = if !config::first_run() && !cfg().can_move() { None } else { cands.first().map(|p| s(p)) };
    picker.pick(&pre.unwrap_or_else(|| SAME.into()));
    body.append(&picker.flow);
    body.append(&hint("Both folders are watched, so shows you already keep here appear straight away."));
    page
}

fn hint(text: &str) -> gtk::Box {
    let b = hbox(10, &["hint"]);
    let ic = gtk::Image::from_icon_name("dialog-information-symbolic");
    ic.set_valign(gtk::Align::Start);
    b.append(&ic);
    b.append(&wlabel(text, &["dim", "small"]));
    b
}

// ───────────────────────── player + ready check ─────────────────────────

fn has(bin: &str) -> bool {
    glib::find_program_in_path(bin).is_some()
}

fn icon_or(name: &str, fallback: &'static str) -> String {
    gtk::gdk::Display::default()
        .map(|d| gtk::IconTheme::for_display(&d))
        .filter(|t| t.has_icon(name))
        .map(|_| name.to_string())
        .unwrap_or_else(|| fallback.to_string())
}

fn player_page(choice: &Rc<RefCell<Choice>>, nav: &Rc<dyn Fn()>) -> gtk::ScrolledWindow {
    let (page, body) = step(
        3,
        "PLAYER",
        "Pick your player.",
        "VLC is the magic one: Up Next reads its resume history, so progress updates by itself the moment \
         you close it. Other players work too; you just tick episodes off yourself.",
    );
    let (c, n) = (choice.clone(), nav.clone());
    let picker = Picker::new(move |v| {
        c.borrow_mut().player = Some(v.to_string());
        n();
    });
    let mut players: Vec<(&str, &str, &str)> = vec![
        ("vlc", "VLC", "vlc"),
        ("mpv", "mpv", "mpv"),
        ("celluloid", "Celluloid", "io.github.celluloid_player.Celluloid"),
        ("haruna", "Haruna", "org.kde.haruna"),
        ("smplayer", "SMPlayer", "smplayer"),
    ];
    let current = (!config::first_run()).then(|| cfg().player.clone());
    let cur_ref = current.as_deref().unwrap_or("");
    if !cur_ref.is_empty() && !players.iter().any(|p| p.0 == cur_ref) {
        players.push((cur_ref, cur_ref, cur_ref));
    }
    let mut first = None;
    for (bin, name, icon) in &players {
        let installed = has(bin);
        if !installed && *bin != "vlc" {
            continue;
        }
        let chips = picker.add(bin, &icon_or(icon, "multimedia-video-player-symbolic"), name, if installed { bin } else { "not installed" });
        if *bin == "vlc" {
            chips.append(&chip("AUTO-TRACKS", &["chip-light", "pick-chip", "hot"]));
        } else {
            chips.append(&chip("MANUAL TICKS", &["chip-light", "pick-chip"]));
        }
        if !installed {
            chips.append(&chip("INSTALL IT FIRST", &["chip-light", "pick-chip", "warn"]));
        }
        if first.is_none() || Some(*bin) == current.as_deref() {
            first = Some(bin.to_string());
        }
    }
    if let Some(f) = first {
        picker.pick(&f);
    }
    body.append(&picker.flow);

    // Ready check: what this machine has, in plain words.
    let check = vbox(0, &["check"]);
    check.append(&label("READY CHECK", &["mono", "eyebrow", "check-head"]));
    let vlc_hist = config::vlc_history().exists();
    for (ok, title, yes, no) in [
        (vlc_hist, "VLC history", "Found it. Everything you've watched in VLC gets imported", "Nothing yet. It appears after your first episode in VLC"),
        (has("ffprobe"), "Episode lengths", "ffprobe is installed: resume bars and time left", "Install ffmpeg to see lengths and time left"),
        (has("ffmpegthumbnailer"), "Artwork", "Frame-grab thumbnails and backdrops for every show", "Optional: install ffmpegthumbnailer for thumbnails"),
    ] {
        let row = hbox(14, &["check-row"]);
        let ic = gtk::Image::from_icon_name(if ok { "object-select-symbolic" } else { "dialog-warning-symbolic" });
        ic.add_css_class(if ok { "ok" } else { "warn" });
        ic.add_css_class("check-icon");
        ic.set_valign(gtk::Align::Center);
        row.append(&ic);
        let t = vbox(2, &[]);
        t.append(&label(title, &["check-title"]));
        t.append(&wlabel(if ok { yes } else { no }, &["dim", "small"]));
        row.append(&t);
        check.append(&row);
    }
    body.append(&check);
    page
}

// ───────────────────────── finale ─────────────────────────

#[derive(Clone)]
struct Finale {
    root: gtk::ScrolledWindow,
    stack: gtk::Stack,
    result: gtk::Box,
    win: adw::Window,
    done: Rc<dyn Fn()>,
}

impl Finale {
    fn finish(&self) {
        (self.done)();
        self.win.close();
    }

    fn new(win: &adw::Window, done: impl Fn() + 'static) -> Finale {
        let stack = gtk::Stack::builder().transition_type(gtk::StackTransitionType::Crossfade).transition_duration(400).build();
        let loading = vbox(18, &[]);
        loading.set_halign(gtk::Align::Center);
        loading.append(&adw::Spinner::builder().width_request(56).height_request(56).build());
        loading.append(&label("READING YOUR FILENAMES", &["mono", "eyebrow"]));
        stack.add_named(&loading, Some("loading"));
        let result = vbox(0, &["step"]);
        stack.add_named(&result, Some("result"));
        stack.set_valign(gtk::Align::Center);
        // `done` runs at most once: from "Start watching", or when the window is closed after
        // setup has already saved a config (so closing never leaves you with nothing open).
        let fired = Rc::new(Cell::new(false));
        let done: Rc<dyn Fn()> = {
            let fired = fired.clone();
            Rc::new(move || {
                if !fired.replace(true) {
                    done();
                }
            })
        };
        let d = done.clone();
        win.connect_close_request(move |w| {
            if w.transient_for().is_none() && !config::first_run() {
                d();
            }
            glib::Propagation::Proceed
        });
        Finale { root: scroll(&stack), stack, result, win: win.clone(), done }
    }

    /// Save the choices, then preview what they'll show.
    fn start(&self, c: &Choice) {
        let (Some(downloads), Some(library), Some(player)) = (c.downloads.clone(), c.library.clone(), c.player.clone()) else { return };
        let library = if library.as_os_str().is_empty() { downloads.clone() } else { library };
        let conf = Config { downloads, library, player };
        let saved = config::set(conf.clone());
        self.stack.set_visible_child_name("loading");
        let me = self.clone();
        glib::spawn_future_local(async move {
            let started = std::time::Instant::now();
            let found = gio::spawn_blocking(move || library::preview(&conf.sources())).await.unwrap_or_default();
            // Let the spinner breathe for a beat so the reveal doesn't feel like a glitch.
            let wait = 1100u64.saturating_sub(started.elapsed().as_millis() as u64);
            glib::timeout_future(std::time::Duration::from_millis(wait)).await;
            me.reveal(found, saved.err());
        });
    }

    fn reveal(&self, (shows, movies): (Vec<(String, usize)>, usize), err: Option<std::io::Error>) {
        while let Some(ch) = self.result.first_child() {
            self.result.remove(&ch);
        }
        let r = &self.result;
        r.add_css_class("reveal");
        let eps: usize = shows.iter().map(|s| s.1).sum();
        if shows.is_empty() && movies == 0 {
            r.append(&label("ALL SET", &["mono", "eyebrow"]));
            r.append(&wlabel("A blank slate.", &["welcome-title"]));
            r.append(&wlabel(
                &format!(
                    "Nothing to watch in {} yet, and that's fine. Drop an episode in and it'll show up on its own.",
                    pretty(&cfg().downloads)
                ),
                &["step-sub"],
            ));
        } else {
            r.append(&label("YOU'RE ALL SET · HERE'S WHAT WE FOUND", &["mono", "eyebrow"]));
            let big = hbox(18, &["tally"]);
            let num = label("0", &["tally-num"]);
            big.append(&num);
            let unit = vbox(2, &[]);
            unit.set_valign(gtk::Align::Center);
            unit.append(&label(if shows.len() == 1 { "show" } else { "shows" }, &["tally-unit"]));
            let mut sub = format!("{eps} episodes");
            if movies > 0 {
                sub += &format!(" · {movies} movie{}", if movies == 1 { "" } else { "s" });
            }
            unit.append(&label(&sub, &["mono", "dim", "small"]));
            big.append(&unit);
            r.append(&big);
            count_up(&num, shows.len());

            let wall = gtk::FlowBox::builder()
                .selection_mode(gtk::SelectionMode::None)
                .min_children_per_line(2)
                .max_children_per_line(6)
                .column_spacing(10)
                .row_spacing(10)
                .build();
            wall.add_css_class("wall");
            const MAX: usize = 18;
            for (i, (name, n)) in shows.iter().take(MAX).enumerate() {
                let t = hbox(8, &["title-chip", &format!("d{}", (i % 9) + 1)]);
                t.append(&label(name, &["title-chip-name"]));
                t.append(&label(&n.to_string(), &["mono", "title-chip-n"]));
                wall.append(&t);
            }
            if shows.len() > MAX {
                let t = hbox(8, &["title-chip", "more", "d9"]);
                t.append(&label(&format!("+{} more", shows.len() - MAX), &["title-chip-name"]));
                wall.append(&t);
            }
            r.append(&wall);
        }
        if let Some(e) = err {
            r.append(&hint(&format!("Couldn't save your settings ({e}). They'll apply until you close Up Next.")));
        }
        let go = button(Some("media-playback-start-symbolic"), "Start watching", &["btn-primary", "finale-go"]);
        go.set_halign(gtk::Align::Start);
        let me = self.clone();
        go.connect_clicked(move |_| me.finish());
        r.append(&go);
        r.append(&label("CHANGE ANY OF THIS LATER WITH THE GEAR BUTTON UP TOP", &["mono", "eyebrow", "finale-foot"]));
        self.stack.set_visible_child_name("result");
        self.win.set_default_widget(Some(&go));
        go.grab_focus();
    }
}

/// Tick a label from 0 up to `to`, easing out.
fn count_up(l: &gtk::Label, to: usize) {
    let (l, frame) = (l.clone(), Cell::new(0u32));
    const FRAMES: u32 = 36;
    glib::timeout_add_local(std::time::Duration::from_millis(28), move || {
        let f = frame.get() + 1;
        frame.set(f);
        let t = f as f64 / FRAMES as f64;
        let eased = 1.0 - (1.0 - t).powi(3);
        l.set_label(&((to as f64 * eased).round() as usize).to_string());
        if f >= FRAMES {
            glib::ControlFlow::Break
        } else {
            glib::ControlFlow::Continue
        }
    });
}
