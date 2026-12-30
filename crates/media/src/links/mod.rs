//! Videos from YouTube, TikTok and Instagram. The reading of those sites is yt-dlp's work, kept
//! apart from the app because it needs updating more often. Only what anyone can see without an
//! account: no cookies, no sign-in, and nothing that gets around a site's checks.
mod grab;
mod look;
mod site;
mod tools;

pub use grab::{LinkRequest, Target, grab};
pub use look::{Found, LinkItem, look, thumbnail};
pub use tools::LinkTools;
