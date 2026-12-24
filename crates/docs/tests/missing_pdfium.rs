//! In a file of its own: Pdfium is bound once per process.
mod common;
use byfiles_core::*;
use byfiles_docs::DocsConfig;

#[test]
fn without_pdfium_only_pdf_routes_fail() {
    let d = common::dir();
    let pdf = d.path().join("a.pdf");
    common::make_pdf(&pdf, &["Hola"]);
    let cfg = DocsConfig { pdfium_dll: d.path().join("no.dll") };
    let engine = byfiles_docs::engines(cfg.clone()).into_iter().find(|e| e.id() == "docsNative").unwrap();
    let r = engine.convert(&common::job(&pdf, "txt", d.path()), &JobCtx::silent());
    assert!(matches!(r, Err(ConvertError::EngineUnavailable(_))), "{r:?}");
    let r = byfiles_docs::render_preview(&cfg, &pdf, 1, 100, None);
    assert!(matches!(r, Err(ConvertError::EngineUnavailable(_))));
    let md = common::write(d.path(), "a.md", common::MD);
    assert!(engine.convert(&common::job(&md, "docx", d.path()), &JobCtx::silent()).is_ok());
}
