use super::probe::Stream;
use std::ffi::OsString;

/// Builder for FFmpeg arguments: nothing goes through a shell.
#[derive(Default, Clone, PartialEq)]
pub struct Args(pub Vec<OsString>);

impl Args {
    pub fn push(&mut self, arg: impl Into<OsString>) -> &mut Self {
        self.0.push(arg.into());
        self
    }

    /// Fixed arguments separated by spaces. Never for values from the user or the file.
    pub fn add(&mut self, args: &'static str) -> &mut Self {
        self.0.extend(args.split_whitespace().map(OsString::from));
        self
    }

    pub fn map(&mut self, stream: &Stream) -> &mut Self {
        self.push("-map").push(format!("0:{}", stream.index))
    }

    pub fn metadata(&mut self, strip: bool) -> &mut Self {
        if strip { self.add("-map_metadata -1 -map_chapters -1") } else { self }
    }
}
