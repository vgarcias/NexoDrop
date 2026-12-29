//! Ajustes, equipos conocidos e historial: tres archivos JSON locales.

use crate::{
    device_identity::{clean_name, computer_name},
    i18n,
};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::{
    collections::HashMap,
    io,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Duplicates {
    Ask,
    Rename,
    Replace,
    Skip,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Confirm {
    Always,
    /// Sin preguntar a equipos ya aceptados antes, reconocidos por su certificado.
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    System,
    Light,
    Dark,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Código de `i18n::languages`.
    pub language: String,
    pub device_name: String,
    pub download_dir: PathBuf,
    pub confirm: Confirm,
    pub duplicates: Duplicates,
    pub discover_on_start: bool,
    pub theme: Theme,
    /// Tamaño máximo por envío recibido, en GB. 0 = sin límite.
    pub max_gb: u64,
    /// Tamaño del búfer de lectura y envío, en KB (64 a 4096). Solo en el archivo.
    pub buffer_kb: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: i18n::DEFAULT.into(),
            device_name: computer_name(),
            download_dir: PathBuf::new(),
            confirm: Confirm::Always,
            duplicates: Duplicates::Ask,
            discover_on_start: true,
            theme: Theme::System,
            max_gb: 0,
            buffer_kb: 256,
        }
    }
}

impl Settings {
    pub fn cleaned(mut self, default_dir: &Path) -> Self {
        self.device_name = clean_name(&self.device_name, &computer_name());
        if !self.download_dir.is_absolute() {
            self.download_dir = default_dir.into();
        }
        if !i18n::is_known(&self.language) {
            self.language = i18n::DEFAULT.into();
        }
        self.buffer_kb = self.buffer_kb.clamp(64, 4096);
        self
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub when: u64,
    pub sent: bool,
    pub peer: String,
    pub title: String,
    /// Cuántos elementos más iban con el del título.
    #[serde(default)]
    pub more: usize,
    pub files: usize,
    pub bytes: u64,
    pub state: String,
}

pub struct Store {
    dir: PathBuf,
}

const HISTORY_MAX: usize = 100;

impl Store {
    pub fn new(dir: PathBuf) -> io::Result<Self> {
        std::fs::create_dir_all(&dir)?;
        Ok(Self { dir })
    }

    fn read<T: DeserializeOwned + Default>(&self, name: &str) -> T {
        std::fs::read(self.dir.join(name))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    /// Escribe al lado y renombra: un corte de luz no deja un archivo a medias.
    fn write<T: Serialize>(&self, name: &str, value: &T) -> io::Result<()> {
        let tmp = self.dir.join(format!("{name}.tmp"));
        std::fs::write(&tmp, serde_json::to_vec_pretty(value)?)?;
        std::fs::rename(tmp, self.dir.join(name))
    }

    pub fn settings(&self) -> Settings {
        self.read("settings.json")
    }
    pub fn save_settings(&self, s: &Settings) -> io::Result<()> {
        self.write("settings.json", s)
    }
    /// Huella → nombre de los equipos aceptados alguna vez.
    pub fn known(&self) -> HashMap<String, String> {
        self.read("known.json")
    }
    pub fn save_known(&self, k: &HashMap<String, String>) -> io::Result<()> {
        self.write("known.json", k)
    }
    pub fn history(&self) -> Vec<HistoryEntry> {
        self.read("history.json")
    }
    pub fn add_history(&self, entry: HistoryEntry) -> io::Result<()> {
        let mut all = self.history();
        all.insert(0, entry);
        all.truncate(HISTORY_MAX);
        self.write("history.json", &all)
    }
    pub fn clear_history(&self) -> io::Result<()> {
        self.write("history.json", &Vec::<HistoryEntry>::new())
    }
}
