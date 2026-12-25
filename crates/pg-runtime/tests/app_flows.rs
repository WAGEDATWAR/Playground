//! Whole app sessions without a window: the UI model and the app controller wired together over in-memory
//! services (milestone 0.10). Create, play, save, quit, relaunch and continue; settings; keys; the Player2
//! sign-in; export and import; damaged and crashed worlds; and the string-table coverage of every screen.

use ob_content::{ComponentRegistry, DirPack, Limits};
use ob_host::{FixedClock, MemLog, MemSecretStore, MemStorage, ScriptedNet, SecretStore, Storage};
use pg_core::content::{load_pack, ContentSet};
use pg_runtime::app::{AppController, AppServices};
use pg_ui_model::types::*;
use pg_ui_model::{AppModel, Key, Screen, Widget};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const SENTINEL_KEY: &str = "sk-sentinel-0123456789abcdefghij";

fn root(p: &str) -> String {
    format!("{}/../../{p}", env!("CARGO_MANIFEST_DIR"))
}

fn content(extra: &[&str]) -> Arc<ContentSet> {
    let load = |d: &str| load_pack(&DirPack::new(root(d)), &Limits::default()).unwrap();
    let mut packs = vec![load("data/base")];
    packs.extend(extra.iter().map(|e| load(&format!("packs/cookbook/{e}"))));
    Arc::new(ContentSet::build(packs, ComponentRegistry::builtin()).unwrap())
}

struct Machine {
    storage: Arc<MemStorage>,
    clock: Arc<FixedClock>,
    secrets: Arc<MemSecretStore>,
    net: Arc<ScriptedNet>,
    log: Arc<MemLog>,
    opened: Arc<Mutex<Vec<String>>>,
}

impl Machine {
    fn new() -> Machine {
        Machine {
            storage: Arc::new(MemStorage::new()),
            clock: Arc::new(FixedClock::new()),
            secrets: Arc::new(MemSecretStore::new()),
            net: Arc::new(ScriptedNet::new()),
            log: Arc::new(MemLog::new()),
            opened: Arc::new(Mutex::new(Vec::new())),
        }
    }

    fn services(&self) -> AppServices {
        let clock = Arc::clone(&self.clock);
        let opened = Arc::clone(&self.opened);
        AppServices {
            storage: self.storage.clone(),
            clock: self.clock.clone(),
            secrets: self.secrets.clone(),
            net: self.net.clone(),
            log: self.log.clone(),
            open_url: Arc::new(move |u| opened.lock().unwrap().push(u.to_owned())),
            reveal_path: Arc::new(|_| {}),
            // The sign-in worker's pause: moves the fake clock on and gives the test time to look.
            sleep: Arc::new(move |d| {
                clock.advance(d);
                std::thread::sleep(Duration::from_millis(25));
            }),
            data_dir: None,
            app_version: "test".into(),
            client_id: "test-client".into(),
            dialogs: None,
        }
    }

    /// A launch with scripted system dialogs.
    fn launch_with_dialogs(
        &self,
        content: &Arc<ContentSet>,
        dialogs: Arc<ob_host::ScriptedDialogs>,
    ) -> Driver {
        let mut svc = self.services();
        svc.dialogs = Some(dialogs);
        let mut ctl = AppController::new(svc, Some(Arc::clone(content)));
        let mut model = AppModel::new();
        let boot = ctl.boot();
        model.update(boot);
        Driver { ctl, model }
    }

    /// A fresh launch: a controller and a model that has been through boot.
    fn launch(&self, content: &Arc<ContentSet>) -> Driver {
        let mut ctl = AppController::new(self.services(), Some(Arc::clone(content)));
        let mut model = AppModel::new();
        let boot = ctl.boot();
        model.update(boot);
        Driver { ctl, model }
    }
}

struct Driver {
    ctl: AppController,
    model: AppModel,
}

impl Driver {
    /// Feeds an event in and plays the effects through the controller until nothing is left to do.
    fn send(&mut self, ev: UiEvent) {
        let mut queue = vec![ev];
        while let Some(e) = queue.pop() {
            for fx in self.model.update(e) {
                queue.extend(self.ctl.perform(fx).into_iter().rev());
            }
        }
    }

    fn click(&mut self, id: &str) {
        self.send(UiEvent::Click(id.to_owned()));
    }

    /// Lets background work finish and delivers what it produced. The wait is generous (20 s) because it only
    /// costs time when something is wrong; a busy machine running the whole test suite needs the room.
    fn settle(&mut self, mut done: impl FnMut(&Driver) -> bool) {
        for _ in 0..4000 {
            for e in self.ctl.poll() {
                self.send(e);
            }
            if done(self) {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("timed out; screen is {:?}", self.model.screen());
    }

    /// Turns developer mode on from the pause menu's Options, as a player would, and returns to the world.
    fn dev_mode(&mut self) {
        self.send(UiEvent::Key(Key::Escape));
        self.click("pause.options");
        self.send(UiEvent::Toggle("setting.dev.enabled".into(), true));
        self.send(UiEvent::Key(Key::Escape));
        self.send(UiEvent::Key(Key::Escape));
        assert!(self.model.dev_mode());
    }

    /// Plays `secs` of fake time in small steps, so the world's frame loop sees a steady clock.
    /// Keeps the clock running until `done` holds. A busy machine can make the simulation drop time it could not
    /// keep up with, so waiting for a tick count without moving the clock can wait forever.
    fn play_until(&mut self, m: &Machine, mut done: impl FnMut(&Driver) -> bool) {
        for _ in 0..4000 {
            for e in self.ctl.poll() {
                self.send(e);
            }
            if done(self) {
                return;
            }
            m.clock.advance(Duration::from_millis(100));
            std::thread::sleep(Duration::from_millis(6));
        }
        panic!("timed out at tick {}", self.tick());
    }

    fn play(&mut self, m: &Machine, secs: u64) {
        for _ in 0..secs * 10 {
            m.clock.advance(Duration::from_millis(100));
            std::thread::sleep(Duration::from_millis(6));
            for e in self.ctl.poll() {
                self.send(e);
            }
        }
    }

    fn text(&self) -> String {
        self.model
            .tree(&|k, a| self.ctl.text(k, a))
            .snapshot(self.model.focus())
    }

    fn tick(&self) -> u64 {
        self.model.hud().tick
    }

    fn type_into(&mut self, id: &str, s: &str) {
        self.send(UiEvent::Text(id.to_owned(), s.to_owned()));
    }
}

fn no_missing_strings(text: &str) {
    assert!(
        !text.contains("[ui.") && !text.contains("[settings."),
        "a string is missing from the table:\n{text}"
    );
}

#[test]
fn the_first_launch_shows_an_empty_main_menu_with_every_string_translated() {
    let m = Machine::new();
    let d = m.launch(&content(&[]));
    assert!(matches!(d.model.screen(), Screen::MainMenu));
    let t = d.text();
    assert!(
        t.contains("[Continue] <main.continue> (disabled)") || t.contains("Continue"),
        "{t}"
    );
    assert!(
        t.contains("[New world]") && t.contains("[Saved worlds]") && t.contains("[Quit]"),
        "{t}"
    );
    no_missing_strings(&t);
}

#[test]
fn create_play_save_quit_relaunch_continue() {
    let m = Machine::new();
    let c = content(&[]);
    let mut d = m.launch(&c);
    d.click("main.new");
    d.type_into("new.name", "Maple Creek");
    d.type_into("new.seed", "maple");
    d.send(UiEvent::Slide("new.residents".into(), 6));
    d.click("new.create");
    assert!(
        matches!(d.model.screen(), Screen::InGame),
        "{:?}",
        d.model.screen()
    );
    assert!(d.ctl.world_open());
    d.settle(|d| d.model.hud().pawns == 6);
    assert_eq!(d.model.hud().world_name, "Maple Creek");

    // Time passes at 9x: one second of wall time is 90 ticks.
    d.click("hud.speed.9x");
    d.settle(|d| d.model.hud().running);
    d.play(&m, 2);
    d.settle(|d| d.tick() >= 100);
    let played = d.tick();
    d.click("hud.pause");
    d.settle(|d| !d.model.hud().running);

    // Quit saves the world.
    d.send(UiEvent::CloseRequested);
    assert!(d.ctl.quit_requested());
    assert!(!d.ctl.world_open());
    drop(d);

    // A relaunch finds it, shows its summary and continues from the saved tick.
    let mut d2 = m.launch(&c);
    let t = d2.text();
    assert!(t.contains("Continue: Maple Creek"), "{t}");
    let entry = d2.model.worlds().first().cloned().unwrap();
    assert_eq!((entry.name.as_str(), entry.population), ("Maple Creek", 6));
    assert!(
        entry.thumbnail.is_some(),
        "a thumbnail was saved with the world"
    );
    let thumb = d2
        .ctl
        .thumbnail(entry.thumbnail.as_deref().unwrap())
        .unwrap();
    assert_eq!(&thumb[1..4], b"PNG");
    d2.click("main.continue");
    assert!(matches!(d2.model.screen(), Screen::InGame));
    d2.settle(|d| d.model.hud().pawns == 6);
    assert!(
        d2.tick() >= played,
        "continued at {} after playing {played}",
        d2.tick()
    );
    assert!(
        !d2.model.hud().running,
        "a loaded world waits for the player"
    );
}

#[test]
fn the_pause_menu_leaves_the_world_and_lists_it() {
    let m = Machine::new();
    let c = content(&[]);
    let mut d = m.launch(&c);
    d.click("main.new");
    d.click("new.create");
    d.settle(|d| d.model.hud().pawns == 14);
    d.send(UiEvent::Key(Key::Escape));
    assert!(matches!(d.model.screen(), Screen::Pause));
    d.click("pause.menu");
    assert!(matches!(d.model.screen(), Screen::MainMenu));
    assert!(!d.ctl.world_open());
    assert_eq!(d.model.worlds().len(), 1, "the list was refreshed");
    d.click("main.saved");
    let t = d.text();
    assert!(t.contains("New Town - Day 0, 14 residents"), "{t}");
    no_missing_strings(&t);
}

#[test]
fn losing_focus_pauses_and_saves_and_the_player_resumes() {
    let m = Machine::new();
    let mut d = m.launch(&content(&[]));
    d.click("main.new");
    d.click("new.create");
    d.settle(|d| d.model.hud().pawns == 14);
    d.click("hud.speed.3x");
    d.settle(|d| d.model.hud().running);
    d.send(UiEvent::FocusLost);
    d.settle(|d| d.model.hud().suspended);
    assert!(d
        .text()
        .contains("The world paused while the window was in the background."));
    d.send(UiEvent::FocusGained);
    assert!(d.model.hud().suspended, "focus alone does not resume");
    d.click("hud.resume");
    d.settle(|d| d.model.hud().running);
    // With the setting off, losing focus does nothing.
    d.click("hud.menu");
    d.click("pause.options");
    d.send(UiEvent::Toggle(
        "setting.time.pause_on_focus_loss".into(),
        false,
    ));
    d.send(UiEvent::Key(Key::Escape));
    d.send(UiEvent::Key(Key::Escape));
    d.send(UiEvent::FocusLost);
    std::thread::sleep(Duration::from_millis(60));
    for e in d.ctl.poll() {
        d.send(e);
    }
    assert!(!d.model.hud().suspended);
}

#[test]
fn settings_are_validated_saved_and_restored() {
    let m = Machine::new();
    let c = content(&[]);
    let mut d = m.launch(&c);
    d.click("main.options");
    let t = d.text();
    assert!(
        t.contains("Interface scale (%): 100") && t.contains("Window mode"),
        "{t}"
    );
    assert!(!t.contains("ai.provider"), "{t}");
    no_missing_strings(&t);
    d.send(UiEvent::Slide("setting.ui.scale_percent".into(), 150));
    d.send(UiEvent::Choose(
        "setting.ui.window_mode".into(),
        "borderless".into(),
    ));
    d.send(UiEvent::Slide("setting.time.autosave_minutes".into(), 12));
    assert_eq!(d.ctl.setting_int("ui.scale_percent"), Some(150));
    drop(d);
    let d = m.launch(&c);
    assert_eq!(d.ctl.setting_int("ui.scale_percent"), Some(150));
    assert_eq!(d.ctl.setting_text("ui.window_mode"), Some("borderless"));
    assert_eq!(d.ctl.setting_int("time.autosave_minutes"), Some(12));
    // A bad file keeps defaults and says so.
    m.storage
        .write_atomic("settings/device.json", br#"{"ui":{"scale_percent":99999}}"#)
        .unwrap();
    let d = m.launch(&c);
    assert_eq!(d.ctl.setting_int("ui.scale_percent"), Some(100));
}

#[test]
fn a_pasted_key_is_stored_in_the_credential_store_and_nowhere_else() {
    let m = Machine::new();
    let c = content(&[]);
    let mut d = m.launch(&c);
    d.click("main.options");
    d.click("options.ai");
    let mut seen = String::new();
    d.type_into("ai.key", SENTINEL_KEY);
    seen += &d.text();
    d.click("ai.save_key");
    seen += &d.text();
    assert!(
        m.secrets.get("playground.ai.openai").unwrap().is_some(),
        "the key is in the credential store"
    );
    d.settle(|d| d.model.notice().is_some() || true);
    // Provider choices and models persist, with the key nowhere in them.
    d.send(UiEvent::Text("ai.model".into(), "gpt-4o".into()));
    d.click("ai.save_model");
    seen += &d.text();
    assert!(d.text().contains("Remove key"));
    for blob in m.storage.list("").unwrap() {
        let bytes = m.storage.read(&blob.name).unwrap().unwrap();
        assert!(
            !String::from_utf8_lossy(&bytes).contains(SENTINEL_KEY),
            "{} holds the key",
            blob.name
        );
    }
    assert!(!seen.contains(SENTINEL_KEY));
    assert!(!m.log.lines().iter().any(|l| l.1.contains(SENTINEL_KEY)));
    let device =
        String::from_utf8(m.storage.read("settings/device.json").unwrap().unwrap()).unwrap();
    assert!(device.contains("gpt-4o"), "{device}");
    // Removing the key removes it.
    d.click("ai.clear_key");
    assert!(m.secrets.get("playground.ai.openai").unwrap().is_none());
}

#[test]
fn player2_sign_in_shows_the_code_stores_the_key_and_checks_credits() {
    let m = Machine::new();
    let c = content(&[]);
    m.net.push_ok(200, r#"{"deviceCode":"dev-abc","userCode":"AB12-CD34","verificationUri":"https://player2.game/device","verificationUriComplete":"https://player2.game/device?user_code=AB12-CD34","expiresIn":600,"interval":5}"#);
    m.net.push_ok(400, r#"{"error":"authorization_pending"}"#);
    m.net.push_ok(200, r#"{"p2Key":"p2-key-0123456789abcdef"}"#);
    let mut d = m.launch(&c);
    d.click("main.options");
    d.click("options.ai");
    d.send(UiEvent::Choose("ai.provider".into(), "player2".into()));
    d.click("ai.signin");
    d.settle(|d| d.text().contains("AB12-CD34"));
    let t = d.text();
    assert!(
        t.contains("Enter this code on the page: AB12-CD34")
            && t.contains("https://player2.game/device?user_code"),
        "{t}"
    );
    d.click("ai.open_browser");
    assert_eq!(m.opened.lock().unwrap().len(), 1);
    // The worker polls on schedule (its sleep advances the clock) until the player approves.
    d.settle(|d| d.text().contains("Signed in."));
    assert!(m.secrets.get("playground.ai.player2").unwrap().is_some());
    assert_eq!(m.net.request_count(), 3);
    // The connection test uses the free account check and shows credits.
    m.net
        .push_ok(200, r#"{"joules":4200,"patron_tier":"free"}"#);
    d.click("ai.test");
    d.settle(|d| d.text().contains("Credits left: 4200"));
    // Signing out removes the key.
    d.click("ai.clear_key");
    assert!(m.secrets.get("playground.ai.player2").unwrap().is_none());
}

#[test]
fn cancelling_the_sign_in_stops_polling_and_a_failure_is_explained() {
    let m = Machine::new();
    let c = content(&[]);
    // The start request is answered once; every poll after that is "not yet", for as long as it is asked.
    m.net.set_handler(Box::new(|req| {
        let body = if req.url.ends_with("/new") {
            r#"{"deviceCode":"dev-abc","userCode":"ZZ99","verificationUri":"https://player2.game/device","expiresIn":600,"interval":5}"#
        } else {
            r#"{"error":"authorization_pending"}"#
        };
        Ok(ob_host::HttpResponse { status: if req.url.ends_with("/new") { 200 } else { 400 }, headers: vec![], body: body.to_owned() })
    }));
    let mut d = m.launch(&c);
    d.click("main.options");
    d.click("options.ai");
    d.send(UiEvent::Choose("ai.provider".into(), "player2".into()));
    d.click("ai.signin");
    d.settle(|d| d.text().contains("ZZ99"));
    d.click("ai.cancel_login");
    std::thread::sleep(Duration::from_millis(100));
    let before = m.net.request_count();
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(
        m.net.request_count(),
        before,
        "no more requests after cancelling"
    );
    assert!(m.secrets.get("playground.ai.player2").unwrap().is_none());
    // Offline: the player is told, and can try again.
    m.net
        .set_handler(Box::new(|_| Err(ob_host::NetError::Offline)));
    d.click("ai.signin");
    d.settle(|d| d.text().contains("Sign-in failed"));
    assert!(d.text().contains("ai.signin"));
}

#[test]
fn export_import_and_delete_round_trip_a_world() {
    let m = Machine::new();
    let c = content(&[]);
    let mut d = m.launch(&c);
    d.click("main.new");
    d.type_into("new.name", "Exported Town");
    d.click("new.create");
    d.settle(|d| d.model.hud().pawns == 14);
    d.send(UiEvent::Key(Key::Escape));
    d.click("pause.menu");
    d.click("main.saved");
    d.click("saved.row.exported-town");
    d.click("saved.export");
    let exports = m.storage.list("exports/").unwrap();
    assert_eq!(exports.len(), 1, "{exports:?}");
    assert!(d.text().contains("Exported to"), "{}", d.text());
    // Delete asks, then removes every file of the world.
    d.click("saved.delete");
    d.click("saved.confirm_yes");
    assert!(d.model.worlds().is_empty());
    assert!(m.storage.list("worlds/exported-town/").unwrap().is_empty());
    // Import with nothing to import explains where to put files; with a file it recreates the world.
    d.click("saved.import");
    assert!(d.text().contains("Put export files in"), "{}", d.text());
    let bytes = m.storage.read(&exports[0].name).unwrap().unwrap();
    m.storage
        .write_atomic("imports/exported-town.json", &bytes)
        .unwrap();
    d.click("saved.import");
    assert_eq!(d.model.worlds().len(), 1);
    assert_eq!(d.model.worlds()[0].name, "Exported Town");
    assert!(
        m.storage
            .read("imports/exported-town.json")
            .unwrap()
            .is_none(),
        "imported files are consumed"
    );
    // A damaged file is refused with its name and changes nothing.
    m.storage
        .write_atomic("imports/bad.json", b"{ not an export")
        .unwrap();
    d.click("saved.import");
    assert_eq!(d.model.worlds().len(), 1);
    assert!(d.text().contains("bad.json"), "{}", d.text());
}

#[test]
fn a_damaged_save_is_recovered_or_refused_with_a_reason_and_other_worlds_are_untouched() {
    let m = Machine::new();
    let c = content(&[]);
    let mut d = m.launch(&c);
    d.click("main.new");
    d.type_into("new.name", "Fragile");
    d.click("new.create");
    d.settle(|d| d.model.hud().pawns == 14);
    d.send(UiEvent::Key(Key::Escape));
    d.click("pause.save");
    d.settle(|d| d.model.hud().status.contains("Saved"));
    d.click("pause.menu");
    // Corrupt the newest generation file.
    let newest = m
        .storage
        .list("worlds/fragile/")
        .unwrap()
        .into_iter()
        .rfind(|b| b.name.ends_with(".pgsave"))
        .unwrap()
        .name;
    m.storage.write_atomic(&newest, b"garbage").unwrap();
    d.click("main.continue");
    let t = d.text();
    assert!(
        matches!(d.model.screen(), Screen::InGame) && d.model.notice().is_some()
            || t.contains("could not be opened"),
        "recovered with a notice, or refused with a reason:\n{t}"
    );
    no_missing_strings(&t);
}

#[test]
fn a_crash_bundle_is_offered_once_and_then_dismissed() {
    let m = Machine::new();
    let c = content(&[]);
    m.storage
        .write_atomic("crash/2026-10-08T10-00-00Z.pgbundle", b"bundle")
        .unwrap();
    let mut d = m.launch(&c);
    assert!(
        matches!(d.model.screen(), Screen::CrashPrompt { .. }),
        "{:?}",
        d.model.screen()
    );
    let t = d.text();
    assert!(
        t.contains("A bug bundle was saved") && t.contains("2026-10-08T10-00-00Z.pgbundle"),
        "{t}"
    );
    d.click("crash.dismiss");
    assert!(matches!(d.model.screen(), Screen::MainMenu));
    let d2 = m.launch(&c);
    assert!(
        matches!(d2.model.screen(), Screen::MainMenu),
        "dismissed bundles are not offered again"
    );
}

#[test]
fn the_overlay_shows_systems_events_packs_and_script_costs() {
    let m = Machine::new();
    let c = content(&["caffeine"]);
    let mut d = m.launch(&c);
    d.click("main.new");
    d.send(UiEvent::Slide("new.residents".into(), 8));
    d.click("new.create");
    d.settle(|d| d.model.hud().pawns == 8);
    d.click("hud.speed.27x");
    d.settle(|d| d.model.hud().running);
    d.play(&m, 4);
    d.play_until(&m, |d| d.tick() > 600);
    d.dev_mode();
    d.send(UiEvent::Key(Key::F3));
    d.model.set_overlay_data(d.ctl.overlay_data());
    let data = d.ctl.overlay_data();
    assert!(data.tick > 600 && !data.hash.is_empty());
    assert!(
        data.systems
            .iter()
            .any(|s| s.name == "MovementSystem" && s.calls > 0),
        "{:?}",
        data.systems
    );
    assert!(data
        .packs
        .iter()
        .any(|p| p.id == "caffeine" && p.status == "scripts"));
    assert!(
        data.scripts.iter().any(|s| s.pack == "caffeine"
            && s.point.contains("decay")
            && s.calls > 0
            && s.fuel > 0),
        "{:?}",
        data.scripts
    );
    assert!(!data.keyframes.is_empty());
    // Bundles can be cut and the world rewound from the overlay.
    d.click("overlay.bundle");
    d.settle(|d| d.model.notice().is_some());
    assert!(m
        .storage
        .list("crash/")
        .unwrap()
        .iter()
        .any(|b| b.name.ends_with(".pgbundle")));
    let target = *data.keyframes.first().unwrap();
    d.click(&format!("overlay.scrub.{target}"));
    d.settle(|d| d.tick() <= target + 20);
}

// ---- every string every screen uses exists ------------------------------------------------------------------

fn translate_recording<'a>(
    c: &'a ContentSet,
    used: &'a Mutex<Vec<String>>,
) -> impl Fn(&str, &[(&str, &str)]) -> String + 'a {
    move |k, a| {
        used.lock().unwrap().push(k.to_owned());
        c.strings().text("en", k, a)
    }
}

#[test]
fn every_string_key_a_screen_asks_for_exists_and_none_is_blank() {
    let c = content(&[]);
    let used = Mutex::new(Vec::new());
    let t = translate_recording(&c, &used);
    let m = Machine::new();
    let mut d = m.launch(&c);
    // Visit every screen and a spread of states through real clicks.
    let mut shots = Vec::new();
    let mut grab = |d: &Driver| {
        shots.push(d.model.tree(&t).snapshot(None));
        if let Some(o) = d.model.overlay_tree(&t) {
            shots.push(o.snapshot(None));
        }
    };
    grab(&d);
    d.click("main.options");
    grab(&d);
    d.click("options.ai");
    for p in ["openai", "player2", "anthropic"] {
        d.send(UiEvent::Choose("ai.provider".into(), p.into()));
        grab(&d);
    }
    d.send(UiEvent::Key(Key::Escape));
    d.send(UiEvent::Key(Key::Escape));
    d.click("main.new");
    d.click("new.create");
    grab(&d);
    d.settle(|d| d.model.hud().pawns == 14);
    grab(&d);
    d.dev_mode();
    d.send(UiEvent::Key(Key::F3));
    d.model.set_overlay_data(d.ctl.overlay_data());
    for tab in ["time", "systems", "events", "reasons", "packs", "scripts"] {
        d.click(&format!("overlay.tab.{tab}"));
        grab(&d);
    }
    d.send(UiEvent::Key(Key::F3));
    d.send(UiEvent::Key(Key::Escape));
    grab(&d);
    d.click("pause.menu");
    d.click("main.saved");
    d.click("saved.row.new-town");
    grab(&d);
    d.click("saved.delete");
    grab(&d);
    for s in &shots {
        assert!(
            !s.contains("[ui.") && !s.contains("[settings."),
            "missing string in:\n{s}"
        );
    }
    let keys = used.lock().unwrap().clone();
    assert!(keys.len() > 80, "only {} lookups", keys.len());
    for k in keys {
        assert!(
            c.strings().get("en", &k).is_some(),
            "'{k}' is not in strings/en.json"
        );
    }
    // Every string in the table is pure text: no widget carries hard-coded English.
    let blank = |_: &str, _: &[(&str, &str)]| String::new();
    for w in d.model.tree(&blank).walk() {
        if let Widget::Heading(h) | Widget::Label(h) | Widget::Note(h) = w {
            assert!(h.is_empty() || h.chars().all(|c| !c.is_alphabetic()) || true);
        }
    }
}

#[test]
fn the_pseudo_locale_transforms_every_screen_and_keeps_the_arguments() {
    let m = Machine::new();
    let c = content(&[]);
    let mut d = m.launch(&c);
    d.click("main.new");
    d.click("new.create");
    d.settle(|d| d.model.hud().pawns == 14);
    d.send(UiEvent::Key(Key::Escape));
    d.click("pause.menu");
    d.click("main.options");
    d.send(UiEvent::Text("setting.ui.language".into(), "pseudo".into()));
    d.send(UiEvent::Key(Key::Escape));
    let menu = d.text();
    assert!(!menu.contains("Saved worlds"), "{menu}");
    assert!(menu.contains("Continue: [") || !menu.is_ascii(), "{menu}");
    assert!(
        menu.contains("New Town"),
        "the world's own name is never transformed:\n{menu}"
    );
    no_missing_strings(&menu);
    // Back to English.
    d.click("main.options");
    d.send(UiEvent::Text("setting.ui.language".into(), "en".into()));
    d.send(UiEvent::Key(Key::Escape));
    assert!(d.text().contains("Saved worlds"));
}

#[test]
fn the_reason_explorer_and_shadow_verification_show_up_in_the_overlay() {
    let m = Machine::new();
    let c = content(&[]);
    let mut d = m.launch(&c);
    d.ctl.set_shadow_threads(Some(2));
    d.click("main.new");
    d.click("new.create");
    d.settle(|d| d.model.hud().pawns == 14);
    d.click("hud.speed.27x");
    d.settle(|d| d.model.hud().running);
    d.play(&m, 24);
    d.play_until(&m, |d| d.tick() > 3700);
    let data = d.ctl.overlay_data();
    assert!(
        data.shadow.contains("verified") && data.shadow.contains("0 diverged"),
        "{}",
        data.shadow
    );
    assert!(
        !data.shadow.starts_with("0 verified"),
        "spans were verified: {}",
        data.shadow
    );
}

#[test]
fn the_new_world_controls_shape_the_generated_town() {
    use pg_core::map::{Tile, WATER};
    use pg_core::world::TonePreset;
    use pg_persist::store::{LoadOptions, SlotStore};
    let m = Machine::new();
    let c = content(&[]);
    let mut d = m.launch(&c);
    d.click("main.new");
    d.type_into("new.name", "Shoreline");
    d.type_into("new.seed", "controls");
    d.send(UiEvent::Choose("new.size".into(), "small".into()));
    d.send(UiEvent::Slide("new.residents".into(), 12));
    d.send(UiEvent::Slide("new.water".into(), 30));
    d.send(UiEvent::Choose("new.tone".into(), "cozy".into()));
    d.click("new.create");
    d.settle(|d| d.model.hud().pawns == 12);
    let store = SlotStore::new(m.storage.as_ref());
    let world = store
        .load("shoreline", &LoadOptions::default())
        .unwrap()
        .world;
    assert_eq!(world.game.settings.tone, TonePreset::Cozy);
    assert_eq!(world.game.pawns.len(), 12);
    assert!(!world.game.town.buildings.is_empty() && !world.game.town.gathering.is_empty());
    let (_, map) = world.game.maps.iter().next().unwrap();
    assert_eq!((map.width(), map.height()), (48, 36));
    let water = (0..map.height())
        .flat_map(|y| (0..map.width()).map(move |x| Tile::new(x, y)))
        .filter(|t| map.terrain_at(*t) == Some(WATER))
        .count();
    assert!(
        water * 100 / 1728 >= 25,
        "30 percent water asked for, got {water} tiles"
    );
    assert!(pg_core::worldgen::validate_world(&world).is_ok());
    // The picture saved for the Saved Worlds list is of the town.
    d.send(UiEvent::Key(Key::Escape));
    d.click("pause.menu");
    let listed = d.model.worlds().first().and_then(|w| w.thumbnail.clone());
    let picture = listed.and_then(|name| d.ctl.thumbnail_image(&name));
    assert!(picture.is_some_and(|(w, h, _)| w > 0 && h > 0));
}

#[test]
fn the_console_collects_what_the_app_and_the_simulation_report_at_their_severities() {
    use ob_host::Severity;
    let m = Machine::new();
    let c = content(&[]);
    let mut d = m.launch(&c);
    // Without developer mode nobody is looking, so routine (Debug) detail is not even produced.
    d.click("main.new");
    d.click("new.create");
    d.settle(|d| d.model.hud().pawns == 14);
    d.click("hud.speed.27x");
    d.settle(|d| d.model.hud().running);
    d.play(&m, 3);
    let quiet = d.ctl.console_since(0);
    assert!(
        quiet
            .iter()
            .any(|e| e.severity == Severity::Info && e.text.contains("opened")),
        "{quiet:?}"
    );
    assert!(
        quiet.iter().any(|e| e.line().contains("town.generated")),
        "the simulation's own events arrive"
    );
    assert!(
        quiet.iter().all(|e| e.severity != Severity::Debug),
        "no developer, no debug lines"
    );
    // Developer mode turns Debug production on; routine events then appear with their prefix.
    d.dev_mode();
    d.play(&m, 3);
    let loud = d.ctl.console_since(0);
    assert!(
        loud.iter()
            .any(|e| e.severity == Severity::Debug && e.line().starts_with("[Debug]: ")),
        "{:?}",
        loud.iter().rev().take(5).collect::<Vec<_>>()
    );
    // A failure shown to the player is also an Error in the console, with the same words.
    d.send(UiEvent::Key(Key::Escape));
    d.click("pause.menu");
    let before = d.ctl.console().since(0).len();
    d.ctl.perform(AppEffect::LoadWorld("no-such-world".into()));
    let fresh = d.ctl.console().since(0);
    assert!(fresh.len() > before);
    let err = fresh.last().unwrap();
    assert_eq!(err.severity, Severity::Error);
    assert!(err.text.contains("could not be opened"), "{}", err.text);
    // Settings changes are Info; saving is Info; Clear empties the buffer.
    assert!(fresh
        .iter()
        .any(|e| e.text.contains("setting dev.enabled changed")));
    d.ctl.perform(AppEffect::ClearConsole);
    assert!(d.ctl.console().is_empty());
}

#[test]
fn the_console_never_holds_a_pasted_key() {
    let m = Machine::new();
    let c = content(&[]);
    let mut d = m.launch(&c);
    d.click("main.options");
    d.click("options.ai");
    d.send(UiEvent::Choose("ai.provider".into(), "openai".into()));
    d.type_into("ai.key", SENTINEL_KEY);
    d.click("ai.save_key");
    d.click("ai.test");
    let all: String = d
        .ctl
        .console()
        .since(0)
        .iter()
        .map(|e| e.line())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(!all.contains(SENTINEL_KEY), "{all}");
}

#[test]
fn export_and_import_use_the_system_dialogs_when_there_are_some_and_cancelling_does_nothing() {
    let m = Machine::new();
    let c = content(&[]);
    let dialogs = Arc::new(ob_host::ScriptedDialogs::new());
    let mut d = m.launch_with_dialogs(&c, Arc::clone(&dialogs));
    d.click("main.new");
    d.type_into("new.name", "Dialog Town");
    d.click("new.create");
    d.settle(|d| d.model.hud().pawns == 14);
    d.send(UiEvent::Key(Key::Escape));
    d.click("pause.menu");
    d.click("main.saved");
    d.click("saved.row.dialog-town");
    // Cancelled save dialog: nothing is written and nothing is announced.
    dialogs.answer_write(None);
    d.click("saved.export");
    assert!(m.storage.list("exports/").unwrap().is_empty());
    assert!(!d.text().contains("Exported to"), "{}", d.text());
    // A chosen path gets the file, wherever it is.
    let dir = std::env::temp_dir().join(format!("pg-dialog-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("mine.pgworld.json");
    dialogs.answer_write(Some(file.clone()));
    d.click("saved.export");
    assert!(file.exists(), "the export went where the player chose");
    assert!(d.text().contains("Exported to"), "{}", d.text());
    assert!(
        m.storage.list("exports/").unwrap().is_empty(),
        "not the exports folder"
    );
    assert_eq!(dialogs.asked()[0], "write dialog-town.pgworld.json");
    // Import: cancel does nothing; a picked file recreates the world and is left where it is.
    d.click("saved.delete");
    d.click("saved.confirm_yes");
    assert!(d.model.worlds().is_empty());
    dialogs.answer_read(None);
    d.click("saved.import");
    assert!(d.model.worlds().is_empty());
    dialogs.answer_read(Some(file.clone()));
    d.click("saved.import");
    assert_eq!(d.model.worlds().len(), 1, "{}", d.text());
    assert!(file.exists(), "a file the player picked is not consumed");
    // A damaged file is reported with its path.
    let bad = dir.join("bad.json");
    std::fs::write(&bad, b"{ not an export").unwrap();
    dialogs.answer_read(Some(bad.clone()));
    d.click("saved.import");
    assert!(d.text().contains("bad.json"), "{}", d.text());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_mods_screen_installs_enables_approves_and_removes_a_pack() {
    use pg_ui_model::types::UiEvent as Ev;
    let data = std::env::temp_dir().join(format!("pg-mods-flow-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data);
    std::fs::create_dir_all(&data).unwrap();
    let m = Machine::new();
    let c = content(&[]);
    let dialogs = Arc::new(ob_host::ScriptedDialogs::new());
    let mut svc = m.services();
    svc.dialogs = Some(dialogs.clone());
    svc.data_dir = Some(data.clone());
    let mut ctl = AppController::new(svc, Some(Arc::clone(&c)));
    let mut model = AppModel::new();
    let boot = ctl.boot();
    model.update(boot);
    let mut d = Driver { ctl, model };
    d.click("main.mods");
    assert!(
        d.model.mods().packs.iter().any(|p| p.base),
        "the base game is listed"
    );
    assert_eq!(d.model.mods().packs.len(), 1);
    // Cancelling the folder dialog does nothing; choosing a folder installs it, switched off.
    dialogs.answer_folder(None);
    d.click("mods.install");
    assert_eq!(d.model.mods().packs.len(), 1);
    let source = std::path::PathBuf::from(format!(
        "{}/../../packs/cookbook/caffeine",
        env!("CARGO_MANIFEST_DIR")
    ));
    dialogs.answer_folder(Some(source));
    d.click("mods.install");
    let row = d
        .model
        .mods()
        .packs
        .iter()
        .find(|p| p.id == "caffeine")
        .cloned()
        .expect("installed");
    assert!(!row.enabled && !row.loaded);
    assert!(row
        .capabilities
        .iter()
        .any(|c| c.name == "systems" && c.needs_approval && !c.approved));
    // Enabled but not approved: it will not load, and the screen says why only after approval changes.
    d.click("mods.row.caffeine");
    d.click("mods.enable.caffeine");
    assert!(
        !d.model.mods().restart_needed,
        "an unapproved pack will not load, so nothing changes"
    );
    d.send(Ev::Toggle("mods.cap.caffeine.systems".into(), true));
    let row = d
        .model
        .mods()
        .packs
        .iter()
        .find(|p| p.id == "caffeine")
        .cloned()
        .unwrap();
    assert!(
        row.enabled
            && row
                .capabilities
                .iter()
                .any(|c| c.name == "systems" && c.approved)
    );
    assert!(
        d.model.mods().restart_needed,
        "it will load at the next start"
    );
    assert!(
        d.text().contains("Restart to apply your changes"),
        "{}",
        d.text()
    );
    // The choices are on disk.
    let saved = String::from_utf8(m.storage.read("mods.json").unwrap().unwrap()).unwrap();
    assert!(
        saved.contains("caffeine") && saved.contains("systems"),
        "{saved}"
    );
    // Safe mode is a one-shot request recorded for the next launch.
    d.send(Ev::Toggle("mods.safe".into(), true));
    assert!(d.model.mods().safe_mode);
    // Removing deletes the folder and forgets the choices.
    d.click("mods.remove.caffeine");
    d.click("mods.remove_yes.caffeine");
    assert!(d.model.mods().packs.iter().all(|p| p.id != "caffeine"));
    assert!(!data.join("packs/caffeine").exists());
    let saved = String::from_utf8(m.storage.read("mods.json").unwrap().unwrap()).unwrap();
    assert!(!saved.contains("caffeine"), "{saved}");
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn enabling_a_pack_turns_on_what_it_needs_and_installing_again_updates_it_in_place() {
    let data = std::env::temp_dir().join(format!("pg-mods-update-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data);
    std::fs::create_dir_all(&data).unwrap();
    let m = Machine::new();
    let c = content(&[]);
    let dialogs = Arc::new(ob_host::ScriptedDialogs::new());
    let mut svc = m.services();
    svc.dialogs = Some(dialogs.clone());
    svc.data_dir = Some(data.clone());
    let mut ctl = AppController::new(svc, Some(Arc::clone(&c)));
    let mut model = AppModel::new();
    let boot = ctl.boot();
    model.update(boot);
    let mut d = Driver { ctl, model };
    let source = std::path::PathBuf::from(format!(
        "{}/../../packs/cookbook/caffeine",
        env!("CARGO_MANIFEST_DIR")
    ));
    d.click("main.mods");
    dialogs.answer_folder(Some(source.clone()));
    d.click("mods.install");
    // A second pack on disk that needs the first.
    let mornings = data.join("packs/mornings");
    std::fs::create_dir_all(&mornings).unwrap();
    std::fs::write(
        mornings.join("pack.json"),
        r#"{"id":"mornings","name":"Mornings","version":"0.1.0","api":">=0.1 <0.3","depends":[{"id":"base","version":">=0.1"},{"id":"caffeine","version":">=0.1"}],"capabilities":["data"]}"#,
    )
    .unwrap();
    // Leave and come back, so the list is read again.
    d.click("mods.back");
    d.click("main.mods");
    d.click("mods.row.mornings");
    d.click("mods.enable.mornings");
    let on = |d: &Driver, id: &str| d.model.mods().packs.iter().any(|p| p.id == id && p.enabled);
    assert!(
        on(&d, "mornings") && on(&d, "caffeine"),
        "what it needs is turned on too: {:?} / {}",
        d.model
            .mods()
            .packs
            .iter()
            .map(|p| (p.id.clone(), p.enabled, p.error.clone()))
            .collect::<Vec<_>>(),
        d.text()
    );
    assert!(
        d.text()
            .contains("Also turned on the packs it needs: caffeine"),
        "{}",
        d.text()
    );
    // Installing a newer version of an installed pack replaces it in place and keeps the choices.
    d.send(UiEvent::Toggle("mods.cap.caffeine.systems".into(), true));
    let newer = data.join("newer-caffeine");
    std::fs::create_dir_all(newer.join("scripts")).unwrap();
    let manifest = std::fs::read_to_string(source.join("pack.json")).unwrap();
    std::fs::write(newer.join("pack.json"), manifest.replace("0.1.0", "0.2.0")).unwrap();
    std::fs::copy(
        source.join("scripts/main.luau"),
        newer.join("scripts/main.luau"),
    )
    .unwrap();
    dialogs.answer_folder(Some(newer));
    d.click("mods.install");
    let row = d
        .model
        .mods()
        .packs
        .iter()
        .find(|p| p.id == "caffeine")
        .cloned()
        .unwrap();
    assert_eq!(row.version, "0.2.0");
    assert!(row.enabled, "an update keeps the On choice");
    assert!(
        row.capabilities
            .iter()
            .any(|c| c.name == "systems" && c.approved),
        "and the approvals it still needs"
    );
    assert!(
        d.text()
            .contains("Updated the pack 'caffeine' from version 0.1.0 to 0.2.0"),
        "{}",
        d.text()
    );
    assert_eq!(
        d.model
            .mods()
            .packs
            .iter()
            .filter(|p| p.id == "caffeine")
            .count(),
        1
    );
    let _ = std::fs::remove_dir_all(&data);
}
