//! Looks for rules that do nothing or contradict each other.

use crate::names;
use crate::types::*;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case", tag = "kind")]
#[ts(export)]
pub enum Finding {
    /// The program's file is gone.
    Missing { rule: i64 },
    /// `rule` covers the same connections as `of`, with the same action.
    Duplicate { rule: i64, of: i64 },
    /// Same connections, different action. `wins` decides.
    Conflict { rule: i64, wins: i64 },
}

/// True if both rules are about the same connections.
pub fn same_target(a: &Rule, b: &Rule) -> bool {
    let program = |r: &Rule| r.program.as_deref().map(names::key);
    program(a) == program(b)
        && a.remote == b.remote
        && a.port == b.port
        && a.protocol == b.protocol
        && a.schedule == b.schedule
        && a.more_times == b.more_times
        && a.limit == b.limit
        && a.profile == b.profile
}

fn directions_overlap(a: &Rule, b: &Rule) -> bool {
    a.direction.is_none() || b.direction.is_none() || a.direction == b.direction
}

pub fn check(rules: &[Rule], exists: &dyn Fn(&str) -> bool) -> Vec<Finding> {
    let mut found = Vec::new();
    // Temporary rules are meant to sit on top of lasting ones.
    let lasting: Vec<&Rule> = rules.iter().filter(|r| r.enabled && r.lifetime == Lifetime::Always).collect();

    for r in &lasting {
        if r.program.as_deref().is_some_and(|p| !exists(p)) {
            found.push(Finding::Missing { rule: r.id });
        }
    }

    let mut groups: std::collections::HashMap<Option<String>, Vec<&Rule>> = Default::default();
    for r in &lasting {
        groups.entry(r.program.as_deref().map(names::key)).or_default().push(r);
    }
    for group in groups.values() {
        for (i, a) in group.iter().enumerate() {
            for b in &group[i + 1..] {
                if !same_target(a, b) || !directions_overlap(a, b) {
                    continue;
                }
                if a.action != b.action {
                    // Same order as in the plan: block, allow, ask.
                    let rank = |r: &Rule| match r.action {
                        Action::Block => 0,
                        Action::Allow => 1,
                        Action::Ask => 2,
                    };
                    let (wins, loses) = if rank(a) < rank(b) { (a, b) } else { (b, a) };
                    found.push(Finding::Conflict { rule: loses.id, wins: wins.id });
                } else if a.direction.is_none() || a.direction == b.direction {
                    found.push(Finding::Duplicate { rule: b.id, of: a.id });
                } else {
                    found.push(Finding::Duplicate { rule: a.id, of: b.id });
                }
            }
        }
    }
    found.sort_by_key(|f| match f {
        Finding::Missing { rule } | Finding::Duplicate { rule, .. } | Finding::Conflict { rule, .. } => *rule,
    });
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(id: i64, program: &str, direction: Option<Direction>, action: Action) -> Rule {
        Rule { id, ..Rule::for_program(program, direction, action) }
    }

    #[test]
    fn finds_each_kind() {
        let rules = [
            rule(1, "gone", None, Action::Block),
            rule(2, "a", None, Action::Block),
            rule(3, "A", Some(Direction::Out), Action::Block),
            rule(4, "b", None, Action::Allow),
            rule(5, "b", Some(Direction::In), Action::Block),
        ];
        let found = check(&rules, &|p| p != "gone");
        assert_eq!(
            found,
            vec![
                Finding::Missing { rule: 1 },
                Finding::Duplicate { rule: 3, of: 2 },
                Finding::Conflict { rule: 4, wins: 5 },
            ]
        );
    }

    #[test]
    fn different_targets_are_fine() {
        let mut other_port = rule(2, "a", None, Action::Allow);
        other_port.port = "443".parse().ok();
        let mut temporary = rule(3, "a", None, Action::Allow);
        temporary.lifetime = Lifetime::Until(5);
        let rules = [
            rule(1, "a", None, Action::Block),
            other_port,
            temporary,
            rule(4, "c", Some(Direction::In), Action::Allow),
            rule(5, "c", Some(Direction::Out), Action::Block),
        ];
        assert!(check(&rules, &|_| true).is_empty());
    }
}
