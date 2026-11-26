//! The music's spectrum, read from the block rox lends a renderer granted
//! it, written from rox's renderers guide ("The spectrum"). rox writes it and
//! this process only reads it: the block is mapped read-only, and on Linux
//! rox has sealed it against writes through any fd.
//!
//! The block is one 4096-byte page: a 128-byte header, then the rows. Ember
//! reads the log row alone, 128 bins evenly spaced in pitch from 20 Hz to
//! 20 kHz, each 0..1 in the pool's -66 to -12 dB window, straight from each
//! FFT with no smoothing. rox stores an odd counter, the rows, then the next
//! even counter, so a read takes the counter, copies, and takes the counter
//! again: the copy is one whole write only if both are the same even number.
//!
//! There's no line on the wire for it. rox writes it about 61 times a second
//! on its own clock, so the main loop reads it once a step whatever the
//! canvas does.

use std::sync::atomic::{Ordering, fence};

pub const MAGIC: [u8; 4] = *b"RXS1";
/// The block's length, and the most a reader may assume of it.
pub const BYTES: usize = 4096;

/// The log row's bins and its edges in Hz, as layout version 1 fixes them.
pub const LOG_BINS: usize = 128;
pub const LOG_LOW_HZ: f32 = 20.0;
pub const LOG_HIGH_HZ: f32 = 20_000.0;

/// The dB window the values are in: 0 at the floor, 1 at the top.
pub const FLOOR_DB: f32 = -66.0;
pub const MAX_DB: f32 = -12.0;

/// Header offsets, from the guide's table.
mod header {
    pub const VERSION: usize = 4;
    pub const SEQ: usize = 8;
    pub const STAMP_NS: usize = 16;
    pub const FLAGS: usize = 24;
    pub const SAMPLE_RATE: usize = 28;
    pub const LOG_BINS: usize = 36;
    pub const LOG_LOW_HZ: usize = 40;
    pub const LOG_HIGH_HZ: usize = 44;
    pub const LOG_AT: usize = 64;
}

/// Bit 0 of the flags: music is playing.
const PLAYING: u32 = 1;

/// How many times a read tries before it gives up for this step. A write
/// takes rox tens of microseconds every 16 ms, so the second try nearly
/// always finds a whole one.
const ATTEMPTS: usize = 4;

/// Log bin `i`'s lower edge in Hz, for `i` from 0 to [`LOG_BINS`].
pub fn edge(i: usize) -> f32 {
    LOG_LOW_HZ * (LOG_HIGH_HZ / LOG_LOW_HZ).powf(i as f32 / LOG_BINS as f32)
}

/// The log bin `hz` lands in: `floor(128 * ln(f / 20) / ln(1000))`, held
/// inside the row.
pub fn bin_of(hz: f32) -> usize {
    let at =
        LOG_BINS as f32 * (hz.max(LOG_LOW_HZ) / LOG_LOW_HZ).ln() / (LOG_HIGH_HZ / LOG_LOW_HZ).ln();
    (at.floor().max(0.0) as usize).min(LOG_BINS - 1)
}

/// A value in the dB window as decibels against a full-scale sine.
pub fn db(value: f32) -> f32 {
    FLOOR_DB + (MAX_DB - FLOOR_DB) * value
}

/// One whole write, as Ember keeps it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Snapshot {
    /// The even counter it was written under, 0 for nothing read yet.
    pub seq: u64,
    /// rox's `CLOCK_MONOTONIC` when the write finished, in nanoseconds.
    pub stamp_ns: u64,
    /// The header's playing bit.
    pub playing: bool,
    pub sample_rate: u32,
    pub log: [f32; LOG_BINS],
}

impl Default for Snapshot {
    fn default() -> Snapshot {
        Snapshot {
            seq: 0,
            stamp_ns: 0,
            playing: false,
            sample_rate: 0,
            log: [0.0; LOG_BINS],
        }
    }
}

/// What a read found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Read {
    /// The snapshot is one whole write, at this counter.
    Whole(u64),
    /// rox was writing on every try. The snapshot is as it was.
    Torn,
    /// The counter is 0: nothing has been written.
    Empty,
}

/// What the read protocol needs of a block: its counter, and a copy of
/// what the counter guards.
trait Block {
    fn seq(&self) -> u64;
    fn copy(&self, into: &mut Snapshot);
}

/// The guide's three steps, tried up to [`ATTEMPTS`] times. Only a whole
/// write reaches `into`: a torn copy goes into a scratch snapshot first.
fn read_from(block: &impl Block, into: &mut Snapshot) -> Read {
    for _ in 0..ATTEMPTS {
        let before = block.seq();
        if before == 0 {
            return Read::Empty;
        }
        if before % 2 == 1 {
            std::hint::spin_loop();
            continue;
        }

        // The rows are read after the first counter and before the second.
        fence(Ordering::Acquire);
        let mut copy = *into;
        block.copy(&mut copy);
        fence(Ordering::Acquire);

        if block.seq() != before {
            std::hint::spin_loop();
            continue;
        }

        copy.seq = before;
        *into = copy;
        return Read::Whole(before);
    }

    Read::Torn
}

/// A read-only view of the spectrum block.
pub struct Mapping {
    base: *const u8,
    log_at: usize,
}

impl Mapping {
    /// Maps the block from hello's `spectrum` and checks its header: the
    /// magic, a version of 1 or later, and a log row of the shape Ember's
    /// slices are worked out for, inside the page.
    pub fn open(fd: Option<i32>, handle: Option<u64>) -> Result<Mapping, String> {
        let base = crate::cover::os::map("spectrum", fd, handle, BYTES)?;

        // SAFETY: the view is BYTES long, which holds the header. rox writes
        // the counter and the fields after it, never the layout fields.
        let (magic, version, bins, low, high, log_at) = unsafe {
            (
                base.cast::<[u8; 4]>().read_volatile(),
                load_u32(base, header::VERSION),
                load_u32(base, header::LOG_BINS),
                f32::from_bits(load_u32(base, header::LOG_LOW_HZ)),
                f32::from_bits(load_u32(base, header::LOG_HIGH_HZ)),
                load_u32(base, header::LOG_AT) as usize,
            )
        };

        let fits = log_at >= 128 && log_at % 4 == 0 && log_at + LOG_BINS * 4 <= BYTES;
        let shaped = bins as usize == LOG_BINS
            && (low - LOG_LOW_HZ).abs() < 1e-3
            && (high - LOG_HIGH_HZ).abs() < 0.5;
        if magic != MAGIC || version < 1 || !fits || !shaped {
            crate::cover::os::unmap(base, BYTES);
            return Err(format!(
                "the spectrum block isn't RXS1 with 128 log bins from 20 Hz to 20 kHz (version {version}, {bins} bins, {low}-{high} Hz, at {log_at})"
            ));
        }

        Ok(Mapping { base, log_at })
    }

    /// One whole write into `into`, or what kept it from being one.
    pub fn read(&self, into: &mut Snapshot) -> Read {
        read_from(self, into)
    }
}

impl Block for Mapping {
    fn seq(&self) -> u64 {
        // SAFETY: the counter is inside the view and 8-aligned on a
        // page-aligned map.
        unsafe { u64::from_le(self.base.add(header::SEQ).cast::<u64>().read_volatile()) }
    }

    fn copy(&self, into: &mut Snapshot) {
        // SAFETY: every field is inside the BYTES-long view, aligned to its
        // size: the header's by the layout, the row's by the check in open.
        unsafe {
            into.stamp_ns = u64::from_le(
                self.base
                    .add(header::STAMP_NS)
                    .cast::<u64>()
                    .read_volatile(),
            );
            into.playing = load_u32(self.base, header::FLAGS) & PLAYING != 0;
            into.sample_rate = load_u32(self.base, header::SAMPLE_RATE);
            for (i, value) in into.log.iter_mut().enumerate() {
                *value = f32::from_bits(load_u32(self.base, self.log_at + i * 4));
            }
        }
    }
}

impl Drop for Mapping {
    fn drop(&mut self) {
        crate::cover::os::unmap(self.base, BYTES);
    }
}

/// # Safety
///
/// `base + at` is inside a live mapping and 4-aligned.
unsafe fn load_u32(base: *const u8, at: usize) -> u32 {
    // SAFETY: the caller's contract.
    unsafe { u32::from_le(base.add(at).cast::<u32>().read_volatile()) }
}

/// `CLOCK_MONOTONIC` in nanoseconds, the clock rox stamps a write with, so
/// the age of a write can be told. None where there's no such clock.
#[cfg(unix)]
pub fn clock_ns() -> Option<u64> {
    let mut now = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: clock_gettime writes one timespec we own.
    if unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut now) } != 0 {
        return None;
    }
    Some(now.tv_sec as u64 * 1_000_000_000 + now.tv_nsec as u64)
}

#[cfg(not(unix))]
pub fn clock_ns() -> Option<u64> {
    None
}

/// The main loop's side of the block: the mapping, the newest whole write,
/// and counts for the timing line.
pub struct Spectrum {
    mapping: Mapping,
    snapshot: Snapshot,
    /// Steps that read, and of those, how many found a write they hadn't
    /// seen, and how many found rox writing on every try.
    pub reads: u64,
    pub fresh: u64,
    pub torn: u64,
    /// The summed age of the fresh writes when read, in seconds.
    pub age: f64,
}

impl Spectrum {
    pub fn new(mapping: Mapping) -> Spectrum {
        Spectrum {
            mapping,
            snapshot: Snapshot::default(),
            reads: 0,
            fresh: 0,
            torn: 0,
            age: 0.0,
        }
    }

    /// Reads the block once and returns the newest whole write and how old
    /// it is in seconds, where the clock says. A torn read holds the last.
    pub fn step(&mut self) -> (Snapshot, Option<f32>) {
        let last = self.snapshot.seq;
        let read = self.mapping.read(&mut self.snapshot);
        self.reads += 1;

        let age = clock_ns()
            .filter(|_| self.snapshot.stamp_ns > 0)
            .map(|now| now.saturating_sub(self.snapshot.stamp_ns) as f32 * 1e-9);
        match read {
            Read::Whole(seq) if seq != last => {
                self.fresh += 1;
                self.age += f64::from(age.unwrap_or(0.0));
            }
            Read::Torn => self.torn += 1,
            _ => {}
        }

        (self.snapshot, age)
    }

    /// Clears the counts, for the next span of the timing line.
    pub fn reset_counts(&mut self) {
        self.reads = 0;
        self.fresh = 0;
        self.torn = 0;
        self.age = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};

    use super::*;

    #[test]
    fn the_bins_are_the_guides() {
        // The guide's table: bin, from, to.
        for (bin, from, to) in [
            (0, 20.0, 21.1),
            (16, 47.4, 50.1),
            (32, 112.5, 118.7),
            (48, 266.7, 281.5),
            (64, 632.5, 667.5),
            (72, 973.9, 1027.9),
            (96, 3556.6, 3753.8),
            (112, 8433.9, 8901.6),
            (127, 18949.3, 20000.0),
        ] {
            assert!(
                (edge(bin) - from).abs() < 0.1,
                "bin {bin} from {}",
                edge(bin)
            );
            assert!(
                (edge(bin + 1) - to).abs() < 0.1,
                "bin {bin} to {}",
                edge(bin + 1)
            );
            let centre = (edge(bin) * edge(bin + 1)).sqrt();
            assert_eq!(bin_of(centre), bin);
        }

        // The guide's own example: a tone at 100 Hz peaks in bin 29.
        assert_eq!(bin_of(100.0), 29);
        assert_eq!(bin_of(5.0), 0);
        assert_eq!(bin_of(30_000.0), LOG_BINS - 1);
        assert!((db(0.5) + 39.0).abs() < 1e-4);
    }

    /// A block whose counter follows a script, one value a load, and whose
    /// copy fills the row with how many copies came before.
    struct Scripted {
        seqs: RefCell<Vec<u64>>,
        copies: Cell<u32>,
    }

    impl Scripted {
        fn new(seqs: &[u64]) -> Scripted {
            Scripted {
                seqs: RefCell::new(seqs.iter().rev().copied().collect()),
                copies: Cell::new(0),
            }
        }
    }

    impl Block for Scripted {
        fn seq(&self) -> u64 {
            self.seqs.borrow_mut().pop().expect("the script ran out")
        }

        fn copy(&self, into: &mut Snapshot) {
            self.copies.set(self.copies.get() + 1);
            into.log = [self.copies.get() as f32; LOG_BINS];
            into.playing = true;
        }
    }

    #[test]
    fn a_torn_read_is_tried_again() {
        // The counter moves during the first copy: that copy is thrown away
        // and the second, under an unmoving 6, is kept.
        let block = Scripted::new(&[4, 6, 6, 6]);
        let mut snapshot = Snapshot::default();

        assert_eq!(read_from(&block, &mut snapshot), Read::Whole(6));
        assert_eq!(block.copies.get(), 2);
        assert_eq!(snapshot.log[0], 2.0);
        assert_eq!(snapshot.seq, 6);
    }

    #[test]
    fn an_odd_counter_is_skipped_without_a_copy() {
        let block = Scripted::new(&[7, 7, 8, 8]);
        let mut snapshot = Snapshot::default();

        assert_eq!(read_from(&block, &mut snapshot), Read::Whole(8));
        assert_eq!(block.copies.get(), 1);
    }

    #[test]
    fn rox_writing_on_every_try_leaves_the_last_whole_write() {
        let block = Scripted::new(&[3, 5, 6, 8, 9, 11]);
        let mut snapshot = Snapshot {
            seq: 2,
            log: [0.25; LOG_BINS],
            ..Snapshot::default()
        };

        assert_eq!(read_from(&block, &mut snapshot), Read::Torn);
        assert_eq!(snapshot.seq, 2);
        assert_eq!(snapshot.log[0], 0.25);
    }

    #[test]
    fn a_counter_of_zero_is_nothing_written() {
        let block = Scripted::new(&[0]);
        assert_eq!(read_from(&block, &mut Snapshot::default()), Read::Empty);
        assert_eq!(block.copies.get(), 0);
    }

    /// A block laid out the way the guide gives it, in a memfd this test
    /// writes.
    #[cfg(target_os = "linux")]
    fn block() -> (i32, *mut u8) {
        // SAFETY: a fresh memfd, sized and mapped here, owned by the test.
        unsafe {
            let fd = libc::memfd_create(c"ember-spectrum-test".as_ptr(), 0);
            assert!(fd >= 0);
            assert_eq!(libc::ftruncate(fd, BYTES as libc::off_t), 0);
            let base = libc::mmap(
                std::ptr::null_mut(),
                BYTES,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED,
                fd,
                0,
            );
            assert_ne!(base, libc::MAP_FAILED);

            let base = base.cast::<u8>();
            let put = |at: usize, value: u32| base.add(at).cast::<u32>().write(value.to_le());
            base.copy_from(MAGIC.as_ptr(), 4);
            put(header::VERSION, 1);
            put(header::LOG_BINS, LOG_BINS as u32);
            put(header::LOG_LOW_HZ, LOG_LOW_HZ.to_bits());
            put(header::LOG_HIGH_HZ, LOG_HIGH_HZ.to_bits());
            put(header::LOG_AT, 128);
            (fd, base)
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_whole_write_is_read_from_the_block() {
        let (fd, base) = block();
        let mapping = Mapping::open(Some(fd), None).unwrap();
        let mut snapshot = Snapshot::default();
        assert_eq!(mapping.read(&mut snapshot), Read::Empty);

        // SAFETY: inside the test's own block.
        unsafe {
            base.add(header::SEQ).cast::<u64>().write(3u64.to_le());
            for i in 0..LOG_BINS {
                base.add(128 + i * 4)
                    .cast::<u32>()
                    .write((i as f32 / 128.0).to_bits().to_le());
            }
            base.add(header::FLAGS).cast::<u32>().write(1u32.to_le());
            base.add(header::SAMPLE_RATE)
                .cast::<u32>()
                .write(48_000u32.to_le());
        }
        assert_eq!(mapping.read(&mut snapshot), Read::Torn);

        // SAFETY: as above.
        unsafe { base.add(header::SEQ).cast::<u64>().write(4u64.to_le()) };
        assert_eq!(mapping.read(&mut snapshot), Read::Whole(4));
        assert!(snapshot.playing);
        assert_eq!(snapshot.sample_rate, 48_000);
        assert_eq!(snapshot.log[64], 0.5);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_block_of_another_shape_is_refused() {
        let (fd, base) = block();
        // SAFETY: inside the test's own block.
        unsafe {
            base.add(header::LOG_BINS)
                .cast::<u32>()
                .write(64u32.to_le())
        };
        assert!(Mapping::open(Some(fd), None).is_err());

        let (fd, base) = block();
        // SAFETY: as above.
        unsafe { base.write(b'X') };
        assert!(Mapping::open(Some(fd), None).is_err());
    }
}
