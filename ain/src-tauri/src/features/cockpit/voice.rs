//! The spoken yes or no that answers a card (ADR-0002 §4): a tiny grammar, never the model. Only
//! a short utterance that says one thing counts, so a sentence that happens to hold "oui", or
//! "oui… non", answers nothing and the card waits for a click. Pure.

/// Words that allow, in French and English, as the recognizer writes them.
const YES: &[&str] = &["oui", "ouais", "yes", "yeah", "yep", "ok", "okay", "daccord", "vasy", "allow", "autorise", "go"];
/// Words that refuse.
const NO: &[&str] = &["non", "no", "nope", "nan", "refuse", "annule", "cancel", "stop"];
/// Politeness and fillers that may come with the answer without changing it.
const FILLER: &[&str] = &["euh", "heu", "hum", "bah", "ben", "merci", "please", "sil", "te", "plait", "thanks", "cest", "bon", "alors"];
/// Longer than this, it's a sentence rather than an answer.
const MAX_WORDS: usize = 4;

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
    fn splits_words_without_accents_or_apostrophes() {
        assert_eq!(words("S'il te plaît, d’accord ! Ça"), ["sil", "te", "plait", "daccord", "ca"]);
    }
}
