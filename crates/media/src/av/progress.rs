use byfiles_core::JobCtx;

/// Turns the output of `-progress` into a fraction of the job.
pub struct Progress<'a> {
    ctx: &'a JobCtx,
    duration: Option<f64>,
    span: (f32, f32),
    pending: Vec<u8>,
}

impl<'a> Progress<'a> {
    pub fn new(ctx: &'a JobCtx, duration: Option<f64>, span: (f32, f32)) -> Self {
        Self { ctx, duration, span, pending: Vec::new() }
    }

    pub fn feed(&mut self, data: &[u8]) {
        self.pending.extend_from_slice(data);
        while let Some(end) = self.pending.iter().position(|&b| b == b'\n') {
            let line: Vec<u8> = self.pending.drain(..=end).collect();
            let line = String::from_utf8_lossy(&line);
            // "N/A" until the first packet comes out.
            let time = line.trim().strip_prefix("out_time_us=").and_then(|t| t.parse::<f64>().ok());
            if let Some(micros) = time.filter(|t| *t >= 0.0) {
                let seconds = micros / 1e6;
                let done = match self.duration {
                    Some(total) if total > 0.0 => (seconds / total).min(1.0),
                    // Unknown length (some browser recordings): always forward, never finished.
                    _ => seconds / (seconds + 60.0),
                };
                let (from, to) = self.span;
                self.ctx.progress(from + (to - from) * done as f32, "converting");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[test]
    fn reads_split_lines_and_ignores_unknown_times() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        let ctx = JobCtx::new(Arc::default(), move |f, _| log.lock().unwrap().push(f));
        let mut p = Progress::new(&ctx, Some(4.0), (0.0, 1.0));
        p.feed(b"frame=1\nout_time_us=N/A\nout_time_us=10");
        p.feed(b"00000\nprogress=continue\nout_time_us=9000000\n");
        assert_eq!(*seen.lock().unwrap(), [0.25, 1.0]);
    }
}
