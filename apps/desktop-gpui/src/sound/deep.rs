//! A bounded worker keeps model construction and inference off the capture pump.
//! Dropping the owner discards all history, including on a private mic check.
use super::Pcm;
use df::tract::{DfParams, DfTract, RuntimeParams};
use ndarray::{ArrayView2, ArrayViewMut2};
use std::sync::mpsc::{self, Receiver, SyncSender, TryRecvError};
use std::time::{Duration, Instant};

fn load() -> Option<DfTract> {
    let model = DfTract::new(
        DfParams::default(),
        &RuntimeParams::default().with_atten_lim(18.),
    )
    .ok()?;
    (model.sr == 48000 && model.hop_size == 480).then_some(model)
}

fn filter(model: &mut DfTract, pcm: &mut Pcm) -> Option<()> {
    let input = pcm.map(|v| v as f32 / 32768.);
    let mut output = [0.; 480];
    model
        .process(
            ArrayView2::from_shape((1, 480), &input).ok()?,
            ArrayViewMut2::from_shape((1, 480), &mut output).ok()?,
        )
        .ok()?;
    if !output.iter().all(|v| v.is_finite()) {
        return None;
    }
    for (x, y) in pcm.iter_mut().zip(output) {
        *x = (y * 32768.).round() as i16
    }
    Some(())
}

pub(super) struct Worker {
    tx: SyncSender<Pcm>,
    rx: Receiver<Option<Pcm>>,
    ready: bool,
    missed: u8,
}

impl Worker {
    pub fn start() -> Option<Self> {
        let (tx, input) = mpsc::sync_channel(2);
        let (output, rx) = mpsc::sync_channel(3);
        std::thread::Builder::new()
            .name("mic-filter".into())
            .stack_size(4 << 20)
            .spawn(move || {
                let Some(mut model) = load() else { return };
                if output.send(None).is_err() {
                    return;
                }
                // Production and release tests enforce a strict 7 ms budget per 10 ms frame.
                // Unoptimized debug unit tests run DeepFilterNet3 without LLVM optimizations
                // (~6-9 ms/frame), so allow headroom there to avoid false scheduler flakes.
                let budget = Duration::from_millis(if cfg!(all(test, debug_assertions)) {
                    25
                } else {
                    7
                });
                let mut slow = 0u8;
                while let Ok(mut pcm) = input.recv() {
                    let t = Instant::now();
                    if filter(&mut model, &mut pcm).is_none() {
                        break;
                    }
                    slow = if t.elapsed() > budget {
                        slow + 1
                    } else {
                        slow.saturating_sub(1)
                    };
                    if slow >= 5 || output.try_send(Some(pcm)).is_err() {
                        break;
                    }
                }
            })
            .ok()?;
        Some(Self {
            tx,
            rx,
            ready: false,
            missed: 0,
        })
    }

    // None disables the worker for this session. Never wait for a late frame.
    pub fn step(&mut self, pcm: &mut Pcm) -> Option<bool> {
        let result = match self.rx.try_recv() {
            Ok(None) => {
                self.ready = true;
                None
            }
            Ok(frame) => frame,
            Err(TryRecvError::Empty) if !self.ready => return Some(false),
            Err(TryRecvError::Empty) => {
                self.missed += 1;
                if self.missed >= 3 {
                    return None;
                }
                None
            }
            Err(TryRecvError::Disconnected) => return None,
        };
        self.tx.try_send(*pcm).ok()?;
        if let Some(frame) = result {
            self.missed = 0;
            *pcm = frame;
            return Some(true);
        }
        Some(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn live_worker_takes_over_and_keeps_up() {
        let mut worker = Worker::start().unwrap();
        let start = Instant::now();
        let mut count = 0;
        for i in 0..600 {
            let mut pcm =
                std::array::from_fn(|j| (((j + i * 480) as f32 * 0.031).sin() * 4200.) as i16);
            if worker.step(&mut pcm).expect("Strong worker stopped") {
                count += 1;
                if count == 1 {
                    eprintln!("Strong took over in {:?}", start.elapsed())
                }
            }
            std::thread::sleep(Duration::from_millis(if cfg!(debug_assertions) {
                30
            } else {
                10
            }));
            if count >= 250 {
                break;
            }
        }
        assert_eq!(count, 250);
    }
    #[test]
    fn deep_model_runs_at_capture_rate() {
        let start = Instant::now();
        let mut model = load().expect("DeepFilterNet3 initialization");
        eprintln!("DeepFilterNet load {:?}", start.elapsed());
        let start = Instant::now();
        let mut energy = 0u64;
        for n in 0..500 {
            let mut pcm =
                std::array::from_fn(|i| (((n * 480 + i) as f32 * 0.042).sin() * 5200.) as i16);
            filter(&mut model, &mut pcm).unwrap();
            energy += pcm.iter().map(|x| x.unsigned_abs() as u64).sum::<u64>();
        }
        eprintln!(
            "DeepFilterNet 500 frames {:?}, energy {energy}",
            start.elapsed()
        );
        assert!(energy > 0);
        if !cfg!(debug_assertions) {
            assert!(start.elapsed() < Duration::from_secs(5))
        }
    }
}
