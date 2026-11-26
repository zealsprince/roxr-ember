//! The renderer's side of rox's frame mapping, written from rox's renderers
//! guide (`docs/03-implementation/11-renderers.md`, "The mapping" and
//! "Writing a frame"). rox makes one block per session: a 4096-byte header,
//! then two slots, each a 64-byte slot header and the frame's RGBA8 pixels.
//! A frame goes to slot `n % 2` with its counter odd while it's written and
//! even once it's whole, and an `f <n> <slot>` line on stdout announces it.
//!
//! Nothing is shared with rox but the block: no lock, no reply. The header is
//! checked against the size rox gave in the environment before anything is
//! written, so a block of another shape is refused here.

use std::sync::atomic::{Ordering, fence};

pub const MAGIC: [u8; 4] = *b"RXF1";
pub const VERSION: u32 = 1;
pub const SLOTS: u32 = 2;

/// The layout's page, the same on every platform whatever the OS page is.
const PAGE: usize = 4096;
const HEADER_BYTES: usize = PAGE;
const SLOT_HEADER: usize = 64;

/// Byte offsets inside a slot.
const SEQ: usize = 0;
const STAMP_NS: usize = 8;
const SLOT_WIDTH: usize = 16;
const SLOT_HEIGHT: usize = 20;

/// The sizes rox's guide derives from width and height.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    pub width: u32,
    pub height: u32,
}

impl Layout {
    pub fn stride(&self) -> usize {
        self.width as usize * 4
    }

    pub fn pixel_bytes(&self) -> usize {
        self.stride() * self.height as usize
    }

    /// `64 + stride * height`, rounded up to the page.
    pub fn slot_bytes(&self) -> usize {
        (SLOT_HEADER + self.pixel_bytes()).div_ceil(PAGE) * PAGE
    }

    pub fn block_bytes(&self) -> usize {
        HEADER_BYTES + SLOTS as usize * self.slot_bytes()
    }

    fn slot_offset(&self, slot: u32) -> usize {
        HEADER_BYTES + slot as usize * self.slot_bytes()
    }

    /// Whether a header says exactly this layout.
    pub fn matches(&self, header: &[u8]) -> bool {
        let u32_at = |at: usize| u32::from_le_bytes(header[at..at + 4].try_into().unwrap());
        let u64_at = |at: usize| u64::from_le_bytes(header[at..at + 8].try_into().unwrap());

        header.len() >= 32
            && header[0..4] == MAGIC
            && u32_at(4) == VERSION
            && u32_at(8) == self.width
            && u32_at(12) == self.height
            && u32_at(16) as usize == self.stride()
            && u32_at(20) == SLOTS
            && u64_at(24) == self.slot_bytes() as u64
    }
}

/// A read-write view of the block rox lent this process.
pub struct Writer {
    base: *mut u8,
    layout: Layout,
}

impl Writer {
    /// Maps the block and checks its header. The only writer of the block
    /// is this process, and only through this value.
    pub fn open(handle: u64, layout: Layout) -> Result<Writer, String> {
        let base = os::map(handle, layout.block_bytes())?;
        Writer::checked(base, layout)
    }

    /// Maps the block at `fd`, the way [`Writer::open`] maps the one rox
    /// lent as `ROX_FRAMES_FD`, and checks its header.
    #[cfg(unix)]
    pub fn open_fd(fd: i32, layout: Layout) -> Result<Writer, String> {
        let base = os::map_fd(fd, layout.block_bytes())?;
        Writer::checked(base, layout)
    }

    fn checked(base: *mut u8, layout: Layout) -> Result<Writer, String> {
        let writer = Writer { base, layout };

        // SAFETY: the view is block_bytes long, past the header.
        let header = unsafe { std::slice::from_raw_parts(base, 32) };
        if !layout.matches(header) {
            return Err(format!(
                "the frame block's header isn't the one for {}x{}",
                layout.width, layout.height
            ));
        }

        Ok(writer)
    }

    /// Writes frame `n` into slot `n % 2` at the mapping's own size and
    /// returns the slot. `draw` fills the pixels: `stride * height` bytes,
    /// top row first, no row padding.
    pub fn frame(&mut self, n: u64, draw: impl FnOnce(&mut [u8])) -> u32 {
        let Layout { width, height } = self.layout;
        self.frame_at(n, width, height, draw)
    }

    /// Writes frame `n` drawn at `width` by `height`, which a renderer that
    /// resizes draws at once rox has told it a size: the slot's size words
    /// say it, and `draw` fills `width * 4 * height` bytes from the slot's
    /// start, rows packed at that width. The rest of the slot is left as it
    /// was. A size past the mapping's is held to it, since rox refuses one.
    pub fn frame_at(
        &mut self,
        n: u64,
        width: u32,
        height: u32,
        draw: impl FnOnce(&mut [u8]),
    ) -> u32 {
        let width = width.clamp(1, self.layout.width);
        let height = height.clamp(1, self.layout.height);
        let bytes = width as usize * 4 * height as usize;

        let slot = (n % 2) as u32;
        let at = self.layout.slot_offset(slot);
        let writing = n.wrapping_mul(2).wrapping_add(1);

        // SAFETY: every offset is inside the slot by the layout's
        // arithmetic, `bytes` is at most the layout's own pixel bytes, and
        // the slot starts 4096-aligned, so the u64 and u32 stores are
        // aligned.
        unsafe {
            let slot_base = self.base.add(at);
            store_u64(slot_base.add(SEQ), writing);

            // The odd counter is visible before any pixel.
            fence(Ordering::Release);

            store_u32(slot_base.add(SLOT_WIDTH), width);
            store_u32(slot_base.add(SLOT_HEIGHT), height);
            draw(std::slice::from_raw_parts_mut(
                slot_base.add(SLOT_HEADER),
                bytes,
            ));
            store_u64(slot_base.add(STAMP_NS), clock_ns());

            // Every pixel is visible before the even counter.
            fence(Ordering::Release);
            store_u64(slot_base.add(SEQ), writing.wrapping_add(1));
        }

        slot
    }

    /// The mapping's size: the most a frame can be.
    pub fn layout(&self) -> Layout {
        self.layout
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        os::unmap(self.base, self.layout.block_bytes());
    }
}

/// The line that announces frame `n` in `slot`, newline included.
pub fn announce(n: u64, slot: u32) -> String {
    format!("f {n} {slot}\n")
}

/// The line that announces frame `n`, drawn into the whole of rox's GPU
/// texture.
pub fn announce_texture(n: u64) -> String {
    format!("t {n}\n")
}

/// The line that announces frame `n`, drawn into the top-left `width` by
/// `height` of rox's GPU texture. A renderer that resizes names the size on
/// every frame, since rox can't read one off GPU memory.
pub fn announce_texture_sized(n: u64, width: u32, height: u32) -> String {
    format!("t {n} {width} {height}\n")
}

unsafe fn store_u64(at: *mut u8, value: u64) {
    // SAFETY: the caller's alignment and bounds.
    unsafe { at.cast::<u64>().write_volatile(value.to_le()) }
}

unsafe fn store_u32(at: *mut u8, value: u32) {
    // SAFETY: the caller's alignment and bounds.
    unsafe { at.cast::<u32>().write_volatile(value.to_le()) }
}

/// `CLOCK_MONOTONIC` on Unix, the system clock since the Unix epoch on
/// Windows, as the guide asks. rox only uses it for latency figures.
fn clock_ns() -> u64 {
    #[cfg(unix)]
    {
        let mut now = libc::timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };

        // SAFETY: clock_gettime writes one timespec we own.
        if unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut now) } != 0 {
            return 0;
        }
        (now.tv_sec as u64)
            .saturating_mul(1_000_000_000)
            .saturating_add(now.tv_nsec as u64)
    }

    #[cfg(windows)]
    {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos() as u64)
    }
}

/// The block is fd 3 on Unix, named by `ROX_FRAMES_FD`. hello's handle is 0.
#[cfg(unix)]
mod os {
    pub fn map(_handle: u64, len: usize) -> Result<*mut u8, String> {
        let fd: i32 = std::env::var("ROX_FRAMES_FD")
            .ok()
            .and_then(|v| v.parse().ok())
            .ok_or("ROX_FRAMES_FD isn't set to a number")?;
        map_fd(fd, len)
    }

    pub fn map_fd(fd: i32, len: usize) -> Result<*mut u8, String> {
        // rox sealed the block's size, but a block shorter than the layout
        // would fault on the first write past its end, so check.
        // SAFETY: fstat writes one stat we own.
        let mut stat: libc::stat = unsafe { std::mem::zeroed() };
        if unsafe { libc::fstat(fd, &mut stat) } != 0 {
            return Err(format!("fstat: {}", std::io::Error::last_os_error()));
        }
        if (stat.st_size as u64) < len as u64 {
            return Err(format!(
                "the frame block is {} bytes, the layout needs {len}",
                stat.st_size
            ));
        }

        // SAFETY: a fresh shared mapping of an fd rox lent this process.
        let base = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                len,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED,
                fd,
                0,
            )
        };
        if base == libc::MAP_FAILED {
            return Err(format!("mmap: {}", std::io::Error::last_os_error()));
        }

        Ok(base.cast())
    }

    pub fn unmap(base: *mut u8, len: usize) {
        // SAFETY: the mapping `map` made, unmapped once.
        unsafe { libc::munmap(base.cast(), len) };
    }
}

/// The block is a section rox duplicated into this process, its handle
/// value in hello. Written from the guide, never compiled.
#[cfg(windows)]
mod os {
    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::System::Memory::{
        FILE_MAP_READ, FILE_MAP_WRITE, MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile, UnmapViewOfFile,
    };

    pub fn map(handle: u64, len: usize) -> Result<*mut u8, String> {
        // SAFETY: a view of the section rox lent, for the block's length.
        let view = unsafe {
            MapViewOfFile(
                handle as usize as HANDLE,
                FILE_MAP_READ | FILE_MAP_WRITE,
                0,
                0,
                len,
            )
        };
        if view.Value.is_null() {
            return Err(format!(
                "MapViewOfFile: {}",
                std::io::Error::last_os_error()
            ));
        }

        Ok(view.Value.cast())
    }

    pub fn unmap(base: *mut u8, _len: usize) {
        // SAFETY: the view `map` made, unmapped once.
        unsafe {
            UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS { Value: base.cast() });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_layout_matches_the_guide_at_720p() {
        let layout = Layout {
            width: 1280,
            height: 720,
        };

        assert_eq!(layout.stride(), 5_120);
        assert_eq!(layout.pixel_bytes(), 3_686_400);
        assert_eq!(layout.slot_bytes(), 3_690_496);
        assert_eq!(layout.block_bytes(), 7_385_088);
    }

    #[test]
    fn a_header_of_another_size_is_refused() {
        let layout = Layout {
            width: 64,
            height: 32,
        };
        let mut header = vec![0u8; 32];
        header[0..4].copy_from_slice(&MAGIC);
        header[4..8].copy_from_slice(&VERSION.to_le_bytes());
        header[8..12].copy_from_slice(&64u32.to_le_bytes());
        header[12..16].copy_from_slice(&32u32.to_le_bytes());
        header[16..20].copy_from_slice(&256u32.to_le_bytes());
        header[20..24].copy_from_slice(&SLOTS.to_le_bytes());
        header[24..32].copy_from_slice(&(layout.slot_bytes() as u64).to_le_bytes());
        assert!(layout.matches(&header));

        let taller = Layout {
            width: 64,
            height: 48,
        };
        assert!(!taller.matches(&header));
    }
}
