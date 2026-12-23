//! Explicit style choices are ordered independently of sort and column saves.
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub struct Target {
    pub volume: String,
    pub path: String,
}

impl Target {
    pub fn new(volume: String, relative: &str) -> Option<Self> {
        if volume.is_empty() { return None }
        let mut path = String::new();
        for part in relative.split(['/', '\\']) {
            match part {
                "" | "." => continue,
                ".." => return None,
                _ => {
                    path.push_str(&part.to_lowercase());
                    path.push('\\');
                }
            }
        }
        Some(Self { volume: volume.to_lowercase(), path })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub enum Scope { Folder, Tree, Drive, All }

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Rule {
    pub scope: Scope,
    pub target: Target,
    pub view: u8,
    #[serde(default)]
    stamp: u64,
}

impl Rule {
    pub fn matches(&self, here: &Target) -> bool {
        match self.scope {
            Scope::All => true,
            Scope::Drive => self.target.volume == here.volume,
            Scope::Tree => self.target.volume == here.volume && here.path.starts_with(&self.target.path),
            Scope::Folder => self.target == *here,
        }
    }
}

/// A pending choice belongs to one navigation. Its worker keeps a clone even if
/// the tab has already moved on when the volume becomes known.
#[derive(Clone, Default)]
pub struct Pending(std::rc::Rc<std::cell::Cell<Option<(u8, u64)>>>);

impl Pending {
    pub fn choose(&self, view: u8) {
        self.0.set(Some((view, order())));
    }

    pub fn finish(&self, target: &Target) -> Option<Edit> {
        let (view, stamp) = self.0.take()?;
        Some(Edit::Set(Rule { scope: Scope::Folder, target: target.clone(), view, stamp }))
    }

    pub fn current(&self, other: &Self) -> bool {
        std::rc::Rc::ptr_eq(&self.0, &other.0)
    }
}

// Timestamp the input, not the completion of a volume lookup. Break clock ties
// locally so two shortcuts in the same clock tick still have a definite order.
fn order() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static LAST: AtomicU64 = AtomicU64::new(0);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos() as u64;
    let previous = LAST.fetch_max(now, Ordering::Relaxed);
    if previous < now { now } else { LAST.fetch_add(1, Ordering::Relaxed) + 1 }
}

#[derive(Clone)]
pub enum Edit { Set(Rule), Remove(Rule) }

impl Edit {
    pub fn set(here: &Target, scope: Scope, view: u8) -> Self {
        let mut target = here.clone();
        if matches!(scope, Scope::Drive | Scope::All) { target.path.clear(); }
        if scope == Scope::All { target.volume.clear(); }
        Self::Set(Rule { scope, target, view, stamp: order() })
    }
}

#[derive(Default, Clone, Debug, Serialize, Deserialize)]
pub struct Rules(Vec<Rule>);

impl Rules {
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        let rules: Self = serde_json::from_slice(bytes).ok()?;
        if rules.0.len() > 4000 || !rules.0.is_sorted_by_key(|r| r.stamp) { return None }
        let mut seen = std::collections::HashSet::new();
        for rule in &rules.0 {
            let target = &rule.target;
            if rule.view > 5 || !seen.insert((rule.scope, target)) { return None }
            match rule.scope {
                Scope::All if target.path.is_empty() && target.volume.is_empty() => (),
                Scope::Drive if target.path.is_empty() && !target.volume.is_empty() => (),
                Scope::Folder | Scope::Tree if Target::new(target.volume.clone(), &target.path)? == *target => (),
                _ => return None,
            }
        }
        Some(rules)
    }

    pub fn matching<'a>(&'a self, here: &'a Target) -> impl Iterator<Item = &'a Rule> {
        self.0.iter().rev().filter(move |r| r.matches(here))
    }

    pub fn edit(&mut self, edit: &Edit) {
        let incoming = match edit {
            Edit::Remove(rule) => {
                self.0.retain(|r| r != rule);
                return;
            }
            Edit::Set(rule) => rule,
        };
        if let Some(i) = self.0.iter().position(|r| r.scope == incoming.scope && r.target == incoming.target) {
            if self.0[i].stamp > incoming.stamp { return }
            self.0.remove(i);
        }
        if self.0.len() >= 4000 {
            let oldest = self.0.iter().position(|r| r.scope == Scope::Folder).unwrap_or(0);
            self.0.remove(oldest);
        }
        let index = self.0.partition_point(|r| r.stamp <= incoming.stamp);
        self.0.insert(index, incoming.clone());
    }

    #[cfg(test)]
    fn apply(&mut self, here: &Target, scope: Scope, view: u8) {
        self.edit(&Edit::set(here, scope, view));
    }

}

#[cfg(test)]
mod tests {
    use super::*;
    use Scope::*;

    fn at(volume: &str, path: &str) -> Target {
        Target::new(volume.into(), path).unwrap()
    }

    #[test]
    fn a_full_store_keeps_the_new_local_choice_and_checks_order_on_load() {
        let mut rules = Rules((0..4000).map(|n| Rule {
            scope: Drive, target: at(&n.to_string(), ""), view: 2, stamp: n,
        }).collect());
        let here = at("5", "one");
        rules.apply(&here, Folder, 1);
        assert_eq!(rules.0.len(), 4000);
        assert_eq!(rules.matching(&here).next().unwrap().view, 1);
        rules.0.swap(1, 2);
        assert!(Rules::decode(&serde_json::to_vec(&rules).unwrap()).is_none());
    }

    #[test]
    fn shortcut_survives_navigation_and_late_results_keep_input_order() {
        let a = at("D", "one");
        let b = at("D", "two");
        let first = Pending::default();
        let worker = first.clone();
        first.choose(5);
        let second = Pending::default();
        assert!(!worker.current(&second));
        assert!(second.finish(&b).is_none());
        let mut rules = Rules::default();
        rules.apply(&a, All, 1);
        let delayed = worker.finish(&a).unwrap();
        rules.edit(&delayed);
        assert_eq!(rules.matching(&a).next().unwrap().view, 1);
        let global = rules.matching(&a).next().unwrap().clone();
        rules.edit(&Edit::Remove(global));
        assert_eq!(rules.matching(&a).next().unwrap().view, 5);
        assert!(rules.matching(&b).next().is_none());
        rules.apply(&a, Folder, 3);
        rules.edit(&delayed);
        assert_eq!(rules.matching(&a).next().unwrap().view, 3);
    }

    #[test]
    fn every_style_and_scope_survives_restart() {
        for view in 0..=5 {
            for scope in [Folder, Tree, Drive, All] {
                let mut rules = Rules::default();
                let here = at("D", "Media");
                for _ in 0..2 { rules.apply(&here, scope, view); }
                let rules = Rules::decode(&serde_json::to_vec(&rules).unwrap()).unwrap();
                assert_eq!(rules.0.len(), 1);
                for (place, applies) in [
                    (at("d", r"MEDIA\.\\"), true),
                    (at("d", "media/future"), scope != Folder),
                    (at("d", "media2"), matches!(scope, Drive | All)),
                    (at("other", "media"), scope == All),
                ] {
                    assert_eq!(rules.matching(&place).next().map(|r| r.view), applies.then_some(view));
                }
            }
        }
    }

    #[test]
    fn later_choices_win_and_removal_reveals_previous_rules() {
        let mut rules = Rules::default();
        let one = at("D", "media/one");
        let parent = at("D", "media");
        let child = at("D", "media/new");
        let current = |r: &Rules, p: &Target| r.matching(p).next().map(|r| r.view);
        assert_eq!(current(&rules, &one), None);
        rules.apply(&one, All, 1);
        rules.apply(&one, Drive, 4);
        rules.apply(&parent, Tree, 3);
        rules.apply(&one, Folder, 0);
        assert_eq!(current(&rules, &one), Some(0));
        assert_eq!(current(&rules, &child), Some(3));
        assert_eq!(current(&rules, &at("D", "elsewhere")), Some(4));
        assert_eq!(current(&rules, &at("C", "media")), Some(1));
        rules.apply(&one, All, 1);
        assert_eq!(current(&rules, &one), Some(1));
        let global = rules.matching(&one).next().unwrap().clone();
        rules.edit(&Edit::Remove(global));
        assert_eq!(current(&rules, &one), Some(0));
        let tree = rules.matching(&one).find(|r| r.scope == Tree).unwrap().clone();
        rules.edit(&Edit::Remove(tree));
        assert_eq!(current(&rules, &child), Some(4));
    }

    #[test]
    fn volume_boundaries_and_invalid_inputs() {
        assert!(Target::new(String::new(), "x").is_none());
        assert!(Target::new("D".into(), "x/../y").is_none());
        assert!(Rules::decode(b"broken").is_none());
        assert!(Rules::decode(br#"[{"scope":"All","target":{"volume":"","path":""},"view":6}]"#).is_none());
        let mut rules = Rules::default();
        rules.apply(&at(r"\\nas\photos", ""), Tree, 5);
        assert!(rules.matching(&at(r"\\nas\photos2", "")).next().is_none());
        rules.apply(&at("old-guid", ""), Drive, 2);
        assert!(rules.matching(&at("new-guid", "a/".repeat(10000).as_str())).next().is_none());
    }
}
