use super::html;
use crate::model::Doc;
use pulldown_cmark::{Event, MetadataBlockKind, Options, Parser, Tag, TagEnd};

/// Goes through HTML, which Markdown may contain anyway, so both share one reader.
pub fn read(text: &str, o: &html::Options) -> Doc {
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS;
    let mut in_meta = false;
    let mut title = None;
    let events: Vec<Event> = Parser::new_ext(text, options)
        .filter_map(|e| match e {
            Event::Start(Tag::MetadataBlock(MetadataBlockKind::YamlStyle)) => {
                in_meta = true;
                None
            }
            Event::End(TagEnd::MetadataBlock(_)) => {
                in_meta = false;
                None
            }
            Event::Text(t) if in_meta => {
                title = t
                    .lines()
                    .find_map(|l| l.strip_prefix("title:"))
                    .map(|t| t.trim().trim_matches(['"', '\'']).to_string());
                None
            }
            // The reader drops form controls, so draw the box as text.
            Event::TaskListMarker(done) => Some(Event::Text(if done { "☑ " } else { "☐ " }.into())),
            e => Some(e),
        })
        .collect();
    let mut page = String::new();
    render(events, &mut page);
    let mut doc = html::read(&page, o);
    doc.title = title.filter(|t: &String| !t.is_empty());
    doc
}

fn render(events: Vec<Event>, out: &mut String) {
    pulldown_cmark::html::push_html(out, events.into_iter());
}
