//! The sound card: ALSA on Linux (which PipeWire and PulseAudio serve on a desktop), waveOut on Windows.
//! `Device::write` waits until the card wants more, which paces the mixer.
pub const RATE: u32 = 48000;

#[cfg(not(windows))]
mod system {
    use super::RATE;
    use std::ffi::{c_char, c_int, c_long, c_uint, c_ulong, c_void};

    #[link(name = "asound")]
    extern "C" {
        fn snd_pcm_open(pcm: *mut *mut c_void, name: *const c_char, stream: c_int, mode: c_int) -> c_int;
        fn snd_pcm_set_params(pcm: *mut c_void, format: c_int, access: c_int, channels: c_uint, rate: c_uint, resample: c_int, latency: c_uint) -> c_int;
        fn snd_pcm_writei(pcm: *mut c_void, buffer: *const c_void, frames: c_ulong) -> c_long;
        fn snd_pcm_recover(pcm: *mut c_void, err: c_int, silent: c_int) -> c_int;
        fn snd_pcm_close(pcm: *mut c_void) -> c_int;
    }

    pub struct Device(*mut c_void);

    impl Device {
        pub fn open() -> Result<Self, &'static str> {
            let mut pcm = std::ptr::null_mut();
            // SAFETY: plain ALSA calls; the handle is owned by the returned value alone.
            unsafe {
                if snd_pcm_open(&mut pcm, c"default".as_ptr(), 0, 0) < 0 {
                    return Err("no sound device");
                }
                let d = Device(pcm);
                // S16_LE, interleaved, stereo, 40 ms.
                if snd_pcm_set_params(pcm, 2, 3, 2, RATE, 1, 40_000) < 0 {
                    return Err("sound device refused 48 kHz stereo");
                }
                Ok(d)
            }
        }
        /// Interleaved stereo frames.
        pub fn write(&mut self, pcm: &[i16]) -> Result<(), &'static str> {
            let frames = pcm.len() / 2;
            let mut done = 0;
            while done < frames {
                // SAFETY: `pcm` holds `frames` stereo frames and `done` stays below that.
                let n = unsafe { snd_pcm_writei(self.0, pcm.as_ptr().add(done * 2).cast(), (frames - done) as c_ulong) };
                if n >= 0 {
                    done += n as usize;
                } else if unsafe { snd_pcm_recover(self.0, n as c_int, 1) } < 0 {
                    return Err("sound device went away");
                }
            }
            Ok(())
        }
    }
    impl Drop for Device {
        fn drop(&mut self) {
            // SAFETY: last use of the handle.
            unsafe { snd_pcm_close(self.0) };
        }
    }
}

#[cfg(windows)]
mod system {
    use super::RATE;
    use std::ffi::c_void;

    #[repr(C, packed)]
    struct Format {
        tag: u16,
        channels: u16,
        rate: u32,
        bytes: u32,
        align: u16,
        bits: u16,
        extra: u16,
    }
    /// WAVEHDR
    #[repr(C)]
    struct Header {
        data: *mut i16,
        len: u32,
        recorded: u32,
        user: usize,
        flags: u32,
        loops: u32,
        next: *mut c_void,
        reserved: usize,
    }
    #[link(name = "winmm")]
    extern "system" {
        fn waveOutOpen(out: *mut *mut c_void, id: u32, format: *const Format, callback: usize, instance: usize, flags: u32) -> u32;
        fn waveOutPrepareHeader(out: *mut c_void, h: *mut Header, size: u32) -> u32;
        fn waveOutUnprepareHeader(out: *mut c_void, h: *mut Header, size: u32) -> u32;
        fn waveOutWrite(out: *mut c_void, h: *mut Header, size: u32) -> u32;
        fn waveOutReset(out: *mut c_void) -> u32;
        fn waveOutClose(out: *mut c_void) -> u32;
    }
    const DONE: u32 = 1;
    const SIZE: u32 = std::mem::size_of::<Header>() as u32;
    /// Blocks of 10 ms in flight.
    const QUEUE: usize = 6;

    pub struct Device {
        out: *mut c_void,
        /// Raw boxes: Windows keeps pointers to them while they play.
        blocks: Vec<(*mut Header, Vec<i16>)>,
        next: usize,
    }

    impl Device {
        pub fn open() -> Result<Self, &'static str> {
            let f = Format { tag: 1, channels: 2, rate: RATE, bytes: RATE * 4, align: 4, bits: 16, extra: 0 };
            let mut out = std::ptr::null_mut();
            // SAFETY: valid pointers for the length of the call; WAVE_MAPPER, no callback.
            if unsafe { waveOutOpen(&mut out, u32::MAX, &f, 0, 0, 0) } != 0 {
                return Err("no sound device");
            }
            Ok(Device { out, blocks: Vec::new(), next: 0 })
        }
        pub fn write(&mut self, pcm: &[i16]) -> Result<(), &'static str> {
            if self.blocks.len() < QUEUE {
                let mut data = pcm.to_vec();
                let h = Header { data: data.as_mut_ptr(), len: pcm.len() as u32 * 2, recorded: 0, user: 0, flags: 0, loops: 0, next: std::ptr::null_mut(), reserved: 0 };
                let h = Box::into_raw(Box::new(h));
                self.blocks.push((h, data));
                // SAFETY: header and samples stay put until `drop` has taken them back from Windows.
                return if unsafe { waveOutPrepareHeader(self.out, h, SIZE) | waveOutWrite(self.out, h, SIZE) } == 0 { Ok(()) } else { Err("sound device refused a block") };
            }
            let (h, data) = &mut self.blocks[self.next];
            self.next = (self.next + 1) % QUEUE;
            // SAFETY: Windows sets the flag from its own thread, hence the volatile read; once set, the block is ours.
            unsafe {
                for wait in 0.. {
                    if std::ptr::addr_of!((**h).flags).read_volatile() & DONE != 0 {
                        break;
                    }
                    if wait > 1000 {
                        return Err("sound device went away");
                    }
                    std::thread::sleep(std::time::Duration::from_millis(2));
                }
                data.copy_from_slice(pcm);
                if waveOutWrite(self.out, *h, SIZE) != 0 {
                    return Err("sound device went away");
                }
            }
            Ok(())
        }
    }
    impl Drop for Device {
        fn drop(&mut self) {
            // SAFETY: after the reset Windows holds none of the blocks, so they can be freed.
            unsafe {
                waveOutReset(self.out);
                for (h, _) in &self.blocks {
                    waveOutUnprepareHeader(self.out, *h, SIZE);
                    drop(Box::from_raw(*h));
                }
                waveOutClose(self.out);
            }
        }
    }
}
pub use system::Device;
