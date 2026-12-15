use crate::{
    document::Document,
    expression::{Context, Value},
    graphing::{GraphExpression, Viewport},
    interaction::{Assignment, Slider},
    table::Table,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CalculatorState {
    pub version: u32,
    #[serde(default)]
    pub items: Vec<crate::items::Item>,
    #[serde(default)]
    pub document: Document,
    #[serde(default)]
    pub graphs: Vec<GraphExpression>,
    #[serde(default)]
    pub tables: HashMap<String, Table>,
    #[serde(default)]
    pub table_plots: HashMap<String, crate::table::TablePlotOptions>,
    #[serde(default)]
    pub action_definitions: HashMap<String, crate::action::ActionDefinition>,
    #[serde(default)]
    pub action_step: u64,
    #[serde(default)]
    pub sliders: HashMap<String, Slider>,
    pub viewport: Viewport,
}
impl Default for CalculatorState {
    fn default() -> Self {
        Self {
            version: 1,
            items: vec![],
            document: Document::default(),
            graphs: vec![],
            tables: HashMap::new(),
            table_plots: HashMap::new(),
            action_definitions: HashMap::new(),
            action_step: 0,
            sliders: HashMap::new(),
            viewport: Viewport {
                x_min: -10.,
                x_max: 10.,
                y_min: -10.,
                y_max: 10.,
            },
        }
    }
}
impl CalculatorState {
    pub fn validate(&self) -> Result<(), String> {
        if self.version != 1 {
            return Err("Unsupported calculator state version".into());
        }
        self.viewport.validate()?;
        crate::items::validate(&self.items)?;
        if self.tables.len() > 100
            || self.sliders.len() > 1000
            || self.graphs.len() > 1000
            || self.table_plots.len() > 1000
            || self.action_definitions.len() > 1000
        {
            return Err("Calculator state exceeds collection limits".into());
        }
        let mut ids = std::collections::HashSet::new();
        if self
            .graphs
            .iter()
            .any(|g| g.id.is_empty() || !ids.insert(&g.id))
        {
            return Err("Graph IDs must be unique and nonempty".into());
        }
        for t in self.tables.values() {
            t.validate()?;
        }
        for (name, s) in &self.sliders {
            let mut chars = name.chars();
            if !chars
                .next()
                .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
                || !chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
            {
                return Err("Invalid slider variable".into());
            }
            s.validate()?;
        }
        crate::finite::validate(self)?;

        self.context()?;
        Ok(())
    }
    pub fn context(&self) -> Result<Context, String> {
        crate::items::validate(&self.items)?;
        let mut document = self.document.clone();
        document
            .expressions
            .extend(crate::items::expressions(&self.items));
        for (name, s) in &self.sliders {
            s.validate()?;
            document
                .overrides
                .insert(name.clone(), Value::Number(s.value));
        }
        let mut table_context = document.resolved_context()?;
        for table in self.tables.values() {
            table.bind_columns(&mut table_context)?;
        }
        crate::items::bind_tables(&self.items, &mut table_context)?;
        document.variables.extend(table_context.variables);
        document.resolved_context()
    }

    pub fn plot_definitions(&self) -> Result<Vec<GraphExpression>, String> {
        let context = self.context()?;
        let mut graphs = self.graphs.clone();
        let mut document = self.document.clone();
        document
            .expressions
            .extend(crate::items::expressions(&self.items));
        let visibility = crate::items::visibility(&self.items);
        let mut automatic = document.graph_definitions(&context);
        for graph in &mut automatic {
            graph.visible = visibility.get(&graph.id).copied().unwrap_or(true)
                && !self.document.hidden_graphs.contains(&graph.id);
        }
        let explicit: std::collections::HashSet<_> = graphs.iter().map(|g| g.id.clone()).collect();
        graphs.extend(automatic.into_iter().filter(|g| !explicit.contains(&g.id)));
        let mut tables: Vec<_> = self.tables.iter().collect();
        tables.sort_by(|a, b| a.0.cmp(b.0));
        for (id, table) in tables {
            graphs.extend(table.plot(
                &format!("table:{id}"),
                self.table_plots.get(id).unwrap_or(&Default::default()),
                &context,
            )?);
        }
        graphs.extend(crate::items::table_plots(
            &self.items,
            &context,
            &self.table_plots,
        )?);
        if graphs.len() > 1000 {
            return Err("automatic plots exceed the state graph limit".into());
        }
        let mut ids = std::collections::HashSet::new();
        if graphs.iter().any(|g| !ids.insert(&g.id)) {
            return Err("automatic and explicit graph IDs collide".into());
        }
        Ok(graphs)
    }

    pub fn sample(
        &self,
        options: crate::graphing::SamplingOptions,
    ) -> Result<Vec<crate::graphing::GraphOutput>, String> {
        let graphs = self.plot_definitions()?;
        crate::graphing::sample_graphs_with_context(
            &graphs,
            self.viewport,
            options,
            &self.context()?,
        )
    }

    pub fn tick(&mut self, seconds: f64) -> Result<(), String> {
        crate::items::validate(&self.items)?;
        if !seconds.is_finite() || seconds < 0. {
            return Err("Elapsed time must be finite and nonnegative".into());
        }
        let mut next = self.clone();
        for slider in next.sliders.values_mut() {
            slider.advance(seconds)?;
        }
        fn has_tickers(items: &[crate::items::Item]) -> bool {
            items.iter().any(|item| match &item.kind {
                crate::items::ItemKind::Ticker { ticker } => ticker.running,
                crate::items::ItemKind::Folder { items, .. } => has_tickers(items),
                _ => false,
            })
        }
        if has_tickers(&next.items) {
            let elapsed_ms = seconds * 1000.;
            if !elapsed_ms.is_finite() {
                return Err("ticker elapsed time overflow".into());
            }
            let environment = crate::action::ActionEnvironment {
                definitions: next.action_definitions.clone(),
                context: next.action_context()?,
            };
            fn walk(
                items: &mut [crate::items::Item],
                elapsed_ms: f64,
                environment: &crate::action::ActionEnvironment,
                updates: &mut HashMap<String, Value>,
            ) -> Result<(), String> {
                for item in items {
                    match &mut item.kind {
                        crate::items::ItemKind::Folder { items, .. } => {
                            walk(items, elapsed_ms, environment, updates)?
                        }
                        crate::items::ItemKind::Ticker { ticker } => {
                            let mut local = environment.clone();
                            local.context.expression_id.clone_from(&item.id);
                            if let Some(changes) = ticker.tick(elapsed_ms, &local)? {
                                for (name, value) in changes {
                                    if updates.insert(name, value).is_some() {
                                        return Err(
                                            "simultaneous tickers cannot update the same variable"
                                                .into(),
                                        );
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                }
                Ok(())
            }
            let mut updates = HashMap::new();
            walk(&mut next.items, elapsed_ms, &environment, &mut updates)?;
            if !updates.is_empty() {
                next.apply_updates(updates)?;
            }
        }
        *self = next;
        Ok(())
    }

    pub fn actions(&mut self, actions: &[Assignment]) -> Result<(), String> {
        let context = self.action_context()?;
        let updates = crate::interaction::evaluate_actions(&context, actions)?;
        self.apply_updates(updates)
    }
    pub fn apply_updates(&mut self, updates: HashMap<String, Value>) -> Result<(), String> {
        crate::finite::validate(&updates)?;
        let mut next = self.clone();
        for (name, mut value) in updates {
            if let Some(slider) = next.sliders.get_mut(&name) {
                slider.set_expanding(value.as_number()?)?;
                value = Value::Number(slider.value);
            }
            next.document.overrides.insert(name, value);
        }
        next.action_step = next.action_step.wrapping_add(1);
        *self = next;
        Ok(())
    }
    pub fn action_context(&self) -> Result<Context, String> {
        let mut context = self.context()?;
        context.random_seed =
            crate::random::derive_seed(context.random_seed, "action", self.action_step, &[], &[]);
        Ok(context)
    }
    pub fn randomize(&mut self, seed: Option<u64>) {
        self.document.random_seed = seed.unwrap_or_else(|| {
            self.document
                .random_seed
                .wrapping_add(0x9e37_79b9_7f4a_7c15)
        });
    }
    pub fn to_json(&self) -> Result<String, String> {
        self.validate()?;
        let encoded = serde_json::to_string(self).map_err(|e| e.to_string())?;
        if encoded.len() > 4 * 1024 * 1024 {
            return Err("State exceeds 4 MiB".into());
        }
        Ok(encoded)
    }
    pub fn from_json(source: &str) -> Result<Self, String> {
        if source.len() > 4 * 1024 * 1024 {
            return Err("State exceeds 4 MiB".into());
        }
        let state: Self = serde_json::from_str(source).map_err(|e| e.to_string())?;
        state.validate()?;
        Ok(state)
    }
}

pub struct History {
    current: CalculatorState,
    current_bytes: usize,
    undo: Vec<(CalculatorState, usize)>,
    redo: Vec<(CalculatorState, usize)>,
    stored_bytes: usize,
    capacity: usize,
}
impl History {
    pub fn new(state: CalculatorState, capacity: usize) -> Result<Self, String> {
        if capacity == 0 || capacity > 1000 {
            return Err("History capacity must be between 1 and 1000".into());
        }
        let current_bytes = state.to_json()?.len();
        Ok(Self {
            current: state,
            current_bytes,
            undo: vec![],
            redo: vec![],
            stored_bytes: 0,
            capacity,
        })
    }
    pub fn current(&self) -> &CalculatorState {
        &self.current
    }
    pub fn update(
        &mut self,
        edit: impl FnOnce(&mut CalculatorState) -> Result<(), String>,
    ) -> Result<(), String> {
        let mut next = self.current.clone();
        edit(&mut next)?;
        let next_bytes = next.to_json()?.len();
        self.stored_bytes -= self.redo.iter().map(|(_, size)| size).sum::<usize>();
        self.redo.clear();
        self.undo.push((
            std::mem::replace(&mut self.current, next),
            self.current_bytes,
        ));
        self.stored_bytes += self.current_bytes;
        self.current_bytes = next_bytes;
        self.trim();
        Ok(())
    }
    fn trim(&mut self) {
        const MAX_HISTORY_BYTES: usize = 64 * 1024 * 1024;
        while self.undo.len() + self.redo.len() > self.capacity
            || self.stored_bytes > MAX_HISTORY_BYTES
        {
            let (_, bytes) = if !self.undo.is_empty() {
                self.undo.remove(0)
            } else if !self.redo.is_empty() {
                self.redo.remove(0)
            } else {
                break;
            };
            self.stored_bytes -= bytes;
        }
    }
    pub fn undo(&mut self) -> bool {
        if let Some((previous, size)) = self.undo.pop() {
            self.stored_bytes = self.stored_bytes - size + self.current_bytes;
            self.redo.push((
                std::mem::replace(&mut self.current, previous),
                self.current_bytes,
            ));
            self.current_bytes = size;
            self.trim();
            true
        } else {
            false
        }
    }
    pub fn redo(&mut self) -> bool {
        if let Some((next, size)) = self.redo.pop() {
            self.stored_bytes = self.stored_bytes - size + self.current_bytes;
            self.undo.push((
                std::mem::replace(&mut self.current, next),
                self.current_bytes,
            ));
            self.current_bytes = size;
            self.trim();
            true
        } else {
            false
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn action_draws_advance_without_randomizing_unrelated_rows() {
        let mut state = CalculatorState::default();
        state.document.random_seed = 31;
        state.document.expressions = vec![
            crate::document::ExpressionRow {
                id: "fixed".into(),
                source: "a=random()".into(),
                disabled: false,
            },
            crate::document::ExpressionRow {
                id: "target".into(),
                source: "b=0".into(),
                disabled: false,
            },
        ];
        let original = state.context().unwrap().variables["a"].clone();
        state
            .actions(&[Assignment {
                variable: "b".into(),
                expression: "random()".into(),
            }])
            .unwrap();
        let first = state.context().unwrap().variables["b"].clone();
        state
            .actions(&[Assignment {
                variable: "b".into(),
                expression: "random()".into(),
            }])
            .unwrap();
        let context = state.context().unwrap();
        assert_ne!(context.variables["b"], first);
        assert_eq!(context.variables["a"], original);
        state.randomize(None);
        assert_ne!(state.context().unwrap().variables["a"], original);
    }
    #[test]
    fn state_tickers_apply_actual_elapsed_time_and_roll_back_failures() {
        let mut state = CalculatorState::default();
        state
            .document
            .variables
            .insert("a".into(), Value::Number(0.));
        state.items.push(crate::items::Item {
            id: "ticker".into(),
            hidden: false,
            kind: crate::items::ItemKind::Ticker {
                ticker: crate::action::Ticker {
                    source: "a->a+dt".into(),
                    interval_ms: 20.,
                    accumulated_ms: 0.,
                    running: true,
                },
            },
        });
        state.tick(0.01).unwrap();
        assert_eq!(state.context().unwrap().variables["a"], Value::Number(0.));
        state.tick(0.02).unwrap();
        assert_eq!(state.context().unwrap().variables["a"], Value::Number(30.));
        if let crate::items::ItemKind::Ticker { ticker } = &mut state.items[0].kind {
            ticker.source = "a->missing".into();
        }
        let before = serde_json::to_value(&state).unwrap();
        assert!(state.tick(1.).is_err());
        assert_eq!(serde_json::to_value(&state).unwrap(), before);
    }
    #[test]
    fn history_is_transactional_and_branching_discards_redo() {
        let mut h = History::new(CalculatorState::default(), 2).unwrap();
        h.update(|s| {
            s.viewport.x_max = 20.;
            Ok(())
        })
        .unwrap();
        assert!(
            h.update(|s| {
                s.viewport.x_min = 100.;
                Ok(())
            })
            .is_err()
        );
        assert_eq!(h.current().viewport.x_max, 20.);
        assert!(h.undo());
        assert_eq!(h.current().viewport.x_max, 10.);
        assert!(h.redo());
        h.undo();
        h.update(|s| {
            s.viewport.x_max = 30.;
            Ok(())
        })
        .unwrap();
        assert!(!h.redo());
    }
    #[test]
    fn slider_and_actions_drive_definitions() {
        let mut state = CalculatorState::default();
        state
            .document
            .expressions
            .push(crate::document::ExpressionRow {
                id: "a".into(),
                source: "a=1".into(),
                disabled: false,
            });
        state.sliders.insert(
            "a".into(),
            Slider {
                min: 0.,
                max: 10.,
                step: None,
                value: 4.,
                speed: 1.,
                playing: true,
                playback: crate::interaction::Playback::Loop,
                animation_position: None,
            },
        );
        state.tick(1.).unwrap();
        assert_eq!(state.context().unwrap().variables["a"], Value::Number(5.));
        state
            .actions(&[Assignment {
                variable: "a".into(),
                expression: "a+1".into(),
            }])
            .unwrap();
        assert_eq!(state.context().unwrap().variables["a"], Value::Number(6.));
        state.sliders.clear();
        assert_eq!(state.context().unwrap().variables["a"], Value::Number(6.));
    }
    #[test]
    fn state_roundtrip_and_reject_version() {
        let s = CalculatorState::default();
        assert!(CalculatorState::from_json(&s.to_json().unwrap()).is_ok());
        assert!(
            CalculatorState::from_json(
                r#"{"version":9,"viewport":{"x_min":0,"x_max":1,"y_min":0,"y_max":1}}"#
            )
            .is_err()
        );
    }
}
