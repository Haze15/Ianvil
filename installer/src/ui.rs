use std::sync::{Arc, Mutex};

use rootcause::prelude::*;
use serde::Serialize;
use tauri::{AppHandle, Emitter};
use tokio::sync::oneshot;

/// Link from a running installation to the window.
#[derive(Clone)]
pub struct Ui {
    app: AppHandle,
    pending: Arc<Mutex<Option<oneshot::Sender<Option<String>>>>>,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Step {
    Login,
    Certificate,
    Sign,
    Install,
    Pairing,
}

/// One thing the user can choose, in any question.
#[derive(Clone, Serialize)]
pub struct Choice {
    pub value: String,
    pub label: String,
    pub detail: String,
}

#[derive(Clone, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Question {
    Code {
        error: Option<String>,
        /// False when Apple sent no code yet, so there is none to type.
        sent: bool,
        choices: Vec<Choice>,
    },
    Team {
        choices: Vec<Choice>,
    },
    Revoke {
        choices: Vec<Choice>,
    },
}

impl Ui {
    pub fn new(app: AppHandle) -> Self {
        Ui {
            app,
            pending: Arc::default(),
        }
    }

    /// `percent` is the progress inside this step.
    pub fn step(&self, step: Step, percent: u64) {
        let _ = self.app.emit("step", (step, percent.min(100)));
    }

    pub async fn ask(&self, question: Question) -> Result<Option<String>, Report> {
        let (tx, rx) = oneshot::channel();
        *self.pending.lock().unwrap() = Some(tx);
        self.app.emit("ask", question)?;
        Ok(rx.await?)
    }

    pub fn answer(&self, value: Option<String>) {
        if let Some(tx) = self.pending.lock().unwrap().take() {
            let _ = tx.send(value);
        }
    }
}
