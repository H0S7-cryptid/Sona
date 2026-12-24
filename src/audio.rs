use crate::speech::RATE;
use std::{cell::UnsafeCell, mem, ptr};
use windows_sys::Win32::{Foundation::HWND, Media::Audio::*};

const FRAMES: usize = RATE / 25;
const BUFFERS: usize = 12;
const HEADER_SIZE: u32 = size_of::<WAVEHDR>() as u32;
const MIC_ERROR: &str = "Проверьте доступ к микрофону";

struct Block {
    header: WAVEHDR,
    pcm: [i16; FRAMES],
}

pub struct Microphone {
    device: HWAVEIN,
    // WinMM owns queued blocks until MM_WIM_DATA or waveInReset.
    blocks: Box<[UnsafeCell<Block>; BUFFERS]>,
    next: usize,
    samples: Vec<i16>,
}

impl Microphone {
    pub fn start(window: HWND) -> Result<Self, &'static str> {
        let format = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_PCM as u16,
            nChannels: 1,
            nSamplesPerSec: RATE as u32,
            nAvgBytesPerSec: (RATE * 2) as u32,
            nBlockAlign: 2,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        let mut device = ptr::null_mut();
        unsafe {
            if waveInOpen(
                &mut device,
                WAVE_MAPPER,
                &format,
                window as usize,
                0,
                CALLBACK_WINDOW,
            ) != 0
            {
                return Err(MIC_ERROR);
            }
            let mic = Self {
                device,
                blocks: Box::new(std::array::from_fn(|_| {
                    UnsafeCell::new(Block {
                        header: WAVEHDR::default(),
                        pcm: [0; FRAMES],
                    })
                })),
                next: 0,
                samples: Vec::new(),
            };
            for block in mic.blocks.iter() {
                let block = &mut *block.get();
                block.header.lpData = block.pcm.as_mut_ptr().cast();
                block.header.dwBufferLength = (FRAMES * 2) as u32;
                let header = &raw mut block.header;
                if waveInPrepareHeader(device, header, HEADER_SIZE) != 0
                    || waveInAddBuffer(device, header, HEADER_SIZE) != 0
                {
                    return Err(MIC_ERROR);
                }
            }
            if waveInStart(device) != 0 {
                return Err(MIC_ERROR);
            }
            Ok(mic)
        }
    }

    pub fn on_data(&mut self, device: usize, address: isize) -> Result<Option<f32>, &'static str> {
        unsafe {
            let block = self.blocks[self.next].get();
            let header = &raw mut (*block).header;
            // A previous capture may still have queued notifications after reset.
            if device != self.device as usize
                || address != header as isize
                || (*header).dwFlags & WHDR_DONE == 0
            {
                return Ok(None);
            }
            let pcm = (*block).recorded();
            self.samples.extend_from_slice(pcm);
            let power: f32 = pcm.iter().map(|&s| (s as f32 / 32768.0).powi(2)).sum();
            let rms = (power / FRAMES as f32).sqrt();
            (*header).dwBytesRecorded = 0;
            if waveInAddBuffer(self.device, header, HEADER_SIZE) != 0 {
                return Err(MIC_ERROR);
            }
            self.next = (self.next + 1) % BUFFERS;
            Ok(Some((rms * 8.0).sqrt().min(1.0)))
        }
    }

    pub fn finish(mut self) -> Result<Vec<i16>, &'static str> {
        unsafe {
            if waveInReset(self.device) != 0 {
                return Err(MIC_ERROR);
            }
            // Read the tail in queue order, including the final partial buffer.
            for i in 0..BUFFERS {
                let block = &*self.blocks[(self.next + i) % BUFFERS].get();
                self.samples.extend_from_slice(block.recorded());
            }
        }
        Ok(mem::take(&mut self.samples))
    }
}

impl Block {
    fn recorded(&self) -> &[i16] {
        &self.pcm[..(self.header.dwBytesRecorded as usize / 2).min(FRAMES)]
    }
}

impl Drop for Microphone {
    fn drop(&mut self) {
        unsafe {
            waveInReset(self.device);
            for block in self.blocks.iter() {
                waveInUnprepareHeader(self.device, &raw mut (*block.get()).header, HEADER_SIZE);
            }
            waveInClose(self.device);
        }
    }
}
