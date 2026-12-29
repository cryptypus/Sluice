//! Fills a test database with many programs, to see how the app copes.
//!
//! sluice-seed <database> <folder of the programs> <number>

use sluice_core::plan::Why;
use sluice_core::{Direction, Signature};
use sluice_storage::{Database, Entry, MINUTE_MS, Program};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [file, folder, number] = &args[..] else {
        eprintln!("sluice-seed <database> <folder of the programs> <number>");
        std::process::exit(2);
    };
    let number: i64 = number.parse().expect("a number");
    let now = SystemTime::now().duration_since(UNIX_EPOCH).expect("clock").as_millis() as i64;
    let mut db = Database::open(Path::new(file), now).expect("database").database;
    let mut entries = Vec::new();
    for i in 0..number {
        let program = Program {
            id: 0,
            path: format!(r"{folder}\seed-{i:05}.exe"),
            name: format!("Seed program {i}"),
            signature: if i % 3 == 0 { Signature::Unsigned } else { Signature::Valid(format!("Test signer {}", i % 40)) },
            sha256: format!("{i:064x}"),
            size: 1000 + i as u64,
            modified: now,
            first_seen: now - i * MINUTE_MS,
            last_seen: now - i * 1000,
            note: String::new(),
            group: String::new(),
        };
        let id = db.save_program(&program).expect("save");
        for back in 0..(i % 5) {
            let blocked = (i + back) % 7 == 0;
            entries.push((
                Entry {
                    minute: (now / MINUTE_MS - back * 9) * MINUTE_MS,
                    program: id,
                    direction: Direction::Out,
                    remote: format!("192.0.2.{}", i % 250),
                    port: 443,
                    protocol: 6,
                    allowed: !blocked,
                    why: blocked.then_some(Why::Mode),
                },
                1,
            ));
        }
    }
    db.record(entries, [], []).expect("history");
    db.checkpoint().expect("checkpoint");
    println!("{number} programs");
}
