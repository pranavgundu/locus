use crate::expression::{Context, compile_shared};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::OnceLock;
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DependencyPlan {
    pub dependencies: HashMap<String, Vec<String>>,
    /// Who uses each name, derived from `dependencies` on first use.
    #[serde(skip)]
    reverse: OnceLock<HashMap<String, Vec<String>>>,
}
impl DependencyPlan {
    pub fn new(dependencies: HashMap<String, Vec<String>>) -> Self {
        Self {
            dependencies,
            reverse: OnceLock::new(),
        }
    }
    pub fn build(sources: &HashMap<String, String>, context: &Context) -> Result<Self, String> {
        if sources.len() > 1000 {
            return Err("Dependency plan exceeds 1000 expressions".into());
        }
        let mut dependencies = HashMap::new();
        for (id, source) in sources {
            let ast = compile_shared(source)?;
            let mut names: Vec<_> = crate::document::transitive_dependencies(&ast, context)
                .into_iter()
                .collect();
            names.extend(
                ast.function_calls()
                    .into_iter()
                    .filter(|f| context.functions.contains_key(f)),
            );
            names.sort();
            names.dedup();
            dependencies.insert(id.clone(), names);
        }
        Ok(Self::new(dependencies))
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
        let mut queue: VecDeque<_> = changed.iter().map(String::as_str).collect();
        let mut visited = HashSet::new();
        let mut affected = HashSet::new();
        while let Some(name) = queue.pop_front() {
            if !visited.insert(name) {
                continue;
            }
            if self.dependencies.contains_key(name) {
                affected.insert(name.to_string());
            }
            if let Some(users) = reverse.get(name) {
                for user in users {
                    affected.insert(user.clone());
                    queue.push_back(user);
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
}
