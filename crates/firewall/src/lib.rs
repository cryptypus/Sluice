//! Keeps the filters in Windows equal to a [`Plan`].

use sluice_core::plan::{FilterSpec, Plan};
use sluice_platform::wfp::{Blocked, Session};
use sluice_platform::{Error, Result};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// Where filters go. The real one is [`Wfp`]; tests of the service use a fake.
pub trait Engine: Send {
    /// Removes and adds filters, all or nothing. Returns the new ids.
    fn change(&mut self, remove: &[u64], add: &[&FilterSpec]) -> Result<Vec<u64>>;
    /// Starts over after an error. All filters are gone afterwards.
    fn reopen(&mut self) -> Result<()>;
    /// How many of our filters Windows has.
    fn count(&self) -> Result<usize>;
}

type OnBlocked = Arc<dyn Fn(Blocked) + Send + Sync>;

pub struct Wfp {
    session: Option<Session>,
    on_blocked: OnBlocked,
}

impl Wfp {
    pub fn open(on_blocked: impl Fn(Blocked) + Send + Sync + 'static) -> Result<Self> {
        let mut wfp = Wfp { session: None, on_blocked: Arc::new(on_blocked) };
        wfp.reopen()?;
        Ok(wfp)
    }
}

impl Engine for Wfp {
    fn change(&mut self, remove: &[u64], add: &[&FilterSpec]) -> Result<Vec<u64>> {
        match &self.session {
            Some(session) => session.change(remove, add),
            None => Err(Error::new("The filtering platform is not open", 6)),
        }
    }

    fn reopen(&mut self) -> Result<()> {
        // Close the old session first: it owns the provider we add again.
        self.session = None;
        let mut session = Session::dynamic()?;
        session.register()?;
        let on_blocked = self.on_blocked.clone();
        session.on_blocked(move |b| on_blocked(b))?;
        self.session = Some(session);
        Ok(())
    }

    fn count(&self) -> Result<usize> {
        match &self.session {
            Some(session) => session.ours().map(|f| f.len()),
            None => Err(Error::new("The filtering platform is not open", 6)),
        }
    }
}

/// Applies plans by changing only what differs.
pub struct Enforcer {
    engine: Box<dyn Engine>,
    installed: HashMap<FilterSpec, u64>,
    by_id: HashMap<u64, FilterSpec>,
}

impl Enforcer {
    pub fn new(engine: Box<dyn Engine>) -> Self {
        Enforcer { engine, installed: HashMap::new(), by_id: HashMap::new() }
    }

    /// Makes Windows match the plan in one transaction. If the filtering
    /// platform lost our session, opens a new one and applies everything.
    pub fn apply(&mut self, plan: &Plan) -> Result<()> {
        if self.try_apply(plan).is_ok() {
            return Ok(());
        }
        self.installed.clear();
        self.by_id.clear();
        self.engine.reopen()?;
        self.try_apply(plan)
    }

    fn try_apply(&mut self, plan: &Plan) -> Result<()> {
        let wanted: HashSet<&FilterSpec> = plan.filters.iter().collect();
        let remove: Vec<u64> =
            self.installed.iter().filter(|(spec, _)| !wanted.contains(spec)).map(|(_, id)| *id).collect();
        let add: Vec<&FilterSpec> = wanted.into_iter().filter(|spec| !self.installed.contains_key(spec)).collect();
        if remove.is_empty() && add.is_empty() {
            return Ok(());
        }
        let ids = self.engine.change(&remove, &add)?;
        for id in remove {
            if let Some(spec) = self.by_id.remove(&id) {
                self.installed.remove(&spec);
            }
        }
        for (spec, id) in add.into_iter().zip(ids) {
            self.installed.insert(spec.clone(), id);
            self.by_id.insert(id, spec.clone());
        }
        Ok(())
    }

    /// False if somebody else removed our filters.
    pub fn is_intact(&self) -> Result<bool> {
        Ok(self.engine.count()? == self.installed.len())
    }

    /// Takes note that the filters are gone, so the next plan adds them all.
    pub fn forget(&mut self) {
        self.installed.clear();
        self.by_id.clear();
    }

    /// The filter behind a blocked attempt. None if it is not ours.
    pub fn filter(&self, id: u64) -> Option<&FilterSpec> {
        self.by_id.get(&id)
    }

    pub fn len(&self) -> usize {
        self.installed.len()
    }

    pub fn is_empty(&self) -> bool {
        self.installed.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sluice_core::plan::Why;
    use sluice_core::Direction;
    use std::sync::Mutex;

    #[derive(Default)]
    struct State {
        next: u64,
        filters: HashMap<u64, FilterSpec>,
        fail: u32,
        changes: usize,
        reopened: usize,
    }

    #[derive(Clone, Default)]
    struct Fake(Arc<Mutex<State>>);

    impl Engine for Fake {
        fn change(&mut self, remove: &[u64], add: &[&FilterSpec]) -> Result<Vec<u64>> {
            let mut s = self.0.lock().unwrap();
            if s.fail > 0 {
                s.fail -= 1;
                return Err(Error::new("test", 1));
            }
            s.changes += 1;
            for id in remove {
                assert!(s.filters.remove(id).is_some());
            }
            Ok(add
                .iter()
                .map(|f| {
                    s.next += 1;
                    let id = s.next;
                    s.filters.insert(id, (*f).clone());
                    id
                })
                .collect())
        }
        fn reopen(&mut self) -> Result<()> {
            let mut s = self.0.lock().unwrap();
            s.filters.clear();
            s.reopened += 1;
            Ok(())
        }
        fn count(&self) -> Result<usize> {
            Ok(self.0.lock().unwrap().filters.len())
        }
    }

    fn plan(apps: &[&str]) -> Plan {
        let filters = apps
            .iter()
            .map(|a| FilterSpec {
                direction: Direction::Out,
                v6: false,
                app: Some(a.to_string()),
                protocols: vec![],
                remotes: vec![],
                remote_port: None,
                local_port: None,
                loopback: false,
                permit: false,
                ask: false,
                weight: 1,
                why: Why::Mode,
            })
            .collect();
        Plan { filters }
    }

    fn apps(fake: &Fake) -> Vec<String> {
        let mut v: Vec<_> = fake.0.lock().unwrap().filters.values().map(|f| f.app.clone().unwrap()).collect();
        v.sort();
        v
    }

    #[test]
    fn changes_only_what_differs() {
        let fake = Fake::default();
        let mut e = Enforcer::new(Box::new(fake.clone()));
        e.apply(&plan(&["a", "b"])).unwrap();
        e.apply(&plan(&["b", "c"])).unwrap();
        assert_eq!(apps(&fake), ["b", "c"]);
        assert_eq!(fake.0.lock().unwrap().next, 3);
        e.apply(&plan(&["c", "b"])).unwrap();
        assert_eq!(fake.0.lock().unwrap().changes, 2);
        e.apply(&Plan::default()).unwrap();
        assert!(e.is_empty() && apps(&fake).is_empty());
    }

    #[test]
    fn rebuilds_everything_after_a_lost_session() {
        let fake = Fake::default();
        let mut e = Enforcer::new(Box::new(fake.clone()));
        e.apply(&plan(&["a", "b"])).unwrap();
        fake.0.lock().unwrap().fail = 1;
        e.apply(&plan(&["b", "c"])).unwrap();
        assert_eq!(apps(&fake), ["b", "c"]);
        assert_eq!(fake.0.lock().unwrap().reopened, 1);
        let id = *fake.0.lock().unwrap().filters.keys().next().unwrap();
        assert!(e.filter(id).is_some());
    }

    #[test]
    fn a_failed_change_leaves_no_half_state() {
        let fake = Fake::default();
        let mut e = Enforcer::new(Box::new(fake.clone()));
        e.apply(&plan(&["a"])).unwrap();
        fake.0.lock().unwrap().fail = 2;
        assert!(e.apply(&plan(&["b"])).is_err());
        assert!(e.is_empty() && apps(&fake).is_empty());
        e.apply(&plan(&["b"])).unwrap();
        assert_eq!(apps(&fake), ["b"]);
    }
}
