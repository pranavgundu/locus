use super::Value;
use serde::Deserialize;
use serde::Serialize;
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FunctionDef {
    pub parameters: Vec<String>,
    pub body: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AngleMode {
    #[default]
    Radians,
    Degrees,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RandomMode {
    #[default]
    Desmos,
    LegacyStream,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Context {
    pub variables: Variables,
    pub functions: SharedMap<FunctionDef>,
    #[serde(default)]
    pub function_ids: SharedMap<String>,
    #[serde(default)]
    pub definitions: SharedMap<String>,
    #[serde(default)]
    pub angle_mode: AngleMode,
    #[serde(default)]
    pub complex_mode: bool,
    #[serde(default)]
    pub random_seed: u64,
    #[serde(default)]
    pub expression_id: String,
    #[serde(default)]
    pub random_mode: RandomMode,
    /// The calculator is drawing in 3D, where `rho`, `phi` and a free `r` are
    /// coordinates (spherical and cylindrical), as in the Desmos 3D calculator.
    #[serde(default)]
    pub three_d: bool,
    /// Results of function calls kept between evaluations of this context and its
    /// clones (see `share_call_results`); none unless asked for.
    #[serde(skip)]
    #[doc(hidden)]
    pub call_results: CallResults,
}

impl Context {
    /// Lets evaluations of this context, and of its clones, reuse the results of
    /// function calls whose inputs have not changed since an earlier one. A graph's
    /// samples are such evaluations: only the plot variable differs between them, so
    /// `N(x, w)` evaluated at each `x` builds the matrices it makes from the weights
    /// `w` once rather than once per point. Results are found by what decides them
    /// (`functions::call_key`), so reusing one never changes what is computed.
    pub fn share_call_results(&mut self) {
        self.call_results = CallResults(Some(Arc::new(std::sync::Mutex::new(Default::default()))));
    }
}

/// The function call results a context's evaluations share; see
/// `Context::share_call_results`.
#[derive(Clone, Default)]
pub struct CallResults(Option<Arc<std::sync::Mutex<super::evaluation::SharedMemo>>>);

impl CallResults {
    /// The shared results for one evaluation. None while another evaluation holds
    /// them, as one nested inside it does (a sum or an integral evaluates its body
    /// with a clone of this context): that one then starts afresh.
    pub(super) fn lock(&self) -> Option<std::sync::MutexGuard<'_, super::evaluation::SharedMemo>> {
        self.0.as_ref()?.try_lock().ok()
    }
}

impl std::fmt::Debug for CallResults {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.0.is_some() { "CallResults(shared)" } else { "CallResults(none)" })
    }
}

/// A context's variable bindings: a shared table plus a small overlay of the
/// names bound or hidden since. Values are shared (`Arc`), and so is the table, so
/// cloning a context (which the interpreter does for every user-function call, sum
/// and comprehension, and the sampler for every graph) copies the overlay only:
/// binding one loop variable or parameter per iteration costs one entry, not a copy
/// of every name in the document. An overlay that outgrows `OVERLAY_LIMIT` is folded
/// into the table, which is then copied once if another context still shares it.
#[derive(Clone, Default)]
pub struct Variables {
    table: Arc<HashMap<String, Arc<Value>>>,
    /// `Some` rebinds a name; `None` hides a name of `table`. A `None` is only kept
    /// for a name `table` holds, so `len` can count without a scan of the table.
    overlay: HashMap<String, Option<Arc<Value>>>,
}

/// The overlay is folded into the table past this many entries, or a quarter of the
/// table, whichever is larger: a clone copies the overlay, so it is kept well below
/// the cost of copying the table it stands in for.
const OVERLAY_LIMIT: usize = 32;

impl Variables {
    pub fn new() -> Self {
        Self::default()
    }
    fn lookup(&self, name: &str) -> Option<&Arc<Value>> {
        if !self.overlay.is_empty()
            && let Some(entry) = self.overlay.get(name)
        {
            return entry.as_ref();
        }
        self.table.get(name)
    }
    pub fn get(&self, name: &str) -> Option<&Value> {
        self.lookup(name).map(|value| &**value)
    }
    /// Mutable access copies the value first if another context shares it.
    pub fn get_mut(&mut self, name: &str) -> Option<&mut Value> {
        if self.overlay.contains_key(name) {
            return self.overlay.get_mut(name)?.as_mut().map(Arc::make_mut);
        }
        if self.overlay.is_empty() && Arc::get_mut(&mut self.table).is_some() {
            let table = Arc::get_mut(&mut self.table).expect("table is unshared");
            return table.get_mut(name).map(Arc::make_mut);
        }
        let current = self.lookup(name)?.clone();
        self.overlay.insert(name.to_string(), Some(current));
        self.overlay.get_mut(name)?.as_mut().map(Arc::make_mut)
    }
    pub fn contains_key(&self, name: &str) -> bool {
        self.lookup(name).is_some()
    }
    fn fold(&mut self) {
        let table = Arc::make_mut(&mut self.table);
        for (name, entry) in self.overlay.drain() {
            match entry {
                Some(value) => {
                    table.insert(name, value);
                }
                None => {
                    table.remove(&name);
                }
            }
        }
    }
    /// Binds `name` to an already shared value without returning the old one.
    pub fn bind_shared(&mut self, name: String, value: Arc<Value>) {
        if self.overlay.is_empty()
            && let Some(table) = Arc::get_mut(&mut self.table)
        {
            table.insert(name, value);
            return;
        }
        self.overlay.insert(name, Some(value));
        if self.overlay.len() > OVERLAY_LIMIT.max(self.table.len() / 4) {
            self.fold();
        }
    }
    /// Binds `name` to `value`; `insert` without the copy of the value it replaces.
    pub fn bind(&mut self, name: String, value: Value) {
        self.bind_shared(name, Arc::new(value));
    }
    pub fn insert(&mut self, name: String, value: Value) -> Option<Value> {
        let previous = self.lookup(&name).cloned();
        self.bind(name, value);
        previous.map(Arc::unwrap_or_clone)
    }
    pub fn remove(&mut self, name: &str) -> Option<Value> {
        let previous = self.lookup(name)?.clone();
        if self.overlay.is_empty()
            && let Some(table) = Arc::get_mut(&mut self.table)
        {
            table.remove(name);
        } else if self.table.contains_key(name) {
            self.overlay.insert(name.to_string(), None);
        } else {
            self.overlay.remove(name);
        }
        Some(Arc::unwrap_or_clone(previous))
    }
    /// Removes `name` without returning the value it held.
    pub fn unbind(&mut self, name: &str) {
        if self.lookup(name).is_none() {
            return;
        }
        if self.overlay.is_empty()
            && let Some(table) = Arc::get_mut(&mut self.table)
        {
            table.remove(name);
        } else if self.table.contains_key(name) {
            self.overlay.insert(name.to_string(), None);
        } else {
            self.overlay.remove(name);
        }
    }
    pub fn len(&self) -> usize {
        let mut count = self.table.len();
        for (name, entry) in &self.overlay {
            match (entry, self.table.contains_key(name)) {
                (Some(_), false) => count += 1,
                (None, true) => count -= 1,
                _ => {}
            }
        }
        count
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    fn entries(&self) -> impl Iterator<Item = (&String, &Arc<Value>)> {
        let overlay = &self.overlay;
        self.table
            .iter()
            .filter(move |(name, _)| overlay.is_empty() || !overlay.contains_key(*name))
            .chain(overlay.iter().filter_map(|(name, entry)| Some((name, entry.as_ref()?))))
    }
    pub fn keys(&self) -> impl Iterator<Item = &String> {
        self.entries().map(|(name, _)| name)
    }
    pub fn values(&self) -> impl Iterator<Item = &Value> {
        self.entries().map(|(_, value)| &**value)
    }
    pub fn iter(&self) -> impl Iterator<Item = (&String, &Value)> {
        self.entries().map(|(name, value)| (name, &**value))
    }
    pub fn entry(&mut self, name: String) -> VariableEntry<'_> {
        VariableEntry { variables: self, name }
    }
    /// The shared value itself, whose identity tells two bindings of one value apart
    /// from two equal values without comparing them.
    pub(crate) fn get_shared(&self, name: &str) -> Option<&Arc<Value>> {
        self.lookup(name)
    }
}

impl PartialEq for Variables {
    fn eq(&self, other: &Self) -> bool {
        self.len() == other.len()
            && self.iter().all(|(name, value)| other.get(name) == Some(value))
    }
}

pub struct VariableEntry<'a> {
    variables: &'a mut Variables,
    name: String,
}

impl<'a> VariableEntry<'a> {
    pub fn or_insert(self, value: Value) -> &'a mut Value {
        if !self.variables.contains_key(&self.name) {
            self.variables.bind(self.name.clone(), value);
        }
        self.variables
            .get_mut(&self.name)
            .expect("entry was just bound")
    }
}

impl std::fmt::Debug for Variables {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_map().entries(self.iter()).finish()
    }
}

impl std::ops::Index<&str> for Variables {
    type Output = Value;
    fn index(&self, name: &str) -> &Value {
        self.get(name).expect("no variable with this name")
    }
}

impl From<HashMap<String, Value>> for Variables {
    fn from(values: HashMap<String, Value>) -> Self {
        values.into_iter().collect()
    }
}

impl<const N: usize> From<[(String, Value); N]> for Variables {
    fn from(values: [(String, Value); N]) -> Self {
        values.into_iter().collect()
    }
}

impl FromIterator<(String, Value)> for Variables {
    fn from_iter<I: IntoIterator<Item = (String, Value)>>(values: I) -> Self {
        Self {
            table: Arc::new(
                values
                    .into_iter()
                    .map(|(name, value)| (name, Arc::new(value)))
                    .collect(),
            ),
            overlay: HashMap::new(),
        }
    }
}

impl Extend<(String, Value)> for Variables {
    fn extend<I: IntoIterator<Item = (String, Value)>>(&mut self, values: I) {
        for (name, value) in values {
            self.bind(name, value);
        }
    }
}

impl IntoIterator for Variables {
    type Item = (String, Value);
    type IntoIter = std::vec::IntoIter<(String, Value)>;
    fn into_iter(mut self) -> Self::IntoIter {
        self.fold();
        let table = Arc::try_unwrap(self.table).unwrap_or_else(|shared| (*shared).clone());
        table
            .into_iter()
            .map(|(name, value)| (name, Arc::unwrap_or_clone(value)))
            .collect::<Vec<_>>()
            .into_iter()
    }
}

impl Serialize for Variables {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_map(self.iter())
    }
}

impl<'de> Deserialize<'de> for Variables {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        HashMap::<String, Value>::deserialize(deserializer).map(Self::from)
    }
}

/// A name-keyed map shared between context clones until one of them writes to
/// it. Function and definition tables are read on every call but rarely change
/// while evaluating, so a clone is a reference count rather than a deep copy.
#[derive(Clone, PartialEq)]
pub struct SharedMap<V>(std::sync::Arc<HashMap<String, V>>);

impl<V> Default for SharedMap<V> {
    fn default() -> Self {
        Self(std::sync::Arc::new(HashMap::new()))
    }
}

impl<V> SharedMap<V> {
    /// Whether both share one table: a cheap test that neither has changed since.
    pub(crate) fn ptr_eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl<V: Clone> SharedMap<V> {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn get(&self, name: &str) -> Option<&V> {
        self.0.get(name)
    }
    pub fn contains_key(&self, name: &str) -> bool {
        self.0.contains_key(name)
    }
    pub fn insert(&mut self, name: String, value: V) -> Option<V> {
        std::sync::Arc::make_mut(&mut self.0).insert(name, value)
    }
    pub fn remove(&mut self, name: &str) -> Option<V> {
        if !self.0.contains_key(name) {
            return None;
        }
        std::sync::Arc::make_mut(&mut self.0).remove(name)
    }
    pub fn len(&self) -> usize {
        self.0.len()
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub fn keys(&self) -> std::collections::hash_map::Keys<'_, String, V> {
        self.0.keys()
    }
    pub fn values(&self) -> std::collections::hash_map::Values<'_, String, V> {
        self.0.values()
    }
    pub fn iter(&self) -> std::collections::hash_map::Iter<'_, String, V> {
        self.0.iter()
    }
    /// Copies the map first if another context shares it.
    pub fn entry(&mut self, name: String) -> std::collections::hash_map::Entry<'_, String, V> {
        std::sync::Arc::make_mut(&mut self.0).entry(name)
    }
}

impl<V: std::fmt::Debug> std::fmt::Debug for SharedMap<V> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

impl<V> std::ops::Index<&str> for SharedMap<V> {
    type Output = V;
    fn index(&self, name: &str) -> &V {
        &self.0[name]
    }
}

impl<V> std::ops::Index<&String> for SharedMap<V> {
    type Output = V;
    fn index(&self, name: &String) -> &V {
        &self.0[name]
    }
}

impl<'a, V> IntoIterator for &'a SharedMap<V> {
    type Item = (&'a String, &'a V);
    type IntoIter = std::collections::hash_map::Iter<'a, String, V>;
    fn into_iter(self) -> Self::IntoIter {
        self.0.iter()
    }
}

impl<V> From<HashMap<String, V>> for SharedMap<V> {
    fn from(map: HashMap<String, V>) -> Self {
        Self(std::sync::Arc::new(map))
    }
}

impl<V, const N: usize> From<[(String, V); N]> for SharedMap<V> {
    fn from(entries: [(String, V); N]) -> Self {
        Self(std::sync::Arc::new(HashMap::from(entries)))
    }
}

impl<V> FromIterator<(String, V)> for SharedMap<V> {
    fn from_iter<I: IntoIterator<Item = (String, V)>>(entries: I) -> Self {
        Self(std::sync::Arc::new(entries.into_iter().collect()))
    }
}

impl<V: Clone> Extend<(String, V)> for SharedMap<V> {
    fn extend<I: IntoIterator<Item = (String, V)>>(&mut self, entries: I) {
        std::sync::Arc::make_mut(&mut self.0).extend(entries);
    }
}

impl<V: Serialize> Serialize for SharedMap<V> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(serializer)
    }
}

impl<'de, V: Deserialize<'de>> Deserialize<'de> for SharedMap<V> {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        HashMap::<String, V>::deserialize(deserializer).map(Self::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Random sequences of binds, removals and clones, checked against a plain map
    /// that is copied on every clone: the overlay must be invisible.
    #[test]
    fn layered_variables_match_a_plain_map() {
        let mut seed = 0x9E37_79B9_7F4A_7C15u64;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let names: Vec<String> = (0..90).map(|i| format!("v{i}")).collect();
        let mut variables = Variables::from_iter(
            names.iter().take(40).enumerate().map(|(i, n)| (n.clone(), Value::Number(i as f64))),
        );
        let mut model: HashMap<String, Value> =
            variables.iter().map(|(n, v)| (n.clone(), v.clone())).collect();
        let mut stack: Vec<(Variables, HashMap<String, Value>)> = Vec::new();
        for step in 0..4000u64 {
            let name = &names[(next() % names.len() as u64) as usize];
            match next() % 9 {
                0..=2 => {
                    let value = Value::Number(step as f64);
                    variables.bind(name.clone(), value.clone());
                    model.insert(name.clone(), value);
                }
                3 => {
                    assert_eq!(variables.remove(name), model.remove(name));
                }
                4 => {
                    variables.unbind(name);
                    model.remove(name);
                }
                5 => {
                    if let Some(value) = variables.get_mut(name) {
                        *value = Value::Bool(step % 2 == 0);
                        model.insert(name.clone(), Value::Bool(step % 2 == 0));
                    } else {
                        assert!(!model.contains_key(name));
                    }
                }
                6 => stack.push((variables.clone(), model.clone())),
                7 => {
                    if let Some((v, m)) = stack.pop() {
                        variables = v;
                        model = m;
                    }
                }
                _ => {
                    let value = Value::Number(-(step as f64));
                    let inserted = variables.entry(name.clone()).or_insert(value.clone()).clone();
                    let expected = model.entry(name.clone()).or_insert(value).clone();
                    assert_eq!(inserted, expected);
                }
            }
            assert_eq!(variables.len(), model.len());
            for n in &names {
                assert_eq!(variables.get(n), model.get(n), "{n} at step {step}");
                assert_eq!(variables.contains_key(n), model.contains_key(n));
            }
            let mut listed: Vec<_> = variables.iter().map(|(n, v)| (n.clone(), v.clone())).collect();
            let mut expected: Vec<_> = model.iter().map(|(n, v)| (n.clone(), v.clone())).collect();
            listed.sort_by(|a, b| a.0.cmp(&b.0));
            expected.sort_by(|a, b| a.0.cmp(&b.0));
            assert_eq!(listed, expected);
        }
        // Clones saved along the way were never disturbed by later writes.
        for (v, m) in stack {
            assert_eq!(v.len(), m.len());
            assert!(m.iter().all(|(n, value)| v.get(n) == Some(value)));
        }
    }
}
