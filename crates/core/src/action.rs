use crate::{
    expression::{Context, Value, evaluate},
    interaction::{Assignment, evaluate_actions},
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActionDefinition {
    #[serde(default)]
    pub parameters: Vec<String>,
    pub body: String,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ActionEnvironment {
    #[serde(default)]
    pub definitions: HashMap<String, ActionDefinition>,
    #[serde(default)]
    pub context: Context,
}

fn split(source: &str, delimiter: char) -> Result<Vec<&str>, String> {
    let mut result = Vec::new();
    let mut start = 0;
    let mut stack = Vec::new();
    for (index, c) in source.char_indices() {
        match c {
            '(' | '[' | '{' => stack.push(c),
            ')' | ']' | '}' => {
                let open = stack.pop().ok_or("Unbalanced action delimiters")?;
                if !matches!((open, c), ('(', ')') | ('[', ']') | ('{', '}')) {
                    return Err("Mismatched action delimiters".into());
                }
            }
            c if c == delimiter && stack.is_empty() => {
                result.push(source[start..index].trim());
                start = index + c.len_utf8();
            }
            _ => {}
        }
    }
    if !stack.is_empty() {
        return Err("Unclosed action delimiter".into());
    }
    result.push(source[start..].trim());
    Ok(result)
}
fn expand(
    source: &str,
    environment: &ActionEnvironment,
    depth: usize,
    work: &mut usize,
) -> Result<HashMap<String, Value>, String> {
    *work += 1;
    if depth > 32 || *work > 1000 || source.len() > 65536 {
        return Err("Action expansion limit exceeded".into());
    }
    let mut seeded = environment.clone();
    seeded.context.random_seed = seeded
        .context
        .random_seed
        .wrapping_add((*work as u64).wrapping_mul(0x9E3779B97F4A7C15));
    let environment = &seeded;
    let source = source.trim();
    if source.starts_with('{')
        && source.ends_with('}')
        && split(source, ',')?.len() == 1
    {
        for branch in split(&source[1..source.len() - 1], ',')? {
            let parts = split(branch, ':')?;
            match parts.as_slice() {
                [body] => return expand(body, environment, depth + 1, work),
                [condition, body] => {
                    let yes = match evaluate(condition, &environment.context)? {
                        Value::Bool(b) => b,
                        Value::Number(n) => n != 0.,
                        _ => return Err("Action condition must be boolean".into()),
                    };
                    if yes {
                        return expand(body, environment, depth + 1, work);
                    }
                }
                _ => return Err("Invalid conditional action".into()),
            }
        }
        return Ok(HashMap::new());
    }
    let parts = split(source, ',')?;
    if parts.len() > 1 {
        let mut result = HashMap::new();
        for part in parts {
            for (name, value) in expand(part, environment, depth + 1, work)? {
                if result.insert(name, value).is_some() {
                    return Err("An action cannot assign a variable twice".into());
                }
            }
        }
        return Ok(result);
    }
    if let Some((variable, expression)) = source.split_once("->").or_else(|| source.split_once('→'))
    {
        if variable.trim().is_empty() || expression.trim().is_empty() {
            return Err("Action assignment requires a variable and expression".into());
        }
        return evaluate_actions(
            &environment.context,
            &[Assignment {
                variable: variable.trim().into(),
                expression: expression.trim().into(),
            }],
        );
    }
    let (name, args) = if let Some((name, args)) = source.split_once('(') {
        let args = args.strip_suffix(')').ok_or("Unclosed named action call")?;
        (
            name.trim(),
            if args.trim().is_empty() {
                vec![]
            } else {
                split(args, ',')?
            },
        )
    } else {
        (source, vec![])
    };
    let definition = environment
        .definitions
        .get(name)
        .ok_or_else(|| format!("Unknown action '{name}'"))?;
    if definition.parameters.len() != args.len() {
        return Err("Named action argument count mismatch".into());
    }
    let mut local = environment.clone();
    for (parameter, argument) in definition.parameters.iter().zip(args) {
        local
            .context
            .variables
            .insert(parameter.clone(), evaluate(argument, &environment.context)?);
    }
    expand(&definition.body, &local, depth + 1, work)
}
pub fn run(
    source: &str,
    environment: &ActionEnvironment,
    index: Option<usize>,
    dt_ms: Option<f64>,
) -> Result<HashMap<String, Value>, String> {
    if environment.definitions.len() > 1000 {
        return Err("Too many action definitions".into());
    }
    for (name, definition) in &environment.definitions {
        let identifier = |s: &str| {
            let mut chars = s.chars();
            chars
                .next()
                .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
                && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
        };
        let unique: std::collections::HashSet<_> = definition.parameters.iter().collect();
        if !identifier(name)
            || definition.parameters.len() > 64
            || unique.len() != definition.parameters.len()
            || definition.parameters.iter().any(|p| !identifier(p))
            || definition.body.len() > 65536
        {
            return Err("Invalid action definition or parameters".into());
        }
    }
    let mut environment = environment.clone();
    if let Some(index) = index {
        if index == 0 {
            return Err("Clickable list index is one-based".into());
        }
        environment
            .context
            .variables
            .insert("index".into(), Value::Number(index as f64));
    }
    if let Some(dt) = dt_ms {
        if !dt.is_finite() || dt < 0. {
            return Err("Ticker dt must be finite and nonnegative".into());
        }
        environment
            .context
            .variables
            .insert("dt".into(), Value::Number(dt));
    }
    expand(source, &environment, 0, &mut 0)
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Ticker {
    pub source: String,
    pub interval_ms: f64,
    pub accumulated_ms: f64,
    pub running: bool,
}
impl Ticker {
    pub fn tick(
        &mut self,
        elapsed_ms: f64,
        environment: &ActionEnvironment,
    ) -> Result<Option<HashMap<String, Value>>, String> {
        if !elapsed_ms.is_finite()
            || elapsed_ms < 0.
            || !self.interval_ms.is_finite()
            || self.interval_ms < 0.
            || !self.accumulated_ms.is_finite()
            || self.accumulated_ms < 0.
        {
            return Err("Invalid ticker time".into());
        }
        if !self.running {
            return Ok(None);
        }
        let dt = self.accumulated_ms + elapsed_ms;
        if !dt.is_finite() {
            return Err("Ticker elapsed time overflow".into());
        }
        if dt < self.interval_ms {
            self.accumulated_ms = dt;
            return Ok(None);
        }
        let updates = run(&self.source, environment, None, Some(dt))?;
        self.accumulated_ms = 0.;
        Ok(Some(updates))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn swap_named_parameter_and_condition() {
        let mut e = ActionEnvironment::default();
        e.context.variables.insert("a".into(), Value::Number(1.));
        e.context.variables.insert("b".into(), Value::Number(2.));
        let updates = run("a->b,b->a", &e, None, None).unwrap();
        assert_eq!(updates["a"], Value::Number(2.));
        assert_eq!(updates["b"], Value::Number(1.));
        e.definitions.insert(
            "set".into(),
            ActionDefinition {
                parameters: vec!["v".into()],
                body: "a->v".into(),
            },
        );
        assert_eq!(
            run("{a>0:set(5),a->0}", &e, None, None).unwrap()["a"],
            Value::Number(5.)
        );
        assert!(run("a->1,a->2", &e, None, None).is_err());
        assert!(run("{a>0: a->1]", &e, None, None).is_err());
    }
    #[test]
    fn bare_named_action_runs_its_body() {
        let mut e = ActionEnvironment::default();
        e.context.variables.insert("a".into(), Value::Number(1.));
        e.definitions.insert(
            "I".into(),
            ActionDefinition {
                parameters: vec![],
                body: "a->a+2".into(),
            },
        );
        assert_eq!(run("I", &e, None, None).unwrap()["a"], Value::Number(3.));
    }
    #[test]
    fn ticker_dt_and_click_index() {
        let mut e = ActionEnvironment::default();
        e.context.variables.insert("a".into(), Value::Number(0.));
        let mut t = Ticker {
            source: "a->a+dt/1000".into(),
            interval_ms: 100.,
            accumulated_ms: 0.,
            running: true,
        };
        assert!(t.tick(50., &e).unwrap().is_none());
        assert_eq!(t.tick(100., &e).unwrap().unwrap()["a"], Value::Number(0.15));
        assert_eq!(
            run("a->index", &e, Some(3), None).unwrap()["a"],
            Value::Number(3.)
        );
    }
}
