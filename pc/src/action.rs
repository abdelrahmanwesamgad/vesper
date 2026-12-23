//! The plan an AI answers with, read while it is still being written.
use serde_json::Value;

/// Farther than any screen: numbers a model makes up must not overflow anything.
pub const FARTHEST: i64 = 20_000;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Action {
    pub kind: String,
    pub target: i64,
    /// draw gives a color name where the others give a number
    pub color: String,
    pub text: String,
    pub x: i64,
    pub y: i64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    pub actions: Vec<Action>,
    pub done: bool,
    pub say: String,
}

fn whole(v: &Value) -> Option<i64> {
    v.as_i64().or_else(|| v.as_f64().filter(|f| f.fract() == 0.0).map(|f| f as i64)).map(|n| n.clamp(-FARTHEST, FARTHEST))
}

impl Action {
    pub fn new(kind: &str, text: &str) -> Action {
        Action { kind: kind.into(), text: text.into(), ..Default::default() }
    }
    /// A loose model leaves unused fields out, but a place to click must be given.
    pub fn from_json(v: &Value) -> Option<Action> {
        let kind = v["kind"].as_str()?.to_string();
        let color = v["target"].as_str().unwrap_or("").to_string();
        let target = whole(&v["target"]).or_else(|| color.parse().ok().map(|n: i64| n.clamp(-FARTHEST, FARTHEST))).unwrap_or(0);
        let (x, y) = (whole(&v["x"]), whole(&v["y"]));
        if kind == "click_xy" && (x.is_none() || y.is_none()) {
            return None;
        }
        Some(Action { kind, target, color, text: v["text"].as_str().unwrap_or("").into(), x: x.unwrap_or(0), y: y.unwrap_or(0) })
    }
}

/// Complete actions inside a reply that is still being written.
pub fn streamed_actions(text: &str) -> Vec<Action> {
    let mut found = vec![];
    let Some(open) = text.find("\"actions\"").and_then(|k| text[k..].find('[').map(|o| k + o + 1)) else { return found };
    let (mut depth, mut in_string, mut escaped, mut start) = (0, false, false, open);
    for (i, c) in text[open..].char_indices().map(|(i, c)| (open + i, c)) {
        match c {
            _ if escaped => escaped = false,
            '\\' if in_string => escaped = true,
            '"' => in_string = !in_string,
            _ if in_string => {}
            '{' => {
                if depth == 0 {
                    start = i;
                }
                depth += 1;
            }
            '}' => {
                depth -= 1;
                if depth == 0 {
                    // the steps after a broken one counted on it
                    let Some(a) = serde_json::from_str(&text[start..=i]).ok().and_then(|v| Action::from_json(&v)) else { return found };
                    found.push(a);
                }
            }
            ']' if depth == 0 => break,
            _ => {}
        }
    }
    found
}

/// Models without a forced format sometimes write words or ``` around the plan.
pub fn plan_json(text: &str) -> Option<Plan> {
    let v: Value = serde_json::from_str(text.get(text.find('{')?..=text.rfind('}')?)?).ok()?;
    let actions = v["actions"].as_array()?.iter().map(Action::from_json).collect::<Option<Vec<_>>>()?;
    Some(Plan { actions, done: v["done"].as_bool()?, say: v["say"].as_str()?.into() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plans_and_streams() {
        let full = r#"ok ```{"actions":[{"kind":"draw","target":"red","text":"1,2 3,4 }\"","x":2,"y":0},{"kind":"click","target":7}],"done":true,"say":"Done."}```"#;
        let p = plan_json(full).unwrap();
        assert_eq!((p.actions[0].color.as_str(), p.actions[0].x, p.actions[1].target, p.done), ("red", 2, 7, true));
        for cut in 0..full.len() {
            let got = streamed_actions(&full[..cut]);
            assert_eq!(got, p.actions[..got.len()]);
        }
        assert_eq!(streamed_actions(full).len(), 2);
        assert!(plan_json(r#"{"actions":[{"kind":"click_xy","x":3}],"done":true,"say":""}"#).is_none());
        let broken = r#"{"actions":[{"kind":"key","text":"a"},{"kind":"click_xy"},{"kind":"key","text":"b"}]"#;
        assert_eq!(streamed_actions(broken).len(), 1, "stops at a broken step");
        assert_eq!(streamed_actions(r#"{"actions":[{"kind":"label","x":99999999999,"y":5}"#)[0].x, FARTHEST);
    }
}
