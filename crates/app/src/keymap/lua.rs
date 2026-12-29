//! The shortcuts of the app as lines for `init.lua`, to use them in other clients of Rex too.

use super::own_file::{Own, spelled};
use serde_json::Value;

pub fn written(own: &Own) -> String {
    let removed = own.removed.iter().map(|removed| {
        let key = text(&place(&removed.keys, removed.mode.as_deref()));
        match &removed.action {
            Some(action) => format!("rex.unbind({key}, {})\n", text(action)),
            None => format!("rex.unbind({key})\n"),
        }
    });
    let shortcuts = own.shortcuts.iter().map(|shortcut| {
        let key = text(&place(&shortcut.keys, shortcut.mode.as_deref()));
        let action = text(&shortcut.action);
        if shortcut.args.is_empty() {
            return format!("rex.bind({key}, {action})\n");
        }
        let args = shortcut.args.0.iter();
        let args = args.map(|(name, value)| format!("[{}] = {}", text(name), literal(value)));
        let args: Vec<_> = args.collect();
        format!("rex.bind({key}, {action}, {{ {} }})\n", args.join(", "))
    });
    // A key can go from one action to another.
    removed.chain(shortcuts).collect()
}

fn place(keys: &str, mode: Option<&str>) -> String {
    let keys = spelled(keys).join(">");
    mode.map_or(keys.clone(), |mode| format!("{mode}/{keys}"))
}

fn literal(value: &Value) -> String {
    let all = |values: Vec<String>| format!("{{ {} }}", values.join(", "));
    match value {
        Value::Null => "nil".to_owned(),
        Value::String(value) => text(value),
        Value::Array(values) => all(values.iter().map(literal).collect()),
        Value::Object(values) => {
            let values = values.iter();
            let values =
                values.map(|(name, value)| format!("[{}] = {}", text(name), literal(value)));
            all(values.collect())
        }
        other => other.to_string(),
    }
}

/// Lua 5.1 only knows these escapes, and a number for any other character.
fn text(value: &str) -> String {
    let mut text = String::from("\"");
    for character in value.chars() {
        match character {
            '"' | '\\' => text.extend(['\\', character]),
            '\n' => text.push_str("\\n"),
            character if character.is_ascii_control() => {
                text.push_str(&format!("\\{:03}", character as u32));
            }
            character => text.push(character),
        }
    }
    text + "\""
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_what_init_lua_takes() {
        let own: Own = serde_json::from_str(
            r#"{
                "shortcuts": [
                    { "keys": "alt+e", "action": "pane.zoom" },
                    { "keys": "ctrl+b > c", "action": "terminal.send", "mode": "go",
                      "args": { "text": "say \"hi\"\n", "twice": true } }
                ],
                "removed": [{ "keys": "alt+t", "action": "client.tab.new" }, { "keys": "alt+w" }]
            }"#,
        )
        .unwrap();
        let expected = r#"rex.unbind("alt+t", "client.tab.new")
rex.unbind("alt+w")
rex.bind("alt+e", "pane.zoom")
rex.bind("go/ctrl+b>c", "terminal.send", { ["text"] = "say \"hi\"\n", ["twice"] = true })
"#;
        assert_eq!(written(&own), expected);
    }
}
