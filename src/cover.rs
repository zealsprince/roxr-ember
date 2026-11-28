//! The playing track's cover, read from the second block rox lends, written
//! from rox's renderers guide ("The cover mapping"). rox writes it and this
//! process only reads it: the block is mapped read-only, and on Linux rox
//! has sealed it against writes through any fd.
//!
//! The block is a 64-byte header and 256 by 256 RGBA8 pixels. rox stores an
//! odd counter, the pixels, then the next even counter, so a read takes the
//! counter, copies the pixels, and takes the counter again: the copy is one
//! whole cover only if both are the same even number.
//!
//! Working the cover's colours out takes a few milliseconds, so it happens
//! on a thread of its own and the frame loop never waits on it.

use std::sync::atomic::{Ordering, fence};
use std::sync::mpsc;

use crate::theme::{self, Hues};

pub const MAGIC: [u8; 4] = *b"RXC1";
pub const VERSION: u32 = 1;
pub const SIDE: usize = 256;

const HEADER: usize = 64;
const SEQ: usize = 16;
pub const PIXELS: usize = SIDE * SIDE * 4;
/// The header and the pixels, rounded up to the layout's 4096-byte page.
pub const BLOCK: usize = (HEADER + PIXELS).div_ceil(4096) * 4096;

/// What a read of the block found.
#[derive(Debug, PartialEq, Eq)]
pub enum Read {
    /// The counter is 0: rox hasn't written a cover.
    Empty,
    /// rox was writing, or wrote again during the copy. Read again later.
    Busy,
    /// One whole cover, with the counter it was written under.
    Whole(u64, Vec<u8>),
}

/// A read-only view of the cover block.
pub struct Mapping {
    base: *const u8,
}

impl Mapping {
    /// Maps the block from hello's `cover` and checks its header.
    pub fn open(fd: Option<i32>, handle: Option<u64>) -> Result<Mapping, String> {
        let base = os::map("cover", fd, handle, BLOCK)?;
        let mapping = Mapping { base };

        // SAFETY: the view is BLOCK bytes long, past the header.
        let header = unsafe { std::slice::from_raw_parts(base, HEADER) };
        if !header_matches(header) {
            return Err("the cover block's header isn't RXC1 at 256x256".into());
        }

        Ok(mapping)
    }

    pub fn read(&self) -> Read {
        // SAFETY: SEQ and the pixels are inside the BLOCK-byte view, and
        // the counter is 8-aligned on a page-aligned map.
        unsafe {
            let seq = self.base.add(SEQ).cast::<u64>();
            let before = u64::from_le(seq.read_volatile());
            if before == 0 {
                return Read::Empty;
            }
            if before % 2 == 1 {
                return Read::Busy;
            }

            // The pixels are read after the counter, and the second read of
            // the counter after the pixels.
            fence(Ordering::Acquire);
            let pixels = std::slice::from_raw_parts(self.base.add(HEADER), PIXELS).to_vec();
            fence(Ordering::Acquire);

            if u64::from_le(seq.read_volatile()) != before {
                return Read::Busy;
            }
            Read::Whole(before, pixels)
        }
    }
}

impl Drop for Mapping {
    fn drop(&mut self) {
        os::unmap(self.base, BLOCK);
    }
}

fn header_matches(header: &[u8]) -> bool {
    let u32_at = |at: usize| u32::from_le_bytes(header[at..at + 4].try_into().unwrap());

    header.len() >= HEADER
        && header[0..4] == MAGIC
        && u32_at(4) == VERSION
        && u32_at(8) == SIDE as u32
        && u32_at(12) == SIDE as u32
}

/// The cover's side of the main loop: the mapping, whether a `cover` line
/// is waiting to be read, and the thread that works out the hues.
pub struct Covers {
    mapping: Mapping,
    /// A `cover` line named a counter that hasn't been read whole yet.
    pending: bool,
    /// The counter of the last cover sent to the worker, 0 for none.
    last: u64,
    work: mpsc::Sender<(u64, Vec<u8>)>,
    done: mpsc::Receiver<(u64, Option<Hues>, u64)>,
    /// The newest cover's pixels as a seed, 0 for none.
    print: u64,
}

impl Covers {
    pub fn new(mapping: Mapping) -> Covers {
        let (work, jobs) = mpsc::channel::<(u64, Vec<u8>)>();
        let (results, done) = mpsc::channel();

        std::thread::spawn(move || {
            while let Ok(mut job) = jobs.recv() {
                // Only the newest cover matters when several queued up.
                while let Ok(newer) = jobs.try_recv() {
                    job = newer;
                }

                let (seq, pixels) = job;
                let print = crate::auto::fingerprint(&pixels);
                if results
                    .send((seq, theme::cover_hues(&pixels), print))
                    .is_err()
                {
                    return;
                }
            }
        });

        Covers {
            mapping,
            pending: false,
            last: 0,
            work,
            done,
            print: 0,
        }
    }

    /// The newest whole cover's pixels as Auto's seed, 0 with no cover.
    pub fn fingerprint(&self) -> u64 {
        self.print
    }

    /// A `cover` line came: a counter, or `None` for no cover. Returns the
    /// theme's cover when the line settles it at once.
    pub fn line(&mut self, seq: Option<u64>) -> Option<Option<Hues>> {
        match seq {
            Some(_) => {
                self.pending = true;
                None
            }
            None => {
                self.pending = false;
                self.last = 0;
                self.print = 0;
                Some(None)
            }
        }
    }

    /// Reads a waiting cover if it's whole and hands it to the worker, and
    /// returns the hues of one the worker finished, if any. Called once a
    /// frame: a busy read is tried again next frame.
    pub fn poll(&mut self) -> Option<Option<Hues>> {
        if self.pending {
            match self.mapping.read() {
                Read::Whole(seq, pixels) => {
                    self.pending = false;
                    if seq != self.last {
                        self.last = seq;
                        let _ = self.work.send((seq, pixels));
                    }
                }
                Read::Empty => {
                    self.pending = false;
                    self.last = 0;
                    self.print = 0;
                    return Some(None);
                }
                Read::Busy => {}
            }
        }

        // A result for a cover that's since been replaced, or taken away
        // by a `null`, is dropped.
        let mut newest = None;
        while let Ok((seq, hues, print)) = self.done.try_recv() {
            if seq == self.last {
                newest = Some(hues);
                self.print = print;
            }
        }
        newest
    }
}

/// The block is the fd hello names on Unix. The spectrum's block is mapped
/// the same way, so `what` names which one a failure is about.
#[cfg(unix)]
pub(crate) mod os {
    pub fn map(
        what: &str,
        fd: Option<i32>,
        _handle: Option<u64>,
        len: usize,
    ) -> Result<*const u8, String> {
        let fd = fd.ok_or(format!("hello's {what} has no fd"))?;

        // SAFETY: fstat writes one stat we own.
        let mut stat: libc::stat = unsafe { std::mem::zeroed() };
        if unsafe { libc::fstat(fd, &mut stat) } != 0 {
            return Err(format!("{what} fstat: {}", std::io::Error::last_os_error()));
        }
        if (stat.st_size as u64) < len as u64 {
            return Err(format!(
                "the {what} block is {} bytes, the layout needs {len}",
                stat.st_size
            ));
        }

        // Read-only: rox sealed the block against writes, and this process
        // has no business writing it.
        // SAFETY: a fresh shared read-only mapping of an fd rox lent.
        let base = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                len,
                libc::PROT_READ,
                libc::MAP_SHARED,
                fd,
                0,
            )
        };
        if base == libc::MAP_FAILED {
            return Err(format!("{what} mmap: {}", std::io::Error::last_os_error()));
        }

        Ok(base.cast_const().cast())
    }

    pub fn unmap(base: *const u8, len: usize) {
        // SAFETY: the mapping `map` made, unmapped once.
        unsafe { libc::munmap(base.cast_mut().cast(), len) };
    }
}

/// The block is a section rox duplicated in with map read alone, its handle
/// value in hello's `cover.handle`. Written from the guide, never compiled.
#[cfg(windows)]
pub(crate) mod os {
    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::System::Memory::{
        FILE_MAP_READ, MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile, UnmapViewOfFile,
    };

    pub fn map(
        what: &str,
        _fd: Option<i32>,
        handle: Option<u64>,
        len: usize,
    ) -> Result<*const u8, String> {
        let handle = handle.ok_or(format!("hello's {what} has no handle"))?;

        // SAFETY: a read-only view of the section rox lent.
        let view = unsafe { MapViewOfFile(handle as usize as HANDLE, FILE_MAP_READ, 0, 0, len) };
        if view.Value.is_null() {
            return Err(format!(
                "{what} MapViewOfFile: {}",
                std::io::Error::last_os_error()
            ));
        }

        Ok(view.Value.cast_const().cast())
    }

    pub fn unmap(base: *const u8, _len: usize) {
        // SAFETY: the view `map` made, unmapped once.
        unsafe {
            UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS {
                Value: base.cast_mut().cast(),
            });
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    /// A block laid out the way rox makes it, in a memfd this test writes.
    fn block() -> (i32, *mut u8) {
        // SAFETY: a fresh memfd, sized and mapped here, owned by the test.
        unsafe {
            let fd = libc::memfd_create(c"ember-cover-test".as_ptr(), 0);
            assert!(fd >= 0);
            assert_eq!(libc::ftruncate(fd, BLOCK as libc::off_t), 0);
            let base = libc::mmap(
                std::ptr::null_mut(),
                BLOCK,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED,
                fd,
                0,
            );
            assert_ne!(base, libc::MAP_FAILED);

            let base = base.cast::<u8>();
            let header = std::slice::from_raw_parts_mut(base, HEADER);
            header[0..4].copy_from_slice(&MAGIC);
            header[4..8].copy_from_slice(&VERSION.to_le_bytes());
            header[8..12].copy_from_slice(&256u32.to_le_bytes());
            header[12..16].copy_from_slice(&256u32.to_le_bytes());
            (fd, base)
        }
    }

    fn set_seq(base: *mut u8, seq: u64) {
        // SAFETY: inside the test's own block.
        unsafe { base.add(SEQ).cast::<u64>().write_volatile(seq.to_le()) }
    }

    #[test]
    fn the_block_is_the_guides_size() {
        assert_eq!(BLOCK, 266_240);
    }

    #[test]
    fn a_read_takes_only_a_whole_cover() {
        let (fd, base) = block();
        let mapping = Mapping::open(Some(fd), None).unwrap();
        assert_eq!(mapping.read(), Read::Empty);

        set_seq(base, 1);
        assert_eq!(mapping.read(), Read::Busy);

        // SAFETY: inside the test's own block.
        unsafe { base.add(HEADER).write_bytes(200, PIXELS) };
        set_seq(base, 2);
        match mapping.read() {
            Read::Whole(2, pixels) => assert!(pixels.iter().all(|&b| b == 200)),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_cover_line_brings_its_hues_and_null_takes_them_away() {
        let (fd, base) = block();
        let mut covers = Covers::new(Mapping::open(Some(fd), None).unwrap());

        // A blue square, written the way rox writes one.
        set_seq(base, 1);
        // SAFETY: inside the test's own block.
        let pixels = unsafe { std::slice::from_raw_parts_mut(base.add(HEADER), PIXELS) };
        for pixel in pixels.as_chunks_mut::<4>().0 {
            pixel.copy_from_slice(&[30, 70, 220, 255]);
        }
        set_seq(base, 2);

        assert_eq!(covers.line(Some(2)), None);
        let mut hues = None;
        for _ in 0..500 {
            if let Some(found) = covers.poll() {
                hues = found;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let hues = hues.expect("no hues from the blue cover");
        assert!(hues.strength > 0.99, "{hues:?}");

        assert_eq!(covers.line(None), Some(None));
        assert_eq!(covers.poll(), None);
    }

    #[test]
    fn a_block_of_another_shape_is_refused() {
        let (fd, base) = block();
        // SAFETY: inside the test's own block.
        unsafe { base.add(8).cast::<u32>().write_volatile(128u32.to_le()) };
        assert!(Mapping::open(Some(fd), None).is_err());
    }
}
