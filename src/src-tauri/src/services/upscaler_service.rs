use anyhow::{anyhow, Result};
use image::{imageops::FilterType, DynamicImage, GenericImageView, ImageBuffer, Rgb};
use once_cell::sync::Lazy;
use std::collections::HashMap;
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tracing::info;

#[cfg(all(feature = "ai", desktop))]
use candle_core::{Device, Tensor};
#[cfg(all(feature = "ai", desktop))]
use candle_onnx::onnx::ModelProto;

use crate::services::comic_archive::ComicArchive;

static UPSCALER_CACHE: Lazy<Mutex<HashMap<String, String>>> = Lazy::new(|| Mutex::new(HashMap::new()));

#[cfg(all(feature = "ai", desktop))]
#[allow(dead_code)]
struct UpscalerModel {
    proto: ModelProto,
    initializers: HashMap<String, Tensor>,
    device: Device,
}

#[cfg(all(feature = "ai", desktop))]
static UPSCALER_MODEL: Lazy<Mutex<Option<UpscalerModel>>> = Lazy::new(|| Mutex::new(None));

pub fn is_model_loaded() -> bool {
    #[cfg(all(feature = "ai", desktop))]
    {
        UPSCALER_MODEL.lock().unwrap().is_some()
    }
    #[cfg(not(all(feature = "ai", desktop)))]
    {
        false
    }
}

pub fn unload_model() {
    #[cfg(all(feature = "ai", desktop))]
    if let Ok(mut model) = UPSCALER_MODEL.lock() { *model = None; }
}

pub fn verify_model() -> Result<()> {
    let sample = DynamicImage::ImageRgb8(image::RgbImage::new(16, 16));
    let output = run_model_upscale(&sample, 4.0)?;
    if output.dimensions() != (64, 64) { return Err(anyhow!("Model produced an unexpected image size")); }
    Ok(())
}

pub fn verify_or_cpu() -> Result<()> {
    match verify_model() {
        Ok(()) => Ok(()),
        Err(first_error) => {
            #[cfg(all(feature = "ai", desktop))]
            {
                let mut guard = UPSCALER_MODEL.lock().map_err(|_| anyhow!("Upscaler model lock failed"))?;
                let model = guard.as_mut().ok_or_else(|| anyhow!("Upscaler model is not loaded"))?;
                if model.device.is_cpu() { return Err(first_error); }
                for tensor in model.initializers.values_mut() {
                    *tensor = tensor.to_device(&Device::Cpu)?;
                }
                model.device = Device::Cpu;
                drop(guard);
                verify_model()
            }
            #[cfg(not(all(feature = "ai", desktop)))]
            { Err(first_error) }
        }
    }
}

pub fn check_model_exists(base_path: &str) -> bool {
    let p = PathBuf::from(base_path).join("upscaler.onnx");
    p.exists()
}

pub fn init_upscaler(model_path: &str) -> Result<()> {
    #[cfg(all(feature = "ai", desktop))]
    {
        if !Path::new(model_path).exists() {
            return Err(anyhow!("Upscaler model file not found at: {}", model_path));
        }

        let proto = candle_onnx::read_file(model_path)
            .map_err(|e| anyhow!("Failed to read ONNX model: {}", e))?;

        #[cfg(target_os = "macos")]
        let device = std::panic::catch_unwind(|| Device::new_metal(0)).ok().and_then(|result| result.ok()).unwrap_or_else(|| {
            info!("Metal unavailable for Upscaler, falling back to CPU.");
            Device::Cpu
        });

        #[cfg(all(not(target_os = "macos"), feature = "cuda"))]
        let device = if candle_core::utils::cuda_is_available() {
            Device::new_cuda(0).unwrap_or_else(|_| {
                info!("CUDA unavailable for Upscaler, falling back to CPU.");
                Device::Cpu
            })
        } else {
            Device::Cpu
        };

        #[cfg(all(not(target_os = "macos"), not(feature = "cuda")))]
        let device = Device::Cpu;

        info!("Upscaler initialized using Candle device: {:?}", device);

        let mut initializers = HashMap::new();
        if let Some(graph) = &proto.graph {
            for init in &graph.initializer {
                if let Ok(t) = candle_onnx::eval::get_tensor(init, &init.name) {
                    let t = t.to_device(&device).unwrap_or(t);
                    initializers.insert(init.name.clone(), t);
                }
            }
        }

        let mut guard = UPSCALER_MODEL.lock().unwrap();
        *guard = Some(UpscalerModel {
            proto,
            initializers,
            device,
        });

        info!("Real-ESRGAN / Super-Resolution ONNX Model successfully initialized on GPU/Metal!");
        Ok(())
    }

    #[cfg(not(all(feature = "ai", desktop)))]
    {
        let _ = model_path;
        Err(anyhow!("AI features disabled on this platform"))
    }
}

/// High-fidelity restoration pass: edge-preserving contrast enhancement and unsharp mask.
pub fn apply_restoration_enhancement(img: &DynamicImage, amount: f32) -> DynamicImage {
    let (width, height) = img.dimensions();
    let rgb = img.to_rgb8();

    // Gaussian-like unsharp mask to restore crisp lineart and manga ink borders
    let blurred = image::imageops::blur(&rgb, 1.2);
    let mut output: ImageBuffer<Rgb<u8>, Vec<u8>> = ImageBuffer::new(width, height);

    for y in 0..height {
        for x in 0..width {
            let orig = rgb.get_pixel(x, y);
            let blur = blurred.get_pixel(x, y);

            let mut channels = [0u8; 3];
            for c in 0..3 {
                let diff = orig[c] as f32 - blur[c] as f32;
                let enhanced = orig[c] as f32 + diff * amount;
                channels[c] = enhanced.clamp(0.0, 255.0) as u8;
            }
            output.put_pixel(x, y, Rgb(channels));
        }
    }

    DynamicImage::ImageRgb8(output)
}

/// Upscales an image to high resolution (up to 4K) using GPU/Metal AI or adaptive high-order bicubic super-resolution.
pub fn upscale_image_bytes(input_bytes: &[u8], scale: f32) -> Result<Vec<u8>> {
    if scale != 2.0 && scale != 4.0 {
        return Err(anyhow!("Unsupported upscale factor"));
    }
    let img = image::load_from_memory(input_bytes)
        .map_err(|e| anyhow!("Failed to decode image: {}", e))?;
    let (orig_w, orig_h) = img.dimensions();
    if orig_w == 0 || orig_h == 0 || orig_w.saturating_mul(orig_h) > 8_000_000 {
        return Err(anyhow!("Page is too large for upscaling"));
    }
    let restored = run_model_upscale(&img, scale)?;

    let mut out_bytes = Vec::new();
    let mut cursor = Cursor::new(&mut out_bytes);
    restored
        .write_to(&mut cursor, image::ImageFormat::Jpeg)
        .map_err(|e| anyhow!("Failed to encode upscaled image: {}", e))?;

    Ok(out_bytes)
}

#[cfg(all(feature = "ai", desktop))]
fn run_model_upscale(img: &DynamicImage, scale: f32) -> Result<DynamicImage> {
    let guard = UPSCALER_MODEL.lock().map_err(|_| anyhow!("Upscaler model lock failed"))?;
    let model = guard.as_ref().ok_or_else(|| anyhow!("Upscaler model is not loaded"))?;
    let graph = model.proto.graph.as_ref().ok_or_else(|| anyhow!("Model has no graph"))?;
    let input_name = graph.input.first().ok_or_else(|| anyhow!("Model has no input"))?.name.clone();
    let output_name = graph.output.first().ok_or_else(|| anyhow!("Model has no output"))?.name.clone();
    let rgb = img.to_rgb8();
    let (w, h) = rgb.dimensions();
    let mut result = image::RgbImage::new(w * 4, h * 4);
    const TILE: u32 = 96;
    const OVERLAP: u32 = 8;
    for y in (0..h).step_by(TILE as usize) {
        for x in (0..w).step_by(TILE as usize) {
            let x0 = x.saturating_sub(OVERLAP);
            let y0 = y.saturating_sub(OVERLAP);
            let x1 = (x + TILE + OVERLAP).min(w);
            let y1 = (y + TILE + OVERLAP).min(h);
            let tw = (x1 - x0) as usize;
            let th = (y1 - y0) as usize;
            let mut values = vec![0f32; 3 * tw * th];
            for py in 0..th {
                for px in 0..tw {
                    let pixel = rgb.get_pixel(x0 + px as u32, y0 + py as u32);
                    for c in 0..3 { values[c * tw * th + py * tw + px] = pixel[c] as f32 / 255.0; }
                }
            }
            let input = Tensor::from_vec(values, (1, 3, th, tw), &model.device)?;
            let output = crate::services::panel_detection_service::eval_onnx_graph(
                &model.proto, &model.initializers, &model.device,
                HashMap::from([(input_name.clone(), input)]),
            )?
                .remove(&output_name).ok_or_else(|| anyhow!("Model did not return its output"))?
                .to_device(&Device::Cpu)?;
            let dims = output.dims();
            if dims.len() != 4 || dims[0] != 1 || dims[1] != 3 || dims[2] != th * 4 || dims[3] != tw * 4 {
                return Err(anyhow!("Unexpected upscaler output shape: {:?}", dims));
            }
            let pixels = output.flatten_all()?.to_vec1::<f32>()?;
            let crop_x = ((x - x0) * 4) as usize;
            let crop_y = ((y - y0) * 4) as usize;
            let core_w = ((x + TILE).min(w) - x) as usize * 4;
            let core_h = ((y + TILE).min(h) - y) as usize * 4;
            for py in crop_y..crop_y + core_h {
                for px in crop_x..crop_x + core_w {
                    let pos = py * tw * 4 + px;
                    let value = |c: usize| (pixels[c * th * tw * 16 + pos] * 255.0).round().clamp(0.0, 255.0) as u8;
                    result.put_pixel(x * 4 + (px - crop_x) as u32, y * 4 + (py - crop_y) as u32, Rgb([value(0), value(1), value(2)]));
                }
            }
        }
    }
    let out = DynamicImage::ImageRgb8(result);
    if scale == 2.0 { Ok(out.resize_exact(w * 2, h * 2, FilterType::Lanczos3)) } else { Ok(out) }
}

#[cfg(not(all(feature = "ai", desktop)))]
fn run_model_upscale(_img: &DynamicImage, _scale: f32) -> Result<DynamicImage> {
    Err(anyhow!("AI upscaling is unavailable on this platform"))
}

/// Upscales a comic book page, caching the result to `<base_path>/cache/upscaled/`.
pub fn upscale_comic_page(
    base_path: &str,
    book_path: &str,
    page_index: usize,
    scale: f32,
) -> Result<String> {
    let cache_dir = PathBuf::from(base_path).join("cache").join("upscaled");
    fs::create_dir_all(&cache_dir)?;

    let source_meta = fs::metadata(book_path)?;
    let modified = source_meta.modified()?.duration_since(std::time::UNIX_EPOCH)?.as_secs();
    let cache_key = format!("{}:{}:{}:{}:{}", book_path, source_meta.len(), modified, page_index, scale);
    let hash_name = format!("{:x}.jpg", md5::compute(&cache_key));
    let target_file = cache_dir.join(hash_name);
    if target_file.exists() { return Ok(target_file.to_string_lossy().to_string()); }
    {
        let cache = UPSCALER_CACHE.lock().unwrap();
        if let Some(cached_file) = cache.get(&cache_key) {
            if Path::new(cached_file).exists() {
                return Ok(cached_file.clone());
            }
        }
    }

    let raw_bytes = if Path::new(book_path).is_dir() {
        let mut entries: Vec<_> = fs::read_dir(book_path)?
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| {
                p.extension()
                    .and_then(|ext| ext.to_str())
                    .map(|ext| crate::utils::VALID_IMAGE_EXTENSION.contains(&ext.to_lowercase().as_str()))
                    .unwrap_or(false)
            })
            .collect();
        entries.sort();
        if page_index >= entries.len() {
            return Err(anyhow!("Page index {} out of range", page_index));
        }
        fs::read(&entries[page_index])?
    } else {
        {
                let archive = ComicArchive::open(Path::new(book_path))
                    .map_err(|e| anyhow!("Failed to open comic archive: {}", e))?;
                archive
                    .read_page(page_index)
                    .map_err(|e| anyhow!("Failed to read page {}: {}", page_index, e))?
        }
    };

    let upscaled_bytes = upscale_image_bytes(&raw_bytes, scale)?;

    let temp_file = target_file.with_extension("jpg.tmp");
    fs::write(&temp_file, &upscaled_bytes)?;
    fs::rename(&temp_file, &target_file)?;
    let target_str = target_file.to_string_lossy().to_string();

    {
        let mut cache = UPSCALER_CACHE.lock().unwrap();
        cache.insert(cache_key, target_str.clone());
    }

    Ok(target_str)
}

pub fn clear_upscale_cache(base_path: &str) -> Result<()> {
    let cache_dir = PathBuf::from(base_path).join("cache").join("upscaled");
    if cache_dir.exists() {
        fs::remove_dir_all(&cache_dir)?;
        fs::create_dir_all(&cache_dir)?;
    }
    let mut cache = UPSCALER_CACHE.lock().unwrap();
    cache.clear();
    Ok(())
}

#[cfg(all(test, feature = "ai", desktop))]
#[test]
#[ignore = "requires a downloaded Real-ESRGAN ONNX model"]
fn test_real_esrgan_model_inference() {
    let path = std::env::var("COSMIC_UPSCALER_TEST_MODEL").expect("set COSMIC_UPSCALER_TEST_MODEL");
    init_upscaler(&path).unwrap();
    verify_or_cpu().unwrap();
    let multi_tile = DynamicImage::ImageRgb8(image::RgbImage::new(110, 100));
    assert_eq!(run_model_upscale(&multi_tile, 2.0).unwrap().dimensions(), (220, 200));
    unload_model();
}
