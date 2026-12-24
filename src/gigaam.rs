use crate::speech::RATE;
use ort::{
    session::{InMemorySession, Session},
    value::Tensor,
};
use rustfft::{num_complex::Complex32, Fft, FftPlanner};
use std::{
    env,
    os::windows::ffi::OsStrExt,
    sync::{Arc, OnceLock},
};
use windows_sys::{
    core::{s, w},
    Win32::System::LibraryLoader::{
        GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR,
        LOAD_LIBRARY_SEARCH_SYSTEM32,
    },
};

const VOCAB: &str = include_str!("../assets/models/v4_ctc_e2e_vocab.txt");
const LOAD_ERROR: &str = "Не удалось загрузить модель";
const ASR_ERROR: &str = "Ошибка распознавания";

// ORT uses the embedded FlatBuffer directly, including its weight tensors.
#[repr(align(64))]
struct Aligned<T: ?Sized>(T);
static MODEL: &Aligned<[u8]> = &Aligned(*include_bytes!("../assets/models/gigaam-v4-ctc-int8.ort"));

fn init_runtime() -> Option<()> {
    let runtime = env::current_exe()
        .ok()?
        .with_file_name("runtime")
        .join("onnxruntime.dll");
    unsafe {
        // Resolve the installed runtime and its VC++ dependencies beside the executable.
        // A standalone copy of Sona.exe can still use the Windows runtime.
        let module = if runtime.is_file() {
            let path: Vec<u16> = runtime.as_os_str().encode_wide().chain([0]).collect();
            LoadLibraryExW(
                path.as_ptr(),
                std::ptr::null_mut(),
                LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
            )
        } else {
            LoadLibraryExW(
                w!("onnxruntime.dll"),
                std::ptr::null_mut(),
                LOAD_LIBRARY_SEARCH_SYSTEM32,
            )
        };
        if module.is_null() {
            return None;
        }
        let symbol = GetProcAddress(module, s!("OrtGetApiBase"))?;
        let get_api_base: unsafe extern "system" fn() -> *const ort::sys::OrtApiBase =
            std::mem::transmute(symbol);
        let base = get_api_base().as_ref()?;
        let api = (base.GetApi)(ort::sys::ORT_API_VERSION).as_ref()?;
        ort::set_api(api.clone()).then_some(())?;
        ort::init().with_telemetry(false).commit();
        Some(())
    }
}

// GigaAM v4 CTC takes 64 log-mel bands, 20 ms windows and a 10 ms hop.
const WINDOW: usize = 320;
const STEP: usize = 160;
const BANDS: usize = 64;

struct Features {
    fft: Arc<dyn Fft<f32>>,
    hann: [f32; WINDOW],
    filters: [Vec<(usize, f32)>; BANDS],
}

impl Features {
    fn new() -> Self {
        let hann = std::array::from_fn(|i| {
            0.5 - 0.5 * (i as f32 * std::f32::consts::TAU / WINDOW as f32).cos()
        });
        let points: [f32; BANDS + 2] = std::array::from_fn(|i| {
            let frac = i as f32 / (BANDS + 1) as f32;
            700.0 * ((1.0 + (RATE / 2) as f32 / 700.0).powf(frac) - 1.0)
        });
        let filters = std::array::from_fn(|i| {
            let (lo, mid, hi) = (points[i], points[i + 1], points[i + 2]);
            (0..=WINDOW / 2)
                .filter_map(|bin| {
                    let hz = (bin * RATE / WINDOW) as f32;
                    let weight = ((hz - lo) / (mid - lo)).min((hi - hz) / (hi - mid));
                    (weight > 0.0).then_some((bin, weight))
                })
                .collect()
        });
        Self {
            fft: FftPlanner::new().plan_fft_forward(WINDOW),
            hann,
            filters,
        }
    }

    fn extract(&self, pcm: &[f32]) -> Vec<f32> {
        let frames = pcm.windows(WINDOW).step_by(STEP);
        let count = frames.len();
        let mut data = vec![0.0; count * BANDS];
        let mut scratch = vec![Complex32::default(); self.fft.get_inplace_scratch_len()];
        for (t, frame) in frames.enumerate() {
            let mut bins: [Complex32; WINDOW] =
                std::array::from_fn(|i| Complex32::new(frame[i] * self.hann[i], 0.0));
            self.fft.process_with_scratch(&mut bins, &mut scratch);
            for (i, filter) in self.filters.iter().enumerate() {
                let power: f32 = filter.iter().map(|&(k, w)| w * bins[k].norm_sqr()).sum();
                data[i * count + t] = power.clamp(1e-9, 1e9).ln();
            }
        }
        data
    }
}

pub struct GigaAm {
    session: InMemorySession<'static>,
    features: Features,
    labels: Vec<char>,
}

impl GigaAm {
    pub fn load() -> Result<Self, &'static str> {
        static RUNTIME: OnceLock<Option<()>> = OnceLock::new();
        RUNTIME
            .get_or_init(init_runtime)
            .ok_or("Нужен ONNX Runtime 1.17+")?;
        let threads = std::thread::available_parallelism().map_or(4, |n| n.get().min(6));
        let session = Session::builder()
            .map_err(|_| LOAD_ERROR)?
            .with_intra_threads(threads)
            .map_err(|_| LOAD_ERROR)?
            .with_intra_op_spinning(false)
            .map_err(|_| LOAD_ERROR)?
            .with_prepacking(false)
            .map_err(|_| LOAD_ERROR)?
            .commit_from_memory_directly(&MODEL.0)
            .map_err(|_| LOAD_ERROR)?;
        // One character per token. The last row is the CTC blank.
        let labels = VOCAB
            .lines()
            .filter_map(|line| line.chars().next())
            .collect();
        Ok(Self {
            session,
            features: Features::new(),
            labels,
        })
    }

    pub fn recognize(&mut self, pcm: &[f32]) -> Result<String, &'static str> {
        let data = self.features.extract(pcm);
        let steps = data.len() / BANDS;
        let frames = Tensor::from_array(([1, BANDS, steps], data)).map_err(|_| ASR_ERROR)?;
        let length = Tensor::from_array(([1], vec![steps as i64])).map_err(|_| ASR_ERROR)?;
        let out = self
            .session
            .run(ort::inputs!["features"=>frames, "feature_lengths"=>length])
            .map_err(|_| ASR_ERROR)?;
        let (shape, probs) = out
            .get("e2e_log_probs")
            .ok_or(ASR_ERROR)?
            .try_extract_tensor::<f32>()
            .map_err(|_| ASR_ERROR)?;
        if shape.len() != 3 || shape[0] != 1 || shape[2] != self.labels.len() as i64 {
            return Err(ASR_ERROR);
        }
        Ok(decode(probs, &self.labels))
    }
}

fn decode(probs: &[f32], labels: &[char]) -> String {
    let blank = labels.len() - 1;
    let mut prev = blank;
    let mut result = String::new();
    for frame in probs.chunks_exact(labels.len()) {
        let best = frame
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .unwrap()
            .0;
        // A blank between the same two characters preserves a double letter.
        if best != blank && best != prev {
            let ch = labels[best];
            result.push(if ch == '▁' { ' ' } else { ch });
        }
        prev = best;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ctc_collapses_runs_and_preserves_double_letters() {
        let labels = ['▁', 'с', 'а', '!', '<'];
        let mut probs = Vec::new();
        for token in [0, 1, 1, 4, 1, 2, 2, 0, 2, 3, 4] {
            let mut frame = [0.0; 5];
            frame[token] = 1.0;
            probs.extend(frame);
        }
        assert_eq!(decode(&probs, &labels), " сса а!");
    }
}
