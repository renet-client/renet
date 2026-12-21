//! The console as a standalone shell: every config variable, `bind`,
//! `exec`, `echo`, `toggle` ... on stdin, output on stdout.
//!
//! cargo run -p renet-console --example shell
use std::io::BufRead;
use std::rc::Rc;

use renet_console::binds::Binds;
use renet_console::*;

struct Dir;
impl ConsoleStorage for Dir {
    fn read_file(&self, name: &str, _ty: i32) -> Option<Vec<u8>> {
        std::fs::read(name).ok()
    }
}

fn main() {
    let mut console = Console::new(CFGFLAG_CLIENT | CFGFLAG_SERVER);
    console.set_log_sink(Rc::new(|m: &LogMessage| {
        println!(
            "{} {}: {}",
            ["E", "W", "I", "D", "T"][m.level as usize],
            m.system,
            m.line
        )
    }));
    console.set_storage(Rc::new(Dir));
    let config = ConfigManager::init(&mut console);
    let binds = Rc::new(std::cell::RefCell::new(Binds::new()));
    Binds::register(&binds, &mut console, &config);
    let mut history = renet_console::completion::History::new();
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        if line.is_empty() {
            continue;
        }
        history.add(&line);
        println!("> {line}");
        console.execute_line(&line, CLIENT_ID_UNSPECIFIED, true);
    }
}
