mod folder;
mod path;
mod rar;
#[cfg(test)]
mod security_tests;
mod sevenz;
mod stage;
mod tarball;
mod zipfile;

use byfiles_core::{
    ConvertError, ConvertJob, Engine, EngineStatus, Fidelity, JobCtx, OutputPlan, Result, Route, format_by_id,
};
use stage::{Limits, Stage};
use std::fs;
use std::path::PathBuf;

const READABLE: [&str; 5] = ["zip", "7z", "tar", "targz", "rar"];
const WRITABLE: [&str; 5] = ["zip", "7z", "tar", "targz", "folder"];

pub struct ArchiveEngine;

impl Engine for ArchiveEngine {
    fn id(&self) -> &'static str {
        "archives"
    }

    fn routes(&self) -> Vec<Route> {
        let pairs = READABLE.iter().flat_map(|from| WRITABLE.iter().map(move |to| (*from, *to)));
        pairs.filter(|(from, to)| from != to).map(|(from, to)| Route::new(from, to, Fidelity::High)).collect()
    }

    fn status(&self) -> EngineStatus {
        EngineStatus {
            id: self.id().into(),
            label: "ByFiles Archives".into(),
            available: true,
            detail: env!("CARGO_PKG_VERSION").into(),
        }
    }

    fn convert(&self, job: &ConvertJob, ctx: &JobCtx) -> Result<Vec<PathBuf>> {
        crate::guard(|| convert(job, ctx, Limits::default()))
    }
}

fn convert(job: &ConvertJob, ctx: &JobCtx, limits: Limits) -> Result<Vec<PathBuf>> {
    if !READABLE.contains(&job.from) || !WRITABLE.contains(&job.to) || job.from == job.to {
        return Err(ConvertError::Unsupported(format!("{} -> {}", job.from, job.to)));
    }
    ctx.check()?;
    ctx.progress(0.0, "reading");
    let input_size = fs::metadata(&job.input)?.len();
    if input_size == 0 {
        return Err(ConvertError::InvalidInput("the file is empty".into()));
    }
    let password = job.options.password.as_deref().filter(|p| !p.is_empty());

    let mut plan = OutputPlan::new(&job.output_dir)?;
    // Entries are unpacked to numbered files, so names inside the archive never reach the disk
    // before they are validated, and nothing large stays in memory.
    let blobs = plan.staging().join("entries");
    fs::create_dir(&blobs)?;
    let mut stage = Stage::new(blobs, input_size, limits, ctx);
    match job.from {
        "zip" => zipfile::read(&job.input, password, &mut stage)?,
        "7z" => sevenz::read(&job.input, password, &mut stage)?,
        "rar" => rar::read(&job.input, password, &mut stage)?,
        "tar" => tarball::read(&job.input, false, &mut stage)?,
        _ => tarball::read(&job.input, true, &mut stage)?,
    }
    let entries = stage.finish()?;

    ctx.check()?;
    ctx.progress(0.5, "writing");
    let extension = format_by_id(job.to).and_then(|f| f.extensions.first()).copied().unwrap_or("");
    let out = plan.file_for(&job.input, "", extension);
    let progress = stage::WriteProgress::new(ctx, &entries);
    match job.to {
        "zip" => zipfile::write(&out, &entries, &progress)?,
        "7z" => sevenz::write(&out, &entries, &progress)?,
        "tar" => tarball::write(&out, false, &entries, &progress)?,
        "targz" => tarball::write(&out, true, &entries, &progress)?,
        _ => folder::write(&out, entries, &progress)?,
    }
    ctx.check()?;
    let done = plan.commit()?;
    ctx.progress(1.0, "writing");
    Ok(done)
}
