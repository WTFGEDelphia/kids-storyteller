//! World file types — SOURCE_BIBLE v0.2 world.json (mvp/content/world.json).
//! Only the fields the server needs are modelled; unknown fields are ignored
//! so the world file can grow without breaking the server.

use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
pub struct World {
    pub story_id: String,
    pub version: String,
    #[serde(default)]
    pub source_bible_version: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub facts: Vec<String>,
    #[serde(default)]
    pub must_not_reveal: Vec<String>,
    #[serde(default)]
    pub safety_line: String,
    #[serde(default)]
    pub banned_terms: Vec<String>,
    #[serde(default)]
    pub alcohol_explanation: String,
    /// Characters / places from the world file (free-mode framework prompt).
    /// Only the names are modelled; unknown fields are ignored.
    #[serde(default)]
    pub characters: Vec<NamedItem>,
    #[serde(default)]
    pub places: Vec<NamedItem>,
    #[serde(default)]
    pub beats: Vec<Beat>,
}

impl World {
    pub fn beat(&self, id: &str) -> Option<&Beat> {
        self.beats.iter().find(|b| b.id == id)
    }

    /// Canonical alcohol explanation sentence (v0.2 §5).
    /// Falls back to the validated short form if the world file has none.
    pub fn canonical_alcohol_explanation(&self) -> &str {
        if self.alcohol_explanation.contains("小朋友不能喝酒") {
            &self.alcohol_explanation
        } else {
            "小朋友不能喝酒，喝了会头晕、会生病。"
        }
    }

    /// Fixed scripted closing for B08 (no model call).
    pub fn scripted_closing(&self) -> &str {
        self.beat("B08")
            .map(|b| b.narration_text.as_str())
            .unwrap_or("")
    }

    /// Character names for the free-mode framework prompt, e.g. 武松、武大郎.
    pub fn character_names(&self) -> String {
        self.characters
            .iter()
            .map(|c| c.name.as_str())
            .collect::<Vec<_>>()
            .join("、")
    }

    /// Place names for the free-mode framework prompt.
    pub fn place_names(&self) -> String {
        self.places
            .iter()
            .map(|p| p.name.as_str())
            .collect::<Vec<_>>()
            .join("、")
    }

    /// One-line framework outline: "B01 出发：武松出发了。；B02 酒店喝酒：…".
    /// Each beat is reduced to its title + first narration sentence so the
    /// model gets the whole story shape without the full script.
    pub fn framework_outline(&self) -> String {
        self.beats
            .iter()
            .map(|b| {
                let first = crate::rules::split_sentences(&b.narration_text)
                    .into_iter()
                    .next()
                    .unwrap_or_default();
                format!("{} {}：{}", b.id, b.title, first)
            })
            .collect::<Vec<_>>()
            .join("；")
    }
}

/// A named world item (character or place); only `name` is used.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct NamedItem {
    #[serde(default)]
    pub name: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Beat {
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub narration_text: String,
    #[serde(default)]
    pub choices: BeatChoices,
    #[serde(default)]
    pub next_beat_id: Option<String>,
    #[serde(default)]
    pub audio_file: String,
    #[serde(default)]
    pub interaction: String,
    #[serde(default)]
    pub scripted_closing: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct BeatChoices {
    #[serde(default)]
    pub age_3_4: Vec<Choice>,
    #[serde(default)]
    pub age_5_6: Vec<Choice>,
}

impl BeatChoices {
    pub fn for_age_band(&self, age_band: &str) -> &[Choice] {
        match age_band {
            "5-6" => &self.age_5_6,
            _ => &self.age_3_4,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Choice {
    pub id: String,
    pub text: String,
}
