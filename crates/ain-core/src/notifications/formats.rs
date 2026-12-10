//! Notifications in the standard formats, read as AiN's own `Notice`: freedesktop's (Linux
//! desktops), the W3C's (the web), and Windows toasts' XML. What a format has and AiN hasn't
//! (sounds, timeouts, images by URL or theme name) is left out: the user decides how they show.

use roxmltree::{Document, Node};
use serde_json::Value;

use super::{Notice, NoticeAction, Urgency};
use crate::{Error, Res};

fn text(value: Option<&Value>) -> Option<String> {
    value?.as_str().map(str::to_owned)
}

/// Any value as the text it would show as.
fn shown(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => text.clone(),
        Some(other) => other.to_string(),
        None => String::new(),
    }
}

/// Only inline SVG is drawn: an icon name or a URL isn't.
fn markup(value: Option<&Value>) -> Option<String> {
    text(value).filter(|icon| icon.trim_start().starts_with('<'))
}

/// freedesktop's `Notify` arguments (`summary`, `body`, `app_icon`, `actions`, `hints`,
/// `replaces_id`); "default" is the click on the notification, not a button.
pub fn from_freedesktop(n: &Value) -> Notice {
    let flat = n.get("actions").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    let actions = flat
        .as_chunks::<2>()
        .0
        .iter()
        .filter(|pair| pair[0].as_str() != Some("default"))
        .map(|pair| NoticeAction { id: shown(pair.first()), label: shown(pair.get(1)) })
        .collect();
    let hint = |key: &str| n.get("hints").and_then(|hints| hints.get(key));
    Notice {
        title: Some(shown(n.get("summary"))),
        body: text(n.get("body")),
        icon: markup(n.get("app_icon")),
        actions: Some(actions),
        urgency: hint("urgency").and_then(Value::as_u64).and_then(|urgency| match urgency {
            0 => Some(Urgency::Low),
            1 => Some(Urgency::Normal),
            2 => Some(Urgency::Urgent),
            _ => None,
        }),
        tag: n.get("replaces_id").and_then(Value::as_u64).filter(|id| *id > 0).map(|id| id.to_string()),
        category: text(hint("category")),
        transient: (hint("transient") == Some(&Value::Bool(true))).then_some(true),
    }
}

/// The W3C's `new Notification(title, options)`; a silent one goes to the history only.
pub fn from_web(n: &Value) -> Notice {
    let option = |key: &str| n.get("options").and_then(|options| options.get(key));
    let actions = option("actions").and_then(Value::as_array).map(|actions| {
        actions
            .iter()
            .filter(|action| action.is_object())
            .map(|action| NoticeAction { id: shown(action.get("action")), label: shown(action.get("title")) })
            .collect()
    });
    Notice {
        title: Some(shown(n.get("title"))),
        body: text(option("body")),
        icon: markup(option("icon")),
        actions,
        urgency: (option("silent") == Some(&Value::Bool(true))).then_some(Urgency::Low),
        tag: text(option("tag")).filter(|tag| !tag.is_empty()),
        ..Notice::default()
    }
}

/// Scenarios that interrupt: Windows keeps them on screen until handled.
const URGENT_SCENARIOS: [&str; 3] = ["urgent", "alarm", "incomingCall"];

/// Whether `node` is a `name` element somewhere under the `under` elements, outermost first.
fn within(node: Node, name: &str, under: &[&str]) -> bool {
    let mut ancestors = node.ancestors().skip(1);
    node.has_tag_name(name) && under.iter().rev().all(|outer| ancestors.any(|ancestor| ancestor.has_tag_name(*outer)))
}

/// A Windows toast (`toastXml`, with the `tag` and `group` that replace one): its first text is
/// the title, the next ones the body, and its actions buttons.
pub fn from_windows(n: &Value) -> Res<Notice> {
    let not_a_toast = || Error::msg("not a Windows toast: its XML has no <toast>");
    let xml = text(n.get("toastXml")).unwrap_or_default();
    let document = Document::parse(&xml).map_err(|_| not_a_toast())?;
    let toast = document.descendants().find(|node| node.has_tag_name("toast")).ok_or_else(not_a_toast)?;
    let mut texts = toast
        .descendants()
        .filter(|node| within(*node, "text", &["visual", "binding"]))
        .map(|node| node.descendants().filter_map(|part| part.is_text().then(|| part.text()).flatten()).collect::<String>())
        .map(|text| text.trim().to_owned())
        .filter(|text| !text.is_empty());
    let title = texts.next().unwrap_or_default();
    let body = texts.collect::<Vec<_>>().join("\n");
    let actions = toast
        .descendants()
        .filter(|node| within(*node, "action", &["actions"]) && node.attribute("activationType") != Some("system"))
        .map(|action| NoticeAction {
            id: action.attribute("arguments").unwrap_or_default().to_owned(),
            label: action.attribute("content").unwrap_or_default().to_owned(),
        })
        .collect();
    let tag = text(n.get("tag")).filter(|tag| !tag.is_empty()).map(|tag| match text(n.get("group")).filter(|group| !group.is_empty()) {
        Some(group) => format!("{group}/{tag}"),
        None => tag,
    });
    Ok(Notice {
        title: Some(title),
        body: (!body.is_empty()).then_some(body),
        actions: Some(actions),
        urgency: toast.attribute("scenario").is_some_and(|scenario| URGENT_SCENARIOS.contains(&scenario)).then_some(Urgency::Urgent),
        tag,
        ..Notice::default()
    })
}

/// Any notice `notify` takes from outside, as AiN's own.
pub fn to_notice(n: &Value) -> Res<Notice> {
    if n.get("summary").is_some() {
        return Ok(from_freedesktop(n));
    }
    if n.get("toastXml").is_some() {
        return from_windows(n);
    }
    if n.get("options").is_some_and(Value::is_object) {
        return Ok(from_web(n));
    }
    Ok(Notice::from_value(n))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const SVG: &str = r#"<path d="M2 2h12"/>"#;

    fn action(id: &str, label: &str) -> NoticeAction {
        NoticeAction { id: id.into(), label: label.into() }
    }

    #[test]
    fn freedesktop_reads_notifies_arguments_actions_in_pairs_the_urgency_and_the_hints() {
        let read = from_freedesktop(&json!({
            "app_name": "Firefox",
            "replaces_id": 7,
            "app_icon": SVG,
            "summary": "Download complete",
            "body": "Fedora.iso",
            "actions": ["default", "", "open", "Open", "dangling"],
            "hints": { "urgency": 2, "category": "transfer.complete", "transient": true },
            "expire_timeout": 5000,
        }));
        let expected = Notice {
            actions: Some(vec![action("open", "Open")]),
            ..Notice::new("Download complete")
                .body("Fedora.iso")
                .icon(SVG)
                .urgency(Urgency::Urgent)
                .tag("7")
                .category("transfer.complete")
                .transient(true)
        };
        assert_eq!(read, expected);
    }

    #[test]
    fn freedesktop_leaves_out_what_it_doesnt_give_and_icons_that_arent_markup() {
        let quiet = from_freedesktop(&json!({ "summary": "Hi", "app_icon": "mail-unread", "replaces_id": 0, "hints": { "urgency": 0 } }));
        assert_eq!(quiet, Notice { actions: Some(vec![]), ..Notice::new("Hi").urgency(Urgency::Low) });
        assert_eq!(from_freedesktop(&json!({ "summary": "Hi", "hints": null })), Notice { actions: Some(vec![]), ..Notice::new("Hi") });
    }

    #[test]
    fn the_web_reads_the_title_and_options_and_a_silent_one_only_goes_to_the_history() {
        let read = from_web(&json!({
            "title": "Mail",
            "options": { "body": "2 new", "icon": SVG, "tag": "inbox", "actions": [{ "action": "read", "title": "Read" }], "silent": true, "requireInteraction": true },
        }));
        let expected = Notice {
            actions: Some(vec![action("read", "Read")]),
            ..Notice::new("Mail").body("2 new").icon(SVG).tag("inbox").urgency(Urgency::Low)
        };
        assert_eq!(read, expected);
        let bare = from_web(&json!({ "title": "Mail", "options": { "icon": "https://x/icon.png", "tag": "", "actions": "no" } }));
        assert_eq!(bare, Notice::new("Mail"));
    }

    fn toast(scenario: &str, more: &str) -> String {
        format!(
            r#"<toast scenario="{scenario}">
    <visual><binding template="ToastGeneric"><text>Alarm</text><text>Wake up</text><text> </text><text>Now</text></binding></visual>
    <actions><action content="Snooze" arguments="snooze"/><action content="" arguments="dismiss" activationType="system"/>{more}</actions>
  </toast>"#
        )
    }

    #[test]
    fn a_windows_toast_reads_its_texts_as_the_title_and_body_its_actions_as_buttons_and_its_scenario_as_urgency() {
        let alarm = from_windows(&json!({ "toastXml": toast("alarm", ""), "tag": "a1", "group": "clock" })).unwrap();
        let expected = Notice {
            actions: Some(vec![action("snooze", "Snooze")]),
            ..Notice::new("Alarm").body("Wake up\nNow").urgency(Urgency::Urgent).tag("clock/a1")
        };
        assert_eq!(alarm, expected);
        let reminder = from_windows(&json!({ "toastXml": toast("reminder", "<action/>"), "tag": "a1" })).unwrap();
        let expected = Notice {
            actions: Some(vec![action("snooze", "Snooze"), action("", "")]),
            ..Notice::new("Alarm").body("Wake up\nNow").tag("a1")
        };
        assert_eq!(reminder, expected);
        let empty = from_windows(&json!({ "toastXml": "<toast><visual><binding><text/></binding></visual></toast>" })).unwrap();
        assert_eq!(empty, Notice { actions: Some(vec![]), ..Notice::new("") });
    }

    #[test]
    fn refuses_xml_that_isnt_a_toast() {
        for bad in ["<tile/>", "", "<toast><broken></toast>"] {
            let refused = from_windows(&json!({ "toastXml": bad, "group": "g" })).unwrap_err();
            assert!(refused.to_string().contains("no <toast>"), "{bad}");
        }
    }

    #[test]
    fn tells_the_formats_apart_and_passes_ains_own_through() {
        assert_eq!(to_notice(&json!({ "summary": "A" })).unwrap().title.as_deref(), Some("A"));
        let windows = json!({ "toastXml": "<toast><visual><binding><text>B</text></binding></visual></toast>" });
        assert_eq!(to_notice(&windows).unwrap().title.as_deref(), Some("B"));
        assert_eq!(to_notice(&json!({ "title": "C", "options": {} })).unwrap(), Notice::new("C"));
        assert_eq!(to_notice(&json!({ "title": "D", "body": "d" })).unwrap(), Notice::new("D").body("d"));
        assert!(to_notice(&json!({ "toastXml": "<tile/>" })).is_err());
    }
}
