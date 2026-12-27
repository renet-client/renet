//! Behaviour tests of the parts whose C++ lives in the game client
//! (binds input handling, history, completion) and of the public API.
use std::cell::RefCell;
use std::rc::Rc;

use renet_console::binds::*;
use renet_console::completion::*;
use renet_console::keys::*;
use renet_console::*;

fn setup() -> (
    Console,
    renet_console::config::SharedConfigManager,
    SharedBinds,
    Rc<RefCell<Vec<String>>>,
) {
    let mut c = Console::new(CFGFLAG_CLIENT);
    let log = Rc::new(RefCell::new(Vec::new()));
    let l = log.clone();
    c.set_log_sink(Rc::new(move |m: &LogMessage| {
        l.borrow_mut().push(format!("{}: {}", m.system, m.line))
    }));
    let cfg = ConfigManager::init(&mut c);
    let b = Rc::new(RefCell::new(Binds::new()));
    Binds::register(&b, &mut c, &cfg);
    (c, cfg, b, log)
}

#[test]
fn defaults_and_config_values() {
    let (mut c, cfg, b, _) = setup();
    assert_eq!(b.borrow().get(KEY_SPACE, 0), "+jump");
    assert_eq!(c.config.cl_race_binds_set, 3);
    c.exec("cl_predict 0; player_name \"nameless tee\"");
    assert_eq!(c.config.cl_predict, 0);
    assert_eq!(c.config.player_name, "nameless tee");
    c.exec("cl_antiping_percent 1000");
    assert_eq!(c.config.cl_antiping_percent, 100); // clamped
    let lines = cfg.borrow().save_lines(&c);
    assert!(lines.contains(&"cl_predict 0".to_string()));
    assert!(lines.contains(&"player_name \"nameless tee\"".to_string()));
    assert!(lines.contains(&"unbindall".to_string()));
    assert!(lines.contains(&"bind space \"+jump\"".to_string()));
}

#[test]
fn bind_press_release() {
    let (mut c, _cfg, b, _) = setup();
    let hits = Rc::new(RefCell::new(Vec::new()));
    let h = hits.clone();
    c.register(
        "+probe",
        "?i",
        CFGFLAG_CLIENT,
        Rc::new(move |_c: &mut Console, r: &mut ConResult| h.borrow_mut().push(r.get_integer(0))),
        "",
    );
    c.exec("bind shift+a +probe");
    assert_eq!(b.borrow().get(KEY_A, 1 << key_modifier::SHIFT), "+probe");
    let shift = 1 << key_modifier::SHIFT;
    assert!(on_input(&b, &mut c, KEY_A, FLAG_PRESS, shift, false));
    assert!(on_input(&b, &mut c, KEY_A, FLAG_RELEASE, shift, false));
    assert_eq!(*hits.borrow(), vec![1, 0]);
    // releasing the modifier first releases the bind too
    on_input(&b, &mut c, KEY_A, FLAG_PRESS, shift, false);
    on_input(&b, &mut c, KEY_LSHIFT, FLAG_RELEASE, 0, false);
    assert_eq!(*hits.borrow(), vec![1, 0, 1, 0]);
}

#[test]
fn history_up_down() {
    let mut h = History::new();
    for l in ["a", "b", "b", "c"] {
        h.add(l);
    }
    assert_eq!(h.entries(), vec!["a", "b", "c"]);
    assert_eq!(h.up().as_deref(), Some("c"));
    assert_eq!(h.up().as_deref(), Some("b"));
    assert_eq!(h.up().as_deref(), Some("a"));
    assert_eq!(h.up().as_deref(), Some("a"));
    assert_eq!(h.down().as_deref(), Some("b"));
    assert_eq!(h.down().as_deref(), Some("c"));
    assert_eq!(h.down(), None);
}

#[test]
fn tab_completion() {
    let (c, cfg, _b, _) = setup();
    let none = |_: &str| Vec::new();
    let m = cfg.borrow();
    let src = CompletionSources {
        config: Some(&m),
        maps: &none,
        tunings: &none,
    };
    let mut comp = Completion::new(CFGFLAG_CLIENT);
    comp.on_input_changed(&c, "cl_predict_d", 12, false, false);
    let (line, cur) = comp
        .tab(&c, 1, "cl_predict_d", 12, true, false, &src)
        .unwrap();
    assert_eq!(line, "cl_predict_dummy");
    assert_eq!(cur, 16);
    // argument completion for `bind <key>`
    let mut comp = Completion::new(CFGFLAG_CLIENT);
    comp.on_input_changed(&c, "bind spa", 8, false, false);
    let (line, _) = comp.tab(&c, 1, "bind spa", 8, true, false, &src).unwrap();
    assert_eq!(line, "bind space");

    // modifier suggestions on empty key argument
    let mut comp = Completion::new(CFGFLAG_CLIENT);
    comp.on_input_changed(&c, "bind ", 5, false, false);
    comp.update_suggestions(&c, "bind ", 5, false, &src);
    assert_eq!(
        &comp.argument_suggestions[..4],
        &["ctrl+", "shift+", "alt+", "gui+"]
    );

    // partial modifier completion
    let mut comp = Completion::new(CFGFLAG_CLIENT);
    comp.on_input_changed(&c, "unbind ct", 9, false, false);
    let (line, _) = comp.tab(&c, 1, "unbind ct", 9, true, false, &src).unwrap();
    assert_eq!(line, "unbind ctrl+");

    // key and remaining modifier completion after `<modifier>+`
    let mut comp = Completion::new(CFGFLAG_CLIENT);
    comp.on_input_changed(&c, "unbind ctrl+sp", 14, false, false);
    let (line, _) = comp
        .tab(&c, 1, "unbind ctrl+sp", 14, true, false, &src)
        .unwrap();
    assert_eq!(line, "unbind ctrl+space");

    let mut comp = Completion::new(CFGFLAG_CLIENT);
    comp.on_input_changed(&c, "bind ctrl+s", 11, false, false);
    comp.update_suggestions(&c, "bind ctrl+s", 11, false, &src);
    assert!(comp.argument_suggestions.contains(&"ctrl+shift+".to_string()));
    assert!(comp.argument_suggestions.contains(&"ctrl+space".to_string()));
    assert!(!comp.argument_suggestions.contains(&"ctrl+ctrl+".to_string()));

    // chained modifiers without duplicates and rejection of invalid modifiers
    let chained = possible_keys("SHIFT+ctrl+");
    assert!(chained.contains(&"shift+ctrl+alt+".to_string()));
    assert!(chained.contains(&"shift+ctrl+gui+".to_string()));
    assert!(chained.contains(&"shift+ctrl+a".to_string()));
    assert!(!chained.contains(&"shift+ctrl+shift+".to_string()));
    assert!(!chained.contains(&"shift+ctrl+ctrl+".to_string()));
    assert!(possible_keys("ctrl+ctrl+").is_empty());
    assert!(possible_keys("foo+").is_empty());
}
