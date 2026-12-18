//! 图片归一化：任何格式 / 任何尺寸的图片 → 固定方画布 + 透明底 + PNG。
//!
//! 口径（防御式）：
//! - 先按 alpha 通道自动裁掉四周空白（导出图常见大片透明边），再等比缩放塞进方框；
//! - 输出永远是 size×size 的正方形：游戏侧 img 标签只给 height（按字号 em 换算）不给 width，
//!   靠图片自身宽高比撑开，方图 ⇒ 与语料默认 180 网格同形，任何分辨率都不会顶歪版面；
//! - 放大同样做（小图不会在游戏里缩成指甲盖），Lanczos3 保线稿锐度。

use std::io::Cursor;

pub struct Norm {
    pub png: Vec<u8>,
    pub src_w: u32,
    pub src_h: u32,
    pub out_w: u32,
    pub out_h: u32,
    #[allow(dead_code)]
    pub cropped: bool,
}

pub fn normalize(bytes: &[u8], size: u32) -> Result<Norm, String> {
    if bytes.is_empty() {
        return Err("文件是空的".to_string());
    }
    if bytes.len() > 96 * 1024 * 1024 {
        return Err("单张图片超过 96MB，请先压缩再添加".to_string());
    }
    // 先只读头信息拿尺寸：图片炸弹 / 超大赛璐璐在整张解码前就拦住，别把内存吃光。
    let reader = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| format!("无法识别图片格式（{}）", short_err(&e.to_string())))?;
    let (src_w, src_h) = reader
        .into_dimensions()
        .map_err(|e| format!("无法读取图片尺寸（{}）", short_err(&e.to_string())))?;
    if src_w == 0 || src_h == 0 {
        return Err("图片尺寸为 0".to_string());
    }
    if src_w.max(src_h) > 12000 {
        return Err("图片尺寸超过 12000 像素，请先缩小".to_string());
    }
    if src_w as u64 * src_h as u64 > MAX_INPUT_PIXELS {
        return Err(format!(
            "图片尺寸为 {}×{}，超过 {} 万像素，请先缩小再添加",
            src_w,
            src_h,
            MAX_INPUT_PIXELS / 10_000
        ));
    }
    let img = image::load_from_memory(bytes)
        .map_err(|e| format!("无法解码这张图片（{}）", short_err(&e.to_string())))?;
    if img.width() != src_w || img.height() != src_h {
        return Err("图片文件头中的尺寸与实际读取结果不一致".to_string());
    }

    let rgba = img.to_rgba8();

    // 透明边裁切
    let mut x0 = u32::MAX;
    let mut y0 = u32::MAX;
    let mut x1 = 0u32;
    let mut y1 = 0u32;
    let mut found = false;
    for (x, y, p) in rgba.enumerate_pixels() {
        if p[3] > 8 {
            found = true;
            if x < x0 {
                x0 = x;
            }
            if y < y0 {
                y0 = y;
            }
            if x > x1 {
                x1 = x;
            }
            if y > y1 {
                y1 = y;
            }
        }
    }
    let (cx, cy, cw, ch, cropped) = if found {
        let cw = x1 - x0 + 1;
        let ch = y1 - y0 + 1;
        (x0, y0, cw, ch, cw != src_w || ch != src_h)
    } else {
        return Err("这张图片完全透明，没有可见内容".to_string());
    };

    let crop = image::imageops::crop_imm(&rgba, cx, cy, cw, ch).to_image();

    let s = (size as f64 / cw as f64).min(size as f64 / ch as f64);
    let nw = ((cw as f64 * s).round() as u32).clamp(1, size);
    let nh = ((ch as f64 * s).round() as u32).clamp(1, size);
    let scaled = if nw != cw || nh != ch {
        image::imageops::resize(&crop, nw, nh, image::imageops::FilterType::Lanczos3)
    } else {
        crop
    };

    let mut canvas = image::RgbaImage::new(size, size);
    let ox = ((size - nw) / 2) as i64;
    let oy = ((size - nh) / 2) as i64;
    image::imageops::overlay(&mut canvas, &scaled, ox, oy);

    let mut out: Vec<u8> = Vec::new();
    canvas
        .write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png)
        .map_err(|e| format!("写入 PNG 失败（{e}）"))?;

    Ok(Norm { png: out, src_w, src_h, out_w: size, out_h: size, cropped })
}

/// 缩略图：从「这一格现在指向的图」里按矩形裁一块出来。
///
/// 大拼图必须先看头信息再决定要不要整张解码——语料里有 6962×6189 的立绘拼图，
/// 整张进内存就是 170MB 的 RGBA；超过阈值就诚实说不给预览，而不是把内存吃光。
pub struct Thumb {
    pub png: Vec<u8>,
    pub src_w: u32,
    pub src_h: u32,
    pub out_w: u32,
    pub out_h: u32,
    /// 裁出来的区域是整块同色（语料里常见的高清合成画布占位图）。
    /// 前端据此给出说明，免得用户把纯黑/纯白当成解码错误。
    pub blank: bool,
}

/// 输入图解码前的像素上限（桌面给大拼图留余量，手机收紧防 OOM）。
const MAX_INPUT_PIXELS: u64 = if cfg!(target_os = "android") {
    24_000_000
} else {
    48_000_000
};

const MAX_PREVIEW_PIXELS: u64 = if cfg!(target_os = "android") {
    24_000_000
} else {
    48_000_000
};

pub fn thumb_region(bytes: &[u8], x: i64, y: i64, w: i64, h: i64, box_px: u32) -> Result<Thumb, String> {
    if bytes.is_empty() {
        return Err("这张图片是空文件".to_string());
    }
    let reader = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| format!("无法识别图片格式（{}）", short_err(&e.to_string())))?;
    let (full_w, full_h) = reader
        .into_dimensions()
        .map_err(|e| format!("无法读取图片尺寸（{}）", short_err(&e.to_string())))?;
    if full_w == 0 || full_h == 0 {
        return Err("这张图片的尺寸为 0".to_string());
    }
    if full_w as u64 * full_h as u64 > MAX_PREVIEW_PIXELS {
        return Err(format!("原图是 {}×{} 的大拼图，预览太占内存，已跳过", full_w, full_h));
    }

    let img = image::load_from_memory(bytes)
        .map_err(|e| format!("无法解码这张图片（{}）", short_err(&e.to_string())))?
        .to_rgba8();
    let (iw, ih) = (img.width(), img.height());
    let cx64 = x.max(0);
    let cy64 = y.max(0);
    if cx64 >= iw as i64 || cy64 >= ih as i64 {
        return Err("这一格的裁剪范围超出了图片边界".to_string());
    }
    let mut cx = cx64 as u32;
    let mut cy = cy64 as u32;
    // 宽高为 0（或负数）视为「整张图」；超大值先夹到图内，避免 i64→u32 截断回绕。
    let mut cw = if w > 0 { w.min(iw as i64) as u32 } else { iw };
    let mut ch = if h > 0 { h.min(ih as i64) as u32 } else { ih };
    cw = cw.min(iw - cx).max(1);
    ch = ch.min(ih - cy).max(1);
    if cx + cw > iw { cx = iw.saturating_sub(cw); }
    if cy + ch > ih { cy = ih.saturating_sub(ch); }

    let box_px = box_px.clamp(24, 240);
    let crop = image::imageops::crop_imm(&img, cx, cy, cw, ch).to_image();
    // 整块同色：语料里 highres 的「立ち絵/顔絵」行是纯黑/纯白画布，
    // 游戏只读它的位置和尺寸，像素不会显示。这里是顺便标记，不是改图。
    let blank = crop
        .pixels()
        .next()
        .map(|first| crop.pixels().all(|p| p == first))
        .unwrap_or(false);
    let s = (box_px as f64 / cw as f64).min(box_px as f64 / ch as f64);
    let nw = ((cw as f64 * s).round() as u32).max(1);
    let nh = ((ch as f64 * s).round() as u32).max(1);
    let scaled = if nw != cw || nh != ch {
        image::imageops::resize(&crop, nw, nh, image::imageops::FilterType::Triangle)
    } else {
        crop
    };

    let mut out: Vec<u8> = Vec::new();
    scaled
        .write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png)
        .map_err(|e| format!("生成预览图失败（{e}）"))?;
    Ok(Thumb { png: out, src_w: full_w, src_h: full_h, out_w: nw, out_h: nh, blank })
}

fn short_err(s: &str) -> String {
    let s = s.replace('\n', " ");
    if s.chars().count() > 90 {
        s.chars().take(90).collect::<String>() + "…"
    } else {
        s
    }
}
