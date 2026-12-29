use super::*;

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sluice-storage-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir.join("sluice.db")
}

fn program(path: &str) -> Program {
    Program {
        id: 0,
        path: path.into(),
        name: "Test".into(),
        signature: Signature::Unsigned,
        sha256: String::new(),
        size: 1,
        modified: 2,
        first_seen: 3,
        last_seen: 4,
        note: String::new(),
        group: String::new(),
    }
}

fn entry(minute: Millis, program: i64, allowed: bool) -> Entry {
    let why = (!allowed).then_some(Why::Rule(1));
    Entry { minute, program, direction: Direction::Out, remote: "1.2.3.4".into(), port: 443, protocol: 6, allowed, why }
}

#[test]
fn keeps_everything_over_a_restart() {
    let path = temp("restart");
    let mut db = Database::open(&path, 0).unwrap().database;
    let mut p = program(r"C:\A.exe");
    p.id = db.save_program(&p).unwrap();
    p.note = "mine".into();
    db.save_program(&p).unwrap();
    let mut rules = [Rule::for_program(r"C:\A.exe", None, Action::Block)];
    let mut profiles = [Profile { id: 0, name: "Home".into(), mode: Some(Mode::Ask), networks: vec!["n".into()] }];
    db.replace_rules(&mut rules, &mut profiles, None).unwrap();
    db.set_setting("mode", &Mode::Ask).unwrap();
    db.save_blocklist(&Blocklist { id: 0, name: "l".into(), enabled: true, added: 1, ranges: vec!["1.0.0.0/8".parse().unwrap()] })
        .unwrap();
    drop(db);

    let opened = Database::open(&path, 0).unwrap();
    assert!(opened.damaged.is_none());
    let db = opened.database;
    assert_eq!(db.programs().unwrap(), vec![p]);
    assert_eq!(db.rules().unwrap(), rules);
    assert_eq!(db.profiles().unwrap(), profiles);
    assert_eq!(db.setting::<Mode>("mode").unwrap(), Some(Mode::Ask));
    assert_eq!(db.setting::<Mode>("other").unwrap(), None);
    assert_eq!(db.blocklists().unwrap()[0].ranges.len(), 1);
}

#[test]
fn a_damaged_file_is_kept_and_replaced() {
    let path = temp("damaged");
    for content in [b"this is not a database, but it is long enough to be read as one".repeat(100), {
        drop(Database::open(&path, 0).unwrap());
        let mut bytes = std::fs::read(&path).unwrap();
        bytes[4096..].fill(0xAA);
        bytes
    }] {
        std::fs::write(&path, &content).unwrap();
        let opened = Database::open(&path, 7).unwrap();
        let kept = opened.damaged.expect("damage was not noticed");
        assert_eq!(std::fs::read(&kept).unwrap(), content);
        assert!(opened.database.rules().unwrap().is_empty());
        drop(opened.database);
        assert!(Database::open(&path, 8).unwrap().damaged.is_none());
        std::fs::remove_file(kept).unwrap();
    }
}

#[test]
fn an_unreadable_rule_counts_as_damage() {
    let path = temp("rule");
    let db = Database::open(&path, 0).unwrap().database;
    db.db.execute("INSERT INTO rules VALUES (1, '{\"action\":\"explode\"}')", []).unwrap();
    drop(db);
    assert!(Database::open(&path, 1).unwrap().damaged.is_some());
}

#[test]
fn rules_get_ids_and_steps_can_be_undone() {
    let mut db = Database::in_memory().unwrap();
    let mut rules = vec![Rule::for_program("a", None, Action::Block)];
    db.replace_rules(&mut rules, &mut [], Some(("Block a", 5))).unwrap();
    let first = rules[0].id;
    rules.push(Rule::for_program("b", None, Action::Block));
    db.replace_rules(&mut rules, &mut [], Some(("Block b", 6))).unwrap();
    assert_eq!(rules[0].id, first);
    assert_ne!(rules[1].id, 0);

    let (step, name) = db.last_step().unwrap().unwrap();
    assert_eq!(name, "Block b");
    let (before, _) = db.snapshot(step).unwrap().unwrap();
    assert_eq!(before, rules[..1]);
    db.forget_step(step).unwrap();
    assert_eq!(db.last_step().unwrap().unwrap().1, "Block a");
    assert!(db.snapshots().unwrap().is_empty(), "undo steps are not shown as snapshots");

    for i in 0..60 {
        db.replace_rules(&mut rules, &mut [], Some(("again", i))).unwrap();
    }
    let n: i64 = db.db.query_row("SELECT count(*) FROM snapshots", [], |r| r.get(0)).unwrap();
    assert_eq!(n, UNDO_STEPS);
}

#[test]
fn history_adds_up_filters_and_expires() {
    let mut db = Database::in_memory().unwrap();
    db.record([(entry(60_000, 1, true), 2), (entry(60_000, 1, false), 1)], [(1, 0, 10, 20)], []).unwrap();
    db.record([(entry(60_000, 1, false), 4), (entry(120_000, 2, true), 1)], [(1, 0, 5, 5)], []).unwrap();
    let all = db.history(&HistoryFilter::default(), 10).unwrap();
    assert_eq!(all.len(), 3);
    assert!(all[0].0 > all[1].0);
    let blocked = db.history(&HistoryFilter { allowed: Some(false), ..Default::default() }, 10).unwrap();
    assert_eq!((blocked.len(), blocked[0].2, blocked[0].1.why), (1, 5, Some(Why::Rule(1))));
    let count = |f: HistoryFilter| db.history(&f, 10).unwrap().len();
    assert_eq!(count(HistoryFilter { program: Some(2), ..Default::default() }), 1);
    assert_eq!(count(HistoryFilter { text: Some("2.3".into()), ..Default::default() }), 3);
    assert_eq!(count(HistoryFilter { text: Some("443".into()), ..Default::default() }), 3);
    assert_eq!(count(HistoryFilter { text: Some("9.9".into()), ..Default::default() }), 0);
    assert_eq!(count(HistoryFilter { before: Some(all[1].0), ..Default::default() }), 1);
    assert_eq!(count(HistoryFilter { since: Some(120_000), ..Default::default() }), 1);
    assert_eq!(count(HistoryFilter { until: Some(120_000), ..Default::default() }), 2);
    assert_eq!(db.usage_since(0).unwrap(), vec![(0, 1, 15, 25)]);
    assert_eq!(db.minutes_since(60_000).unwrap().len(), 3);
    assert_eq!(db.delete_history_before(120_000).unwrap(), 2);
    assert_eq!(db.history(&HistoryFilter::default(), 10).unwrap().len(), 1);
}

#[test]
fn sums_for_charts() {
    let mut db = Database::in_memory().unwrap();
    db.record([(entry(60_000, 1, true), 2), (entry(120_000, 1, false), 5), (entry(600_000, 2, true), 1)], [], []).unwrap();
    let mut all = db.counts_since(60_000, 120_000, None).unwrap();
    all.sort();
    assert_eq!(all, [(0, 1, false, 5), (0, 1, true, 2), (4, 2, true, 1)]);
    assert_eq!(db.counts_since(60_000, 120_000, Some(2)).unwrap(), [(4, 2, true, 1)]);
    let top = db.top_addresses(0, None, 5).unwrap();
    assert_eq!((top.len(), top[0].1, top[0].2), (1, 3, 5));
    assert!(db.top_addresses(700_000, None, 5).unwrap().is_empty());
}

#[test]
fn names_are_found_and_leave_with_their_addresses() {
    let mut db = Database::in_memory().unwrap();
    db.record([(entry(60_000, 1, true), 1)], [], []).unwrap();
    let remote = db.history(&HistoryFilter::default(), 1).unwrap()[0].1.remote.clone();
    db.save_names([(remote.clone(), "old.example.com".into()), ("9.9.9.9".into(), "gone.example.com".into())]).unwrap();
    db.save_names([(remote.clone(), "www.example.com".into())]).unwrap();
    let found = db.history(&HistoryFilter { text: Some("WWW.exam".into()), ..Default::default() }, 9).unwrap();
    assert_eq!(found.len(), 1);
    db.delete_history_before(0).unwrap();
    assert_eq!(db.names().unwrap(), [(remote, "www.example.com".to_owned())]);
    db.delete_history_before(120_000).unwrap();
    assert!(db.names().unwrap().is_empty());
}

#[test]
fn an_older_version_can_open_the_database_again() {
    // It checks this number, and does not mind a table it does not know.
    let db = Database::in_memory().unwrap();
    let version: i64 = db.db.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
    assert_eq!(version, 1);
}

#[test]
fn forgetting_a_program_forgets_what_it_did() {
    let mut db = Database::in_memory().unwrap();
    let id = db.save_program(&program("a")).unwrap();
    db.record([(entry(0, id, true), 1)], [(id, 0, 1, 1)], [(id, 99)]).unwrap();
    assert_eq!(db.programs().unwrap()[0].last_seen, 99);
    db.delete_programs(&[id]).unwrap();
    assert!(db.programs().unwrap().is_empty() && db.history(&HistoryFilter::default(), 9).unwrap().is_empty());
}

#[test]
fn history_can_be_searched_by_program_name() {
    let mut db = Database::in_memory().unwrap();
    let browser = db.save_program(&Program { name: "Browser".into(), ..program("b") }).unwrap();
    let other = db.save_program(&program("c")).unwrap();
    db.record([(entry(0, browser, true), 1), (entry(0, other, true), 1)], [], []).unwrap();
    let found = db.history(&HistoryFilter { text: Some("bROW".into()), ..Default::default() }, 10).unwrap();
    assert_eq!(found.iter().map(|r| r.1.program).collect::<Vec<_>>(), [browser]);
}

#[test]
fn a_newer_database_is_refused_and_left_alone() {
    let path = temp("newer");
    let db = Database::open(&path, 0).unwrap().database;
    db.db.pragma_update(None, "user_version", 99).unwrap();
    drop(db);
    let error = Database::open(&path, 1).err().expect("must be refused");
    assert!(error.to_string().contains("newer version"), "{error}");
    assert_eq!(std::fs::read_dir(path.parent().unwrap()).unwrap().count(), 1, "nothing was moved aside");
}
