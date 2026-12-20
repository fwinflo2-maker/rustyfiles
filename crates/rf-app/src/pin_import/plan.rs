use std::{collections::HashMap, path::{Path, PathBuf}};

type Identity = (u32, u64);

#[derive(Clone, PartialEq)]
pub struct Row {
    pub path: PathBuf,
    id: Option<Identity>,
    pub duplicate: bool,
    pub existing: Option<usize>,
    pub selected: bool,
}

impl Row {
    pub fn eligible(&self) -> bool { self.id.is_some() && !self.duplicate }
}

#[derive(Clone, Default, PartialEq)]
pub struct Preview {
    pub current: Vec<PathBuf>,
    pub rows: Vec<Row>,
}

#[derive(Default)]
pub struct Plan {
    pub paths: Vec<PathBuf>,
    pub removed: Vec<PathBuf>,
    pub added: usize,
    pub skipped: usize,
    pub failed: usize,
    pub enabled: bool,
}

impl Preview {
    pub fn inspect(current: Vec<PathBuf>, source: Vec<PathBuf>, identity: impl Fn(&Path) -> Option<Identity>) -> Self {
        let mut old = HashMap::new();
        for (i, path) in current.iter().enumerate() {
            if let Some(id) = identity(path) { old.entry(id).or_insert(i); }
        }
        let mut seen = std::collections::HashSet::new();
        let rows = source.into_iter().map(|path| {
            let id = identity(&path);
            let duplicate = id.is_some_and(|key| !seen.insert(key));
            let existing = id.and_then(|key| old.get(&key).copied());
            Row { path, id, existing, duplicate, selected: id.is_some() && !duplicate }
        }).collect();
        Self { current, rows }
    }

    pub fn plan(&self, replace: bool, preserve: bool) -> Plan {
        let mut plan = Plan::default();
        let mut keep = vec![!replace; self.current.len()];
        let mut incoming = Vec::new();
        for row in &self.rows {
            if row.id.is_none() {
                plan.failed += 1;
            } else if !row.selected || row.duplicate || (!replace && row.existing.is_some()) {
                plan.skipped += 1;
            } else if let Some(i) = row.existing {
                keep[i] = true;
                incoming.push(self.current[i].clone());
            } else {
                plan.added += 1;
                incoming.push(row.path.clone());
            }
        }
        if !preserve { incoming.sort_by(|a,b| a.as_os_str().cmp(b.as_os_str())); }
        if replace {
            plan.removed = self.current.iter().zip(keep).filter(|(_,keep)| !keep).map(|(p,_)| p.clone()).collect();
        } else {
            plan.paths.clone_from(&self.current);
        }
        plan.paths.extend(incoming);
        plan.enabled = (!replace || plan.failed == 0) && !plan.paths.is_empty() && plan.paths != self.current;
        plan
    }
}

#[cfg(test)]
mod tests {
    use super::Preview;
    use std::path::{Path, PathBuf};

    fn paths(names: &str) -> Vec<PathBuf> { names.split_whitespace().map(PathBuf::from).collect() }
    fn id(p: &Path) -> Option<(u32,u64)> {
        let s = p.to_str()?;
        (s != "offline").then(|| (1, s.as_bytes()[0].to_ascii_uppercase() as u64))
    }

    #[test]
    fn modes_keep_selection_and_repeat_is_a_noop() {
        let mut v = Preview::inspect(paths("A B C"), paths("b D D E"), id);
        assert_eq!(v.plan(false,true).paths, paths("A B C D E"));
        let r = v.plan(true,true);
        assert_eq!(r.paths, paths("B D E"));
        assert_eq!(r.removed, paths("A C"));
        let again = Preview::inspect(r.paths, paths("b D D E"), id);
        assert!(!again.plan(true,true).enabled);
        assert!(!again.plan(false,true).enabled);
        for row in &mut v.rows[1..] { row.selected = false; }
        assert!(!v.plan(false,false).enabled);
        assert_eq!(v.plan(true,true).paths, paths("B"));
        v.rows[0].selected = false;
        assert!(!v.plan(true,true).enabled);
    }

    #[test]
    fn partial_reads_only_allow_append_and_sort_only_additions() {
        let v = Preview::inspect(paths("Z offline A"), paths("E offline D"), id);
        assert_eq!(v.plan(false,false).paths, paths("Z offline A D E"));
        assert_eq!(v.plan(false,true).paths, paths("Z offline A E D"));
        assert!(!v.plan(true,true).enabled);
        let empty = Preview::inspect(vec![], paths("E D"), id);
        assert_eq!(empty.plan(true,false).paths, paths("D E"));
    }
}
