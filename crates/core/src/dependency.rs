use crate::expression::{Context, compile_shared};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::OnceLock;
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DependencyPlan {
    pub dependencies: HashMap<String, Vec<String>>,
    /// Who uses each name, derived from `dependencies` on first use.
    #[serde(skip)]
    defined: HashMap<String, String>,
    #[serde(skip)]
    reverse: OnceLock<HashMap<String, Vec<String>>>,
}
impl DependencyPlan {
    pub fn new(dependencies: HashMap<String, Vec<String>>) -> Self {
        Self {
            dependencies,
            defined: HashMap::new(),
            reverse: OnceLock::new(),
        }
    }
    pub fn build(sources: &HashMap<String, String>, context: &Context) -> Result<Self, String> {
        if sources.len() > 1000 {
            return Err("Dependency plan exceeds 1000 expressions".into());
        }
        let mut dependencies = HashMap::new();
        let mut defined = HashMap::new();
        for (id, source) in sources {
            if let Some((lhs, _)) = crate::document::assignment(source) {
                let name = lhs.split_once('(').map_or(lhs, |(n, _)| n).trim();
                if !name.is_empty() && name != id {
                    defined.insert(id.clone(), name.to_string());
                }
            }
            // One uncompilable row must not sink the whole plan: fall back to
            // every word in its text, which only over-approximates its uses.
            let mut names: Vec<String> = match compile_shared(source) {
                Ok(ast) => {
                    let mut names: Vec<_> = crate::document::transitive_dependencies(&ast, context)
                        .into_iter()
                        .collect();
                    names.extend(
                        ast.function_calls()
                            .into_iter()
                            .filter(|f| context.functions.contains_key(f)),
                    );
                    names
                }
                Err(_) => {
                    let mut names = Vec::new();
                    crate::scene::words(source, |w| names.push(w.to_string()));
                    names
                }
            };
            names.sort();
            names.dedup();
            dependencies.insert(id.clone(), names);
        }
        let mut plan = Self::new(dependencies);
        plan.defined = defined;
        Ok(plan)
    }
    pub fn affected(&self, changed: &[String]) -> Vec<String> {
        let reverse = self.reverse.get_or_init(|| {
            let mut reverse: HashMap<String, Vec<String>> = HashMap::new();
            for (id, deps) in &self.dependencies {
                for dep in deps {
                    reverse.entry(dep.clone()).or_default().push(id.clone());
                }
            }
            reverse
        });
        let mut queue: VecDeque<&str> = VecDeque::new();
        for id in changed {
            queue.push_back(id);
            // An edited row changes the name it defines.
            if let Some(name) = self.defined.get(id) {
                queue.push_back(name);
            }
        }
        let mut visited = HashSet::new();
        let mut affected = HashSet::new();
        while let Some(name) = queue.pop_front() {
            if !visited.insert(name) {
                continue;
            }
            if self.dependencies.contains_key(name) {
                affected.insert(name.to_string());
                if let Some(defined) = self.defined.get(name) {
                    queue.push_back(defined);
                }
            }
            if let Some(users) = reverse.get(name) {
                for user in users {
                    affected.insert(user.clone());
                    queue.push_back(user);
                    if let Some(name) = self.defined.get(user) {
                        queue.push_back(name);
                    }
                }
            }
        }
        let mut result: Vec<_> = affected.into_iter().collect();
        result.sort();
        result
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn transitive_changes_exclude_unrelated_graphs() {
        let sources = HashMap::from([
            ("b".into(), "a+1".into()),
            ("curve".into(), "b*x".into()),
            ("other".into(), "sin(x)".into()),
        ]);
        let plan = DependencyPlan::build(&sources, &Default::default()).unwrap();
        assert_eq!(plan.affected(&["a".into()]), vec!["b", "curve"]);
        assert_eq!(plan.affected(&["other".into()]), vec!["other"]);
        let plan = DependencyPlan::new(HashMap::from([
            ("a".into(), vec!["b".into()]),
            ("b".into(), vec!["a".into()]),
        ]));
        assert_eq!(plan.affected(&["a".into()]), vec!["a", "b"]);
    }
    #[test]
    fn rows_keyed_by_id_propagate_through_defined_names() {
        let sources = HashMap::from([
            ("r1".into(), "b=a+1".into()),
            ("r2".into(), "y=b*x".into()),
        ]);
        let plan = DependencyPlan::build(&sources, &Default::default()).unwrap();
        assert_eq!(plan.affected(&["a".into()]), vec!["r1", "r2"]);
    }
    #[test]
    fn edited_row_id_propagates_through_its_defined_name() {
        let sources = HashMap::from([
            ("r1".into(), "b=a+1".into()),
            ("r2".into(), "y=b*x".into()),
            ("r3".into(), "f(t)=b+t".into()),
            ("r4".into(), "z=f(2)".into()),
        ]);
        let plan = DependencyPlan::build(&sources, &Default::default()).unwrap();
        assert_eq!(plan.affected(&["r1".into()]), vec!["r1", "r2", "r3", "r4"]);
        assert_eq!(plan.affected(&["a".into()]), vec!["r1", "r2", "r3", "r4"]);
    }
    #[test]
    fn uncompilable_rows_do_not_fail_the_plan() {
        for bad in ["y~m x+b", "", "a=1 for 0<x<1"] {
            let sources = HashMap::from([
                ("r1".into(), bad.to_string()),
                ("r2".into(), "a=1".into()),
                ("r3".into(), "b=a+1".into()),
            ]);
            let plan = DependencyPlan::build(&sources, &Default::default()).unwrap();
            // The fallback over-approximates (r1 may mention `b`), never drops.
            let affected = plan.affected(&["a".into()]);
            assert!(affected.contains(&"r2".into()) && affected.contains(&"r3".into()), "{bad}");
        }
    }
}
