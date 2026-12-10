//! What the palette remembers about what was run from it, so the usual picks come first.

use std::{collections::BTreeMap, fs, path::PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The file it is kept in, in the app's data folder.
pub const FILE: &str = "palette-recent.json";
const KEEP: usize = 200;
const DAY: f64 = 86_400_000.0;

/// How often a key was run, and when last (Unix time in ms).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct Use {
    n: u64,
    at: u64,
}

/// Uses kept in a file, on this computer only. The file can be missing, unreadable or refuse
/// writes: the palette then just doesn't learn.
#[derive(Debug, Default)]
pub struct Recent {
    uses: BTreeMap<String, Use>,
    path: Option<PathBuf>,
}

impl Recent {
    /// What `path` remembers; nothing when there is no file, or not one of ours. `None` keeps
    /// the uses for as long as the palette lives only.
    pub fn load(path: Option<PathBuf>) -> Self {
        let saved: Option<Value> =
            path.as_ref().and_then(|path| fs::read_to_string(path).ok()).and_then(|text| serde_json::from_str(&text).ok());
        let uses = match saved {
            Some(Value::Object(saved)) => {
                saved.into_iter().filter_map(|(key, value)| Some((key, serde_json::from_value(value).ok()?))).collect()
            }
            _ => BTreeMap::new(),
        };
        Self { uses, path }
    }

    fn save(&self) {
        let Some(path) = &self.path else { return };
        // Full or refused: the palette works the same, it just forgets.
        let _ = path.parent().map(fs::create_dir_all);
        let _ = serde_json::to_vec(&self.uses).map(|saved| fs::write(path, saved));
    }

    /// How much to lift an item: more for one used often, and lately.
    pub fn boost(&self, key: &str, now: u64) -> i64 {
        let Some(used) = self.uses.get(key) else { return 0 };
        let days = now.saturating_sub(used.at) as f64 / DAY;
        (used.n.min(20) as f64 * 15.0 + 150.0 / (1.0 + days)).round() as i64
    }

    /// Records that `key` was just run.
    pub fn note(&mut self, key: &str, now: u64) {
        let n = self.uses.get(key).map_or(0, |used| used.n) + 1;
        self.uses.insert(key.to_string(), Use { n, at: now });
        if self.uses.len() > KEEP {
            let kept = self.keys().into_iter().take(KEEP).collect::<Vec<_>>();
            self.uses.retain(|key, _| kept.contains(key));
        }
        self.save();
    }

    /// The keys run, most recent first.
    pub fn keys(&self) -> Vec<String> {
        let mut keys: Vec<(&String, u64)> = self.uses.iter().map(|(key, used)| (key, used.at)).collect();
        keys.sort_by(|(_, a), (_, b)| b.cmp(a));
        keys.into_iter().map(|(key, _)| key.clone()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("ain-palette-recent-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        folder
    }

    #[test]
    fn remembers_uses_in_its_file_fading_with_time() {
        let folder = folder("file");
        let path = folder.join("data").join(FILE);
        let mut recent = Recent::load(Some(path.clone()));
        recent.note("app:firefox", 0);
        recent.note("app:firefox", 0);
        recent.note("app:files", 10);
        assert_eq!(Recent::load(Some(path.clone())).keys(), ["app:files", "app:firefox"]);
        let fresh = Recent::load(Some(path.clone())).boost("app:firefox", 10);
        let later = Recent::load(Some(path.clone()));
        assert!(later.boost("app:firefox", 30 * 86_400_000) < fresh);
        assert_eq!(later.boost("never", 10), 0);
        // Twice, a moment ago: 2 × 15 for how often, 150 for how lately.
        assert_eq!(fresh, 180);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn survives_a_file_that_fails() {
        let folder = folder("broken");
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join(FILE);
        fs::write(&path, "{not json").unwrap();
        assert!(Recent::load(Some(path.clone())).keys().is_empty());
        fs::write(&path, r#"{ "a": { "n": 2, "at": 5 }, "b": "often", "c": { "n": "2" } }"#).unwrap();
        assert_eq!(Recent::load(Some(path)).keys(), ["a"], "only what reads as a use");
        // A folder where the file should be: nothing can be written there.
        let mut refused = Recent::load(Some(folder.clone()));
        refused.note("x", 1);
        assert_eq!(refused.keys(), ["x"], "it still remembers until it closes");
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn keeps_the_last_two_hundred() {
        let mut recent = Recent::load(None);
        for i in 0..205 {
            recent.note(&format!("k{i}"), i + 1);
        }
        let keys = recent.keys();
        assert_eq!((keys.len(), keys[0].as_str()), (200, "k204"));
        assert_eq!(recent.boost("k0", 300), 0, "the oldest went");
    }
}
