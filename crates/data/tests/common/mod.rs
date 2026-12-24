#![allow(dead_code)]
use byfiles_core::{ConvertError, ConvertJob, ConvertOptions, JobCtx, Registry, Result, detect_format, format_by_id};
use std::fs;
use std::path::{Path, PathBuf};
use tempfile::TempDir;

pub struct Bench {
    pub dir: TempDir,
    registry: Registry,
}

impl Bench {
    pub fn new() -> Self {
        let mut registry = Registry::default();
        byfiles_data::engines().into_iter().for_each(|e| registry.add(e));
        // Accents and spaces in every path of every test.
        Self { dir: tempfile::Builder::new().prefix("Año nuevo ").tempdir().unwrap(), registry }
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    pub fn put(&self, name: &str, data: impl AsRef<[u8]>) -> PathBuf {
        let path = self.path(name);
        fs::write(&path, data).unwrap();
        path
    }

    pub fn out(&self) -> PathBuf {
        self.path("salida ñ")
    }

    pub fn job(&self, input: &Path, to: &str, options: ConvertOptions) -> ConvertJob {
        ConvertJob {
            input: input.into(),
            from: detect_format(input).unwrap().id,
            to: format_by_id(to).unwrap().id,
            output_dir: self.out(),
            options,
        }
    }

    pub fn run_with(&self, input: &Path, to: &str, options: ConvertOptions, ctx: &JobCtx) -> Result<Vec<PathBuf>> {
        let before = fs::read(input).ok();
        let result = self.registry.convert(&self.job(input, to, options), ctx);
        assert_eq!(before, fs::read(input).ok(), "the input changed");
        let leftovers = fs::read_dir(self.out())
            .map(|d| d.flatten().filter(|e| e.file_name().to_string_lossy().starts_with(".byfiles")).count());
        assert_eq!(leftovers.unwrap_or(0), 0, "staging left behind");
        result
    }

    pub fn run(&self, input: &Path, to: &str) -> Vec<PathBuf> {
        self.run_with(input, to, ConvertOptions::default(), &JobCtx::silent())
            .unwrap_or_else(|e| panic!("{} -> {to}: {e}", input.display()))
    }

    pub fn fail(&self, input: &Path, to: &str) -> ConvertError {
        let before = self.count();
        let error = self.run_with(input, to, ConvertOptions::default(), &JobCtx::silent()).expect_err("should fail");
        assert_eq!(self.count(), before, "a failed job left files");
        error
    }

    pub fn count(&self) -> usize {
        fs::read_dir(self.out()).map(|d| d.count()).unwrap_or(0)
    }
}

pub fn password(p: &str) -> ConvertOptions {
    ConvertOptions { password: Some(p.into()), ..Default::default() }
}
