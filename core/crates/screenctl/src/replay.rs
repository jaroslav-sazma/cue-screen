use std::time::{Duration, Instant};

use cue_rfb::{Decoder, Framebuffer, MessageKind, MessageSplitter};

use crate::args::ReplayOptions;
use crate::login::Failure;
use crate::recording::Recording;

pub fn run(options: &ReplayOptions) -> Result<(), Failure> {
    let recording = Recording::read(&options.file)
        .map_err(|e| Failure::Io("could not read the recording", e))?;
    if recording.truncated > 0 {
        eprintln!(
            "screenctl: the recording ends with {} bytes of an entry cut short; replaying what \
             precedes them.",
            recording.truncated
        );
    }
    let bytes: usize = recording.entries.iter().map(|(_, b)| b.len()).sum();
    let span = recording
        .entries
        .last()
        .map_or(Duration::ZERO, |(at, _)| *at);
    println!(
        "{} messages, {:.2} MB, recorded over {:.1} s, framebuffer {}×{} at the start.",
        recording.entries.len(),
        bytes as f64 / 1e6,
        span.as_secs_f64(),
        recording.width,
        recording.height
    );
    let mut best = Duration::MAX;
    for round in 1..=options.times {
        let outcome = decode(&recording)?;
        let seconds = outcome.busy.as_secs_f64();
        let stats = outcome.stats;
        let mut times = outcome.per_message;
        times.sort_unstable();
        let at = |p: usize| times.get((times.len().max(1) - 1) * p / 100).copied();
        println!(
            "Round {round}: {:.1} ms; {:.0} MB/s of messages, {:.1} Mpx/s, {:.0} updates/s; \
             {} updates, {} rectangles, {:.1} Mpx, {} tiles; per message p50 {} p99 {} max {}; \
             {:.1}× real time",
            seconds * 1e3,
            bytes as f64 / 1e6 / seconds,
            stats.pixels as f64 / 1e6 / seconds,
            stats.updates as f64 / seconds,
            stats.updates,
            stats.rectangles,
            stats.pixels as f64 / 1e6,
            stats.tiles,
            micros(at(50)),
            micros(at(99)),
            micros(times.last().copied()),
            span.as_secs_f64() / seconds,
        );
        best = best.min(outcome.busy);
    }
    if options.times > 1 {
        println!(
            "Best: {:.1} ms, {:.0} MB/s.",
            best.as_secs_f64() * 1e3,
            bytes as f64 / 1e6 / best.as_secs_f64()
        );
    }
    Ok(())
}

struct Outcome {
    busy: Duration,
    per_message: Vec<Duration>,
    stats: cue_rfb::DecodeStats,
}

fn decode(recording: &Recording) -> Result<Outcome, Failure> {
    let mut splitter = MessageSplitter::new();
    let mut decoder = Decoder::new();
    let mut framebuffer = Framebuffer::new(recording.width, recording.height)?;
    let mut per_message = Vec::with_capacity(recording.entries.len());
    let mut busy = Duration::ZERO;
    let mut pending = Vec::new();
    for (_, bytes) in &recording.entries {
        pending.extend_from_slice(bytes);
        let started = Instant::now();
        let mut used_total = 0;
        while let Some((message, used)) = splitter.next(&pending[used_total..])? {
            used_total += used;
            let before = Instant::now();
            decoder.apply(&message, &mut framebuffer)?;
            while decoder.poll_event().is_some() {}
            if message.kind() != MessageKind::UpdateEnd {
                per_message.push(before.elapsed());
            }
        }
        pending.drain(..used_total);
        busy += started.elapsed();
        framebuffer.take_dirty();
    }
    Ok(Outcome {
        busy,
        per_message,
        stats: decoder.stats(),
    })
}

fn micros(value: Option<Duration>) -> String {
    value.map_or_else(
        || "–".to_owned(),
        |d| format!("{:.0} µs", d.as_secs_f64() * 1e6),
    )
}
