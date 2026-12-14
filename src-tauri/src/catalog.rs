//! The bundled model catalog (`assets/catalog.json`), compiled into the binary.

use serde::{Deserialize, Serialize};

#[derive(Deserialize, Clone)]
pub struct Catalog {
    pub tiers: Vec<Tier>,
}

#[derive(Deserialize, Clone)]
pub struct Tier {
    pub id: u8,
    pub name: String,
    #[allow(dead_code)]
    pub backend: String,
    pub ctx: u32,
    pub gpu_layers: i32,
    pub slots: u32,
    pub models: Vec<Model>,
}

#[derive(Deserialize, Clone)]
pub struct Model {
    pub id: String,
    pub params: String,
    pub quant: String,
    pub file: String,
    pub size_gb: f32,
    /// Hugging Face repo, e.g. `unsloth/Qwen3.5-4B-GGUF`. Empty means the entry
    /// is not downloadable yet.
    pub repo: String,
    /// SHA-256 of the GGUF. Empty means the entry is not downloadable: the
    /// downloader refuses anything it cannot verify.
    pub sha256: String,
    /// What the model is for, e.g. `chat`, `think`, `code`, `vision`, `tools`.
    #[serde(default)]
    pub caps: Vec<String>,
    /// The one pick NanoMind suggests for this tier.
    #[serde(default)]
    pub recommended: bool,
}

/// What the model panel renders: catalog data plus whether the file is here.
#[derive(Serialize, Clone, Debug)]
pub struct Entry {
    pub tier: u8,
    pub tier_name: String,
    /// Tier plan the engine uses for every model in this tier.
    pub ctx: u32,
    pub gpu_layers: i32,
    pub slots: u32,
    pub id: String,
    pub params: String,
    pub quant: String,
    pub file: String,
    pub size_gb: f32,
    pub repo: String,
    pub verified: bool,
    pub installed: bool,
    pub installed_gb: Option<f32>,
    pub caps: Vec<String>,
    pub recommended: bool,
}

impl Catalog {
    pub fn load() -> Self {
        serde_json::from_str(include_str!("../../assets/catalog.json"))
            .expect("assets/catalog.json is not valid JSON")
    }

    pub fn tier(&self, id: u8) -> Option<&Tier> {
        self.tiers.iter().find(|t| t.id == id)
    }

    pub fn model(&self, id: &str) -> Option<&Model> {
        self.tiers
            .iter()
            .flat_map(|tier| tier.models.iter())
            .find(|model| model.id == id)
    }

    /// Smallest tier that lists this model. One id can appear in several tiers
    /// (`qwen3.5-9b` is T2 and T3), and the smallest is the machine it is for.
    /// `None` means the id is not in the catalog at all (an Ollama blob or a
    /// local file), which the caller must treat as "no tier opinion".
    pub fn best_tier_for(&self, id: &str) -> Option<u8> {
        self.tiers
            .iter()
            .filter(|tier| tier.models.iter().any(|model| model.id == id))
            .map(|tier| tier.id)
            .min()
    }

    pub fn entries(&self) -> Vec<Entry> {
        let mut entries = Vec::new();
        for tier in &self.tiers {
            for model in &tier.models {
                let installed_gb = crate::models::installed_size(model)
                    .map(|bytes| bytes as f32 / 1_073_741_824.0);
                entries.push(Entry {
                    tier: tier.id,
                    tier_name: tier.name.clone(),
                    ctx: tier.ctx,
                    gpu_layers: tier.gpu_layers,
                    slots: tier.slots,
                    id: model.id.clone(),
                    params: model.params.clone(),
                    quant: model.quant.clone(),
                    file: model.file.clone(),
                    size_gb: model.size_gb,
                    repo: model.repo.clone(),
                    verified: !model.repo.trim().is_empty() && model.sha256.trim().len() == 64,
                    installed: installed_gb.is_some(),
                    installed_gb,
                    caps: model.caps.clone(),
                    recommended: model.recommended,
                });
            }
        }
        entries
    }
}
