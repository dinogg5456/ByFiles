use crate::{ConvertError, ConvertJob, Engine, EngineStatus, JobCtx, Result, Route};
use std::path::PathBuf;
use std::sync::Arc;

/// Engines in priority order: for a given route the first available one wins.
#[derive(Default, Clone)]
pub struct Registry {
    engines: Vec<Arc<dyn Engine>>,
}

impl Registry {
    pub fn add(&mut self, engine: Arc<dyn Engine>) {
        self.engines.push(engine);
    }

    pub fn status(&self) -> Vec<EngineStatus> {
        self.engines.iter().map(|e| e.status()).collect()
    }

    /// Routes that work on this machine now, one per (from, to).
    pub fn routes(&self) -> Vec<Route> {
        let mut out: Vec<Route> = Vec::new();
        for e in self.engines.iter().filter(|e| e.status().available) {
            for r in e.routes() {
                if !out.iter().any(|o| o.from == r.from && o.to == r.to) {
                    out.push(r);
                }
            }
        }
        out
    }

    pub fn convert(&self, job: &ConvertJob, ctx: &JobCtx) -> Result<Vec<PathBuf>> {
        let mut last = ConvertError::Unsupported(format!("{} -> {}", job.from, job.to));
        for e in &self.engines {
            if !e.routes().iter().any(|r| r.from == job.from && r.to == job.to) {
                continue;
            }
            ctx.check()?;
            match e.convert(job, ctx) {
                Err(err @ ConvertError::EngineUnavailable(_)) => last = err,
                other => return other,
            }
        }
        Err(last)
    }
}
