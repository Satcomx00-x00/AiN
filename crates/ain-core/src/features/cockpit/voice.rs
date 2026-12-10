//! The cockpit's voice, both ways. In: the spoken yes or no that answers a card (ADR-0002 §4), a
//! tiny grammar, never the model. Only a short utterance that says one thing counts, so a sentence
//! that happens to hold "oui", or "oui… non", answers nothing and the card waits for a click.
//! Out: a reply made fit to read aloud (ADR-0002 §3). Pure.

/// Words that allow, in French and English, as the recognizer writes them.
const YES: &[&str] = &["oui", "ouais", "yes", "yeah", "yep", "ok", "okay", "daccord", "vasy", "allow", "autorise", "go"];
/// Words that refuse.
const NO: &[&str] = &["non", "no", "nope", "nan", "refuse", "annule", "cancel", "stop"];
/// Politeness and fillers that may come with the answer without changing it.
const FILLER: &[&str] = &["euh", "heu", "hum", "bah", "ben", "merci", "please", "sil", "te", "plait", "thanks", "cest", "bon", "alors"];
/// Longer than this, it's a sentence rather than an answer.
const MAX_WORDS: usize = 4;

/// A spoken reply is a summary: longer than this, it stops at the last sentence that fits.
const MAX_SPOKEN: usize = 400;

/// `reply` as it is read aloud, or None when nothing is left to say. The markdown a harness
/// writes is for the eyes: code blocks are skipped, links read as their text, and the marks for
/// headings, lists, quotes and emphasis are dropped.
pub fn readable(reply: &str) -> Option<String> {
    let mut lines = Vec::new();
    let mut code = false;
    for line in reply.lines() {
        let line = line.trim();
        if line.starts_with("```") || line.starts_with("~~~") {
            code = !code;
            continue;
        }
        if code || line.starts_with('|') {
            continue;
        }
        let line = line.trim_start_matches(['#', '>', '-', '*', '+', ' ']);
        let line = line.trim_start_matches(|c: char| c.is_ascii_digit()).strip_prefix(". ").unwrap_or(line);
        lines.push(links(line).replace(['`', '*'], "").replace("__", ""));
    }
    let text = lines.join(" ").split_whitespace().collect::<Vec<_>>().join(" ");
    if text.is_empty() {
        return None;
    }
    Some(shortened(&text))
}

/// `[text](url)` as its text.
fn links(line: &str) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some(open) = rest.find('[') {
        let Some(close) = rest[open..].find("](").map(|i| open + i) else { break };
        let Some(end) = rest[close..].find(')').map(|i| close + i) else { break };
        out.push_str(&rest[..open]);
        out.push_str(&rest[open + 1..close]);
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    out
}

/// At most `MAX_SPOKEN` bytes, cut after a sentence, else after a word.
fn shortened(text: &str) -> String {
    if text.len() <= MAX_SPOKEN {
        return text.to_owned();
    }
    let mut cut = MAX_SPOKEN;
    while !text.is_char_boundary(cut) {
        cut -= 1;
    }
    let head = &text[..cut];
    match head.rfind(['.', '!', '?']) {
        Some(end) if end > MAX_SPOKEN / 3 => head[..=end].to_owned(),
        _ => format!("{}…", head[..head.rfind(' ').unwrap_or(cut)].trim_end()),
    }
}

/// `Some(true)` for a yes, `Some(false)` for a no, `None` when `heard` is neither, or both.
pub fn answer(heard: &str) -> Option<bool> {
    let words = words(heard);
    if words.is_empty() || words.len() > MAX_WORDS {
        return None;
    }
    let (mut yes, mut no) = (false, false);
    for word in &words {
        match word.as_str() {
            w if YES.contains(&w) => yes = true,
            w if NO.contains(&w) => no = true,
            w if FILLER.contains(&w) => {}
            _ => return None,
        }
    }
    (yes != no).then_some(yes)
}

/// The lowercase words of `heard`, accents and apostrophes dropped: "D'accord !" is "daccord",
/// "S'il te plaît" is "sil te plait".
fn words(heard: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut word = String::new();
    for c in heard.chars().flat_map(char::to_lowercase) {
        match c {
            '\'' | '’' | '-' => {}
            c if c.is_alphanumeric() => word.push(plain(c)),
            _ => out.extend((!word.is_empty()).then(|| std::mem::take(&mut word))),
        }
    }
    out.extend((!word.is_empty()).then_some(word));
    out
}

/// `c` without its accent, for the letters French puts them on.
fn plain(c: char) -> char {
    match c {
        'à' | 'â' | 'ä' => 'a',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'î' | 'ï' => 'i',
        'ô' | 'ö' => 'o',
        'ù' | 'û' | 'ü' => 'u',
        'ç' => 'c',
        c => c,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hears_a_yes() {
        for heard in ["Oui.", "oui oui", "Ouais !", "Yes", "OK", "D'accord.", "Vas-y", "Oui, merci.", "euh oui", "Okay please"] {
            assert_eq!(answer(heard), Some(true), "{heard}");
        }
    }

    #[test]
    fn hears_a_no() {
        for heard in ["Non.", "Non non non", "No", "Nope.", "Annule !", "Non merci", "Stop"] {
            assert_eq!(answer(heard), Some(false), "{heard}");
        }
    }

    #[test]
    fn anything_else_answers_nothing() {
        for heard in [
            "",
            "…",
            "oui non",
            "Yes, no.",
            "Oui, et ajoute aussi une réunion demain",
            "Je ne sais pas",
            "peut-être",
            "oui oui oui oui oui",
            "Allô ?",
        ] {
            assert_eq!(answer(heard), None, "{heard}");
        }
    }

    #[test]
    fn reads_a_reply_without_its_markdown() {
        let reply = "## Done

I added **lunch** to your [calendar](https://cal.example/1):

- 12:00 `Déjeuner`
1. Room booked

```json
{\"id\": 1}
```
| a | b |
That's it.";
        assert_eq!(readable(reply).as_deref(), Some("Done I added lunch to your calendar: 12:00 Déjeuner Room booked That's it."));
        assert_eq!(
            readable(
                "```
only code
```

"
            ),
            None
        );
        assert_eq!(readable("see [a](b) and [c](d"), Some("see a and [c](d".into()));
        assert_eq!(readable("[x]"), Some("[x]".into()));
    }

    #[test]
    fn a_long_reply_stops_at_a_sentence_that_fits() {
        let sentence = "Le déjeuner est ajouté à midi. ";
        let long = sentence.repeat(30);
        let spoken = readable(&long).unwrap();
        assert!(spoken.len() <= MAX_SPOKEN && spoken.ends_with("midi."), "{spoken}");
        let words = "mot ".repeat(200);
        let spoken = readable(&words).unwrap();
        assert!(spoken.ends_with("mot…") && spoken.len() <= MAX_SPOKEN + 3, "{spoken}");
        let accents = "é".repeat(300);
        assert!(readable(&accents).unwrap().ends_with('…'));
    }

    #[test]
    fn splits_words_without_accents_or_apostrophes() {
        assert_eq!(words("S'il te plaît, d’accord ! Ça"), ["sil", "te", "plait", "daccord", "ca"]);
    }
}
