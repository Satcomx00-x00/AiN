//! The speech-to-text stage that dictation and transcript share: their pipelines are
//! source (a microphone, the output in loopback) → `chunk::Chunker` → `Recognizer` → sink
//! (typed at the cursor, the transcript). Speech is recognized by a sherpa-onnx model on this
//! machine (`model`, downloaded on request) or by an AI provider's speech-to-text model.

pub mod chunk;
pub mod model;

use std::{path::Path, sync::Arc};

use tauri::{AppHandle, Manager};

use crate::{
    common::models::ModelStore,
    shell::providers::{Engine, Remote},
};

/// The speech models, their downloads and the loaded recognizer. One store, kept in Tauri's state:
/// dictation owns its settings and commands, every speech feature runs on it.
pub type SpeechModels = ModelStore<model::Model, sherpa_onnx::OfflineRecognizer>;

/// The app's speech models, once dictation registered them.
pub fn models(app: &AppHandle) -> Option<Arc<SpeechModels>> {
    app.try_state::<Arc<SpeechModels>>().map(|m| Arc::clone(&m))
}

/// Loads the recognizer of `model`, stored in `dir`.
pub fn load(model: &'static model::Model, dir: &Path) -> Result<sherpa_onnx::OfflineRecognizer, String> {
    let path = |i| Some(model.path(dir, i));
    let mut config = sherpa_onnx::OfflineRecognizerConfig::default();
    config.feat_config.sample_rate = chunk::RATE as i32;
    config.feat_config.feature_dim = 80;
    let m = &mut config.model_config;
    match model.kind {
        model::Kind::Transducer => {
            m.transducer.encoder = path(0);
            m.transducer.decoder = path(1);
            m.transducer.joiner = path(2);
        }
        model::Kind::Whisper => {
            m.whisper.encoder = path(0);
            m.whisper.decoder = path(1);
            // No language: Whisper detects it.
            m.whisper.task = Some("transcribe".into());
            m.whisper.tail_paddings = -1;
        }
        model::Kind::SenseVoice => {
            m.sense_voice.model = path(0);
            m.sense_voice.language = Some("auto".into());
            m.sense_voice.use_itn = true;
        }
        model::Kind::Moonshine => {
            m.moonshine.preprocessor = path(0);
            m.moonshine.encoder = path(1);
            m.moonshine.uncached_decoder = path(2);
            m.moonshine.cached_decoder = path(3);
        }
    }
    m.tokens = path(model.files.len() - 1);
    config.model_config.num_threads = 2;
    config.model_config.provider = Some("cpu".into());
    config.decoding_method = Some("greedy_search".into());
    sherpa_onnx::OfflineRecognizer::create(&config)
        .ok_or_else(|| "The speech model couldn't be loaded; try downloading it again".to_string())
}

fn decode(recognizer: &sherpa_onnx::OfflineRecognizer, samples: &[f32]) -> String {
    // An offline stream is single-use: one per chunk.
    let stream = recognizer.create_stream();
    stream.accept_waveform(chunk::RATE as i32, samples);
    recognizer.decode(&stream);
    stream.get_result().map(|r| r.text.trim().to_string()).unwrap_or_default()
}

/// What turns speech into text: the model on this machine, or a provider's.
pub enum Recognizer {
    Local(Arc<sherpa_onnx::OfflineRecognizer>),
    Remote(Remote),
}

impl Recognizer {
    /// Loads `engine`: the chosen speech model of `models` (loaded once and shared), or a provider's.
    pub fn open(models: &SpeechModels, engine: Engine) -> Result<Self, String> {
        match engine {
            Engine::Local => models.engine().map(Self::Local),
            Engine::Remote(remote) => Ok(Self::Remote(remote)),
        }
    }

    /// What is said in `samples`, mono at 16 kHz.
    pub fn transcribe(&self, samples: &[f32]) -> Result<String, String> {
        match self {
            Self::Local(recognizer) => Ok(decode(recognizer, samples)),
            Self::Remote(remote) => remote.transcribe(samples, chunk::RATE),
        }
    }
}
