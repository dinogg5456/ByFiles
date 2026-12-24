//! Paragraphs of DrawingML: slides, notes, diagrams and the text boxes of a workbook.
use crate::rules::Rules;
use crate::text::{Host, Para, Style, Tally};
use crate::word::Branches;
use crate::xml::{Edits, Ev, Ns, walk};
use byfiles_core::Result;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    All,
    /// Layouts and masters: placeholders only hold hints such as "Click to edit".
    NoPlaceholders,
    /// Copy of a text counted elsewhere.
    Shadow,
}

pub fn apply(src: &str, scope: Scope, rules: &Rules, tally: &mut Tally) -> Result<Edits> {
    let mut edits = Edits::default();
    let mut branches = Branches::default();
    let mut open: Vec<Para> = Vec::new();
    let mut placeholder = false;
    let mut props = String::new();
    let mut in_text = false;
    let mut in_field = false;
    walk(src, |ns, name, ev, at| {
        match (ns, name, ev) {
            (Ns::Compat, _, ev) => {
                branches.follow(name, &ev);
            }
            (_, "", ev) if in_text => {
                if let Some(p) = open.last_mut() {
                    p.feed(&ev, at);
                }
            }
            (Ns::Slides, "sp" | "graphicFrame" | "pic" | "cxnSp", Ev::Open(_)) => placeholder = false,
            (Ns::Slides, "ph", Ev::Open(_)) => placeholder = true,
            (Ns::Drawing, "p", Ev::Open(_)) => {
                open.push(Para { shadow: scope == Scope::Shadow || branches.shadow(), ..Default::default() })
            }
            (Ns::Drawing, "p", Ev::Close { .. }) => {
                if let Some(p) = open.pop()
                    && !(scope == Scope::NoPlaceholders && placeholder)
                {
                    let matches = rules.find(&p);
                    tally.add(&p, &matches, rules);
                    p.replace(&matches, rules, Style::Drawing, &mut edits);
                }
            }
            (Ns::Drawing, "r" | "br", Ev::Open(_)) => props.clear(),
            (Ns::Drawing, "rPr", Ev::Close { from }) => props = src[from..at.end].to_string(),
            // Slide numbers, dates and the like write their own text.
            (Ns::Drawing, "fld", ev) => {
                in_field = matches!(ev, Ev::Open(_));
                if let (true, Some(p)) = (in_field, open.last_mut()) {
                    p.stop();
                }
            }
            (Ns::Math, "oMath", Ev::Open(_)) => {
                if let Some(p) = open.last_mut() {
                    p.stop();
                }
            }
            (Ns::Drawing, "t", Ev::Open(tag)) if !in_field => {
                if let Some(p) = open.last_mut() {
                    p.open(&tag, at, true, Host { props: props.clone(), ..Default::default() });
                    in_text = true;
                }
            }
            (Ns::Drawing, "t", Ev::Close { .. }) => in_text = false,
            (Ns::Drawing, "br", Ev::Close { from }) => {
                if let Some(p) = open.last_mut() {
                    let prefix = src[from + 1..].split_once("br").map(|x| x.0.to_string()).unwrap_or_default();
                    p.element('\n', from..at.end, Host { prefix, props: props.clone(), ..Default::default() });
                }
            }
            _ => {}
        }
        Ok(())
    })?;
    Ok(edits)
}
