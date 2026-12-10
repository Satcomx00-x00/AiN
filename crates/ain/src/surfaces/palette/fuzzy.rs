//! How a query matches a text: the higher the score the better, and which characters to highlight.
//! Characters are counted one by one, whatever bytes they take.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Match {
    pub score: i64,
    /// The matched characters' places in the text.
    pub hits: Vec<usize>,
}

fn lower(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

fn lowered(text: &str) -> Vec<char> {
    text.chars().map(lower).collect()
}

/// Where `needle` first is in `text`, from `from` on.
fn find(text: &[char], needle: &[char], from: usize) -> Option<usize> {
    if needle.is_empty() {
        return (from <= text.len()).then_some(from);
    }
    (from..text.len().saturating_sub(needle.len() - 1)).find(|&at| text[at..at + needle.len()] == *needle)
}

/// Whether `text[i]` starts a word: the first character, one after a separator, or a capital after a small letter.
pub fn starts_word(text: &[char], i: usize) -> bool {
    let (Some(&before), Some(&at)) = (i.checked_sub(1).and_then(|b| text.get(b)), text.get(i)) else { return i == 0 };
    !before.is_alphanumeric() || (before.is_lowercase() && at.is_uppercase())
}

/// The query's characters on the starts of the text's words, in order ("vsc" in "Visual Studio Code").
fn acronym(text: &[char], lower: &[char], query: &[char]) -> Option<Vec<usize>> {
    let mut hits = Vec::with_capacity(query.len());
    let mut from = 0;
    for &c in query {
        let at = (from..lower.len()).find(|&i| lower[i] == c && starts_word(text, i))?;
        hits.push(at);
        from = at + 1;
    }
    Some(hits)
}

/// The query's characters in order anywhere in the text, each as early as it comes.
fn subsequence(lower: &[char], query: &[char]) -> Option<Vec<usize>> {
    let mut hits = Vec::with_capacity(query.len());
    let mut from = 0;
    for &c in query {
        let at = (from..lower.len()).find(|&i| lower[i] == c)?;
        hits.push(at);
        from = at + 1;
    }
    Some(hits)
}

/// How well `query` matches `text`, case-insensitively, or `None` when it doesn't: best as a piece of
/// the text (at its start, then at a word's), then with every word somewhere, then as the starts of
/// its words, then as letters in order. Shorter texts win ties.
pub fn fuzzy(query: &str, text: &str) -> Option<Match> {
    let words: Vec<Vec<char>> = query.split_whitespace().map(lowered).collect();
    let q: Vec<char> = words.join(&' ');
    let chars: Vec<char> = text.chars().collect();
    if q.is_empty() || chars.is_empty() {
        return None;
    }
    let lower: Vec<char> = chars.iter().copied().map(lower).collect();
    let short = -(chars.len().min(100) as i64);
    if let Some(at) = find(&lower, &q, 0) {
        let place = match at {
            0 => 300,
            _ if starts_word(&chars, at) => 150,
            _ => 0,
        };
        return Some(Match { score: 1000 + place + short, hits: (at..at + q.len()).collect() });
    }
    if words.len() > 1 {
        let found: Option<Vec<usize>> = words.iter().map(|word| find(&lower, word, 0)).collect();
        if let Some(found) = found {
            let mut hits: Vec<usize> = found.iter().zip(&words).flat_map(|(&at, word)| at..at + word.len()).collect();
            hits.sort_unstable();
            hits.dedup();
            return Some(Match { score: 700 + short, hits });
        }
    }
    let compact: Vec<char> = words.concat();
    if let Some(initials) = acronym(&chars, &lower, &compact) {
        return Some(Match { score: 600 + short, hits: initials });
    }
    let loose = subsequence(&lower, &compact)?;
    // Letters close together count more than letters spread out.
    let spread = (loose.last()? - loose.first()?) as i64 - compact.len() as i64;
    Some(Match { score: 300 - (spread * 4).min(200) + short, hits: loose })
}

/// The best of `query` matched against the title and the `others`, the title's hits kept for
/// highlighting.
pub fn best(query: &str, title: &str, others: &[&str]) -> Option<Match> {
    let main = fuzzy(query, title);
    // A match on what is shown beats one on hidden keywords.
    let other = others.iter().filter_map(|text| fuzzy(query, text)).map(|m| m.score - 150).max();
    match (main, other) {
        (None, None) => None,
        (Some(main), Some(other)) if main.score < other => Some(Match { score: other, hits: main.hits }),
        (Some(main), _) => Some(main),
        (None, Some(other)) => Some(Match { score: other, hits: Vec::new() }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn score(query: &str, text: &str) -> i64 {
        fuzzy(query, text).unwrap().score
    }

    #[test]
    fn prefers_the_start_of_the_text_then_the_start_of_a_word_then_anywhere() {
        let (start, word, inside) = (score("fire", "Fire Fox"), score("fox", "Fire Fox"), score("ire", "Fire Fox"));
        assert!(start > word && word > inside);
        assert_eq!(fuzzy("fire", "Firefox").unwrap().hits, [0, 1, 2, 3]);
    }

    #[test]
    fn finds_every_word_in_any_order_initials_and_letters_in_order() {
        assert_eq!(fuzzy("code studio", "Visual Studio Code").unwrap().hits, [7, 8, 9, 10, 11, 12, 14, 15, 16, 17]);
        assert_eq!(fuzzy("vsc", "Visual Studio Code").unwrap().hits, [0, 7, 14]);
        assert!(fuzzy("vscode", "Visual Studio Code").is_some());
        assert_eq!(fuzzy("zz", "Visual Studio Code"), None);
        assert_eq!(fuzzy("  ", "Anything"), None);
        assert_eq!(fuzzy("any", ""), None);
    }

    #[test]
    fn ranks_a_piece_above_initials_above_loose_letters_and_shorter_texts_first() {
        let (piece, initials, loose) = (score("term", "Terminal"), score("gt", "GNOME Terminal"), score("tml", "Terminal"));
        assert!(piece > initials && initials > loose);
        assert!(score("term", "Terminal") > score("term", "Terminal Emulator Deluxe"));
    }

    #[test]
    fn knows_where_words_start_camel_case_included() {
        let text: Vec<char> = "my-AppName".chars().collect();
        assert_eq!([0, 3, 6].map(|i| starts_word(&text, i)), [true, true, true]);
        assert!(!starts_word(&text, 4));
        assert!(!starts_word(&text, 40));
    }

    #[test]
    fn weighs_hidden_keywords_below_the_title() {
        let hidden = best("browser", "Firefox", &["Web Browser"]).unwrap();
        assert!(hidden.score < best("firefox", "Firefox", &["Web Browser"]).unwrap().score);
        assert!(hidden.hits.is_empty());
        assert_eq!(best("nothing", "Firefox", &["Web Browser"]), None);
    }

    #[test]
    fn counts_characters_not_bytes() {
        assert_eq!(fuzzy("crème", "Café crème").unwrap().hits, [5, 6, 7, 8, 9]);
        assert_eq!(fuzzy("É", "été").unwrap().hits, [0]);
    }
}
