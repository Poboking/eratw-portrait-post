//! 立绘邮差 · Tauri 宿主：游戏根发现、图片读取、导入 / 撤销命令。
//!
//! 所有重活（解码、缩放、改表、写盘）都在 spawn_blocking 里跑，主线程只做 IPC 回包，
//! 避免 8K 图片解码时窗口假死。

mod engine;
mod imaging;

use serde::Serialize;
use std::path::{Path, PathBuf};
use tauri::Manager;

#[derive(Serialize, Clone)]
pub struct Candidate {
    pub path: String,
    pub label: String,
    pub valid: bool,
}

#[derive(Serialize, Clone)]
pub struct LoadedImage {
    pub name: String,
    pub path: String,
    pub b64: String,
    pub err: String,
}

#[derive(Serialize, Clone)]
pub struct PreviewOut {
    pub png_b64: String,
    pub src_w: u32,
    pub src_h: u32,
    pub out_w: u32,
    pub out_h: u32,
    pub cropped: bool,
}

// ------------------------------------------------------------------ 发现游戏根

fn has_resources(p: &Path) -> bool {
    p.join("resources").is_dir()
}

fn looks_like_game(p: &Path) -> bool {
    has_resources(p) && (p.join("emuera.config").is_file() || p.join("ERB").is_dir())
}

#[cfg(target_os = "android")]
fn android_candidates() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = Vec::new();
    for base in ["/storage/emulated/0", "/sdcard"] {
        let base = PathBuf::from(base);
        // 1) 蛇版移植包的外部根（adb 可写的那条）
        for p in [base.join("Android/data/com.eratw.port.android/files/eratw")] {
            if p.is_dir() {
                v.push(p);
            }
        }
        // 2) 常见手工目录 + 浅层扫描（深度 2，命中 emuera.config 或 resources）
        for name in ["eratw", "eraTW", "eratw4.981", "Download/eratw", "Documents/eratw", "游戏/eratw"] {
            let p = base.join(name);
            if p.is_dir() {
                v.push(p);
            }
        }
        if let Ok(rd) = std::fs::read_dir(&base) {
            let mut seen = 0;
            for ent in rd.flatten() {
                seen += 1;
                if seen > 400 {
                    break;
                }
                let p = ent.path();
                if !p.is_dir() {
                    continue;
                }
                if looks_like_game(&p) {
                    v.push(p.clone());
                    continue;
                }
                if let Ok(rd2) = std::fs::read_dir(&p) {
                    let mut seen2 = 0;
                    for e2 in rd2.flatten() {
                        seen2 += 1;
                        if seen2 > 200 {
                            break;
                        }
                        let p2 = e2.path();
                        if p2.is_dir() && looks_like_game(&p2) {
                            v.push(p2);
                        }
                    }
                }
            }
        }
    }
    v
}

#[cfg(not(target_os = "android"))]
fn desktop_candidates() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = Vec::new();
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        roots.push(cwd.clone());
        if let Some(p) = cwd.parent() {
            roots.push(p.to_path_buf());
        }
    }
    let home = std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(PathBuf::from));
    if let Some(h) = home {
        for sub in ["Desktop", "Downloads", "Documents", "桌面", "下载", "文档"] {
            roots.push(h.join(sub));
        }
    }
    for r in roots {
        if looks_like_game(&r) {
            v.push(r.clone());
        }
        if let Ok(rd) = std::fs::read_dir(&r) {
            let mut seen = 0;
            for ent in rd.flatten() {
                seen += 1;
                if seen > 240 {
                    break;
                }
                let p = ent.path();
                if p.is_dir() && looks_like_game(&p) {
                    v.push(p);
                }
            }
        }
    }
    v
}

fn state_file(app: &tauri::AppHandle) -> Option<PathBuf> {
    app.path()
        .app_config_dir()
        .ok()
        .map(|d| d.join("portrait-post.json"))
}

#[tauri::command]
fn detect_games(app: tauri::AppHandle) -> Vec<Candidate> {
    let mut out: Vec<Candidate> = Vec::new();
    let mut seen: Vec<String> = Vec::new();

    // 上次用过的目录优先
    if let Some(sf) = state_file(&app) {
        if let Ok(raw) = std::fs::read(&sf) {
            if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&raw) {
                if let Some(last) = v.get("last_root").and_then(|x| x.as_str()) {
                    let p = PathBuf::from(last);
                    if p.is_dir() {
                        seen.push(last.to_string());
                        out.push(Candidate {
                            path: last.to_string(),
                            label: format!("上次使用的目录：{}", last),
                            valid: looks_like_game(&p),
                        });
                    }
                }
            }
        }
    }

    #[cfg(target_os = "android")]
    let found = android_candidates();
    #[cfg(not(target_os = "android"))]
    let found = desktop_candidates();

    for p in found {
        let s = p.display().to_string();
        if seen.iter().any(|x| x == &s) {
            continue;
        }
        seen.push(s.clone());
        out.push(Candidate {
            path: s.clone(),
            label: short_label(&p),
            valid: looks_like_game(&p),
        });
    }
    out
}

fn short_label(p: &Path) -> String {
    let name = p
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("游戏目录")
        .to_string();
    format!("{} · {}", name, p.display())
}

fn remember(app: &tauri::AppHandle, root: &Path) {
    let Some(sf) = state_file(app) else { return };
    if let Some(parent) = sf.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let body = serde_json::json!({ "last_root": root.display().to_string() });
    if let Ok(txt) = serde_json::to_vec_pretty(&body) {
        let _ = std::fs::write(sf, txt);
    }
}

#[cfg(target_os = "android")]
#[tauri::command]
async fn pick_folder(_app: tauri::AppHandle) -> Result<Option<String>, String> {
    Err("手机没有文件夹选择窗口，请用「自动找游戏」或手动输入路径".to_string())
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn pick_folder(app: tauri::AppHandle) -> Result<Option<String>, String> {
    let picked = tauri::async_runtime::spawn_blocking(|| {
        rfd::FileDialog::new()
            .set_title("选择 eratw 游戏目录（同时包含 resources 和 ERB 的那一层）")
            .pick_folder()
            .map(|p| p.display().to_string())
    })
    .await
    .map_err(|e| format!("打开选择窗口失败：{e}"))?;
    if let Some(p) = picked.as_ref() {
        remember(&app, Path::new(p));
    }
    Ok(picked)
}

// ------------------------------------------------------------------ 扫描 / 角色表

#[tauri::command]
async fn scan_game(app: tauri::AppHandle, root: String) -> Result<engine::ScanInfo, String> {
    let root_p = PathBuf::from(&root);
    let root2 = root_p.clone();
    let info = tauri::async_runtime::spawn_blocking(move || engine::scan(&root2))
        .await
        .map_err(|e| format!("扫描任务失败：{e}"))??;
    remember(&app, &root_p);
    Ok(info)
}

#[tauri::command]
async fn list_chars(root: String) -> Result<Vec<engine::CharInfo>, String> {
    let root_p = PathBuf::from(root);
    tauri::async_runtime::spawn_blocking(move || engine::chars(&root_p))
        .await
        .map_err(|e| format!("读取角色列表失败：{e}"))?
}

// ------------------------------------------------------------------ 读图（拖放 / 文件框）

#[tauri::command]
async fn read_files(paths: Vec<String>) -> Vec<LoadedImage> {
    tauri::async_runtime::spawn_blocking(move || {
        use base64::Engine as _;
        let mut out = Vec::new();
        for p in paths {
            let path = PathBuf::from(&p);
            let name = path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("image")
                .to_string();
            match std::fs::read(&path) {
                Ok(bytes) if bytes.len() <= 96 * 1024 * 1024 => out.push(LoadedImage {
                    name,
                    path: p.clone(),
                    b64: base64::engine::general_purpose::STANDARD.encode(&bytes),
                    err: String::new(),
                }),
                Ok(_) => out.push(LoadedImage {
                    name,
                    path: p.clone(),
                    b64: String::new(),
                    err: "文件超过 96MB".to_string(),
                }),
                Err(e) => out.push(LoadedImage {
                    name,
                    path: p.clone(),
                    b64: String::new(),
                    err: format!("无法读取：{e}"),
                }),
            }
        }
        out
    })
    .await
    .unwrap_or_default()
}

#[tauri::command]
async fn preview(b64: String, size: u32) -> Result<PreviewOut, String> {
    tauri::async_runtime::spawn_blocking(move || {
        use base64::Engine as _;
        let bytes = engine::base64_decode(&b64)?;
        let n = imaging::normalize(&bytes, size.clamp(96, 1024))?;
        Ok(PreviewOut {
            png_b64: base64::engine::general_purpose::STANDARD.encode(&n.png),
            src_w: n.src_w,
            src_h: n.src_h,
            out_w: n.out_w,
            out_h: n.out_h,
            cropped: n.cropped,
        })
    })
    .await
    .map_err(|e| format!("预览任务失败：{e}"))?
}

// ------------------------------------------------------------------ 导入 / 撤销

#[tauri::command]
async fn import_portraits(
    root: String,
    items: Vec<engine::ItemInput>,
    size: u32,
    use_stand_as_face: bool,
) -> Result<engine::ImportReport, String> {
    let root_p = PathBuf::from(root);
    tauri::async_runtime::spawn_blocking(move || {
        engine::import(&root_p, &items, size, use_stand_as_face)
    })
    .await
    .map_err(|e| format!("导入任务失败：{e}"))?
}

#[tauri::command]
async fn undo_import(root: String) -> Result<engine::ImportReport, String> {
    let root_p = PathBuf::from(root);
    tauri::async_runtime::spawn_blocking(move || engine::undo(&root_p))
        .await
        .map_err(|e| format!("撤销任务失败：{e}"))?
}

#[tauri::command]
async fn edit_slots(root: String, char_id: i32, names: Vec<String>, mode: String) -> Result<engine::ImportReport, String> {
    let root_p = PathBuf::from(root);
    tauri::async_runtime::spawn_blocking(move || engine::edit_slots(&root_p, char_id, &names, &mode))
        .await
        .map_err(|e| format!("编辑格子失败：{e}"))?
}


/// 列出该角色在语料里登记的**每一个立绘格**（含所在表、现指向、是否存在、是否已改）。
///
/// 前端「立绘清单」的唯一数据源：勾哪个格子就只改哪一行，不再靠三轴蒙桶。
#[tauri::command]
async fn list_slots(root: String, char_id: i32) -> Result<Vec<engine::Slot>, String> {
    let root_p = PathBuf::from(root);
    tauri::async_runtime::spawn_blocking(move || engine::list_slots(&root_p, char_id))
        .await
        .map_err(|e| format!("扫描立绘清单任务失败：{e}"))?
}

/// 清单里某一格现在长什么样（行内预览）。
///
/// 只传「表 + 行名」，坐标由后端按盘上的表现查：界面显示的和实际裁的必须是同一行。
#[tauri::command]
async fn slot_preview(
    root: String,
    csv: String,
    name: String,
    box_px: u32,
) -> Result<engine::SlotPreview, String> {
    let root_p = PathBuf::from(root);
    tauri::async_runtime::spawn_blocking(move || engine::slot_preview(&root_p, &csv, &name, box_px))
        .await
        .map_err(|e| format!("生成预览失败：{e}"))?
}

/// 预览「给这些角色新建一套自己的立绘系列」会落在哪个槽位、补多少行（不动盘）。
#[tauri::command]
async fn plan_series(root: String, char_ids: Vec<i32>, template: Option<String>) -> Result<Vec<engine::SeriesPlanItem>, String> {
    let root_p = PathBuf::from(root);
    tauri::async_runtime::spawn_blocking(move || engine::plan_series(&root_p, &char_ids, template.as_deref().unwrap_or("full")))
        .await
        .map_err(|e| format!("读取系列方案失败：{e}"))?
}

/// 给这些角色新建一套自己的立绘系列（别立ちN / 别顔N），写前备份、可撤销。
#[tauri::command]
async fn create_series(root: String, char_ids: Vec<i32>, template: Option<String>) -> Result<engine::SeriesReport, String> {
    let root_p = PathBuf::from(root);
    tauri::async_runtime::spawn_blocking(move || engine::create_series(&root_p, &char_ids, template.as_deref().unwrap_or("full")))
        .await
        .map_err(|e| format!("新建系列失败：{e}"))?
}

/// 复制当前角色的一套系列到最高空位（逐行照抄，可撤销）。
#[tauri::command]
async fn copy_series(root: String, char_id: i32, from_slot: i32) -> Result<engine::SeriesReport, String> {
    let root_p = PathBuf::from(root);
    tauri::async_runtime::spawn_blocking(move || engine::copy_series(&root_p, char_id, from_slot))
        .await
        .map_err(|e| format!("复制系列失败：{e}"))?
}

/// 删除当前角色的一整套系列（含锚点行，可撤销）。
#[tauri::command]
async fn delete_series(root: String, char_id: i32, slot: i32) -> Result<engine::SeriesReport, String> {
    let root_p = PathBuf::from(root);
    tauri::async_runtime::spawn_blocking(move || engine::delete_series(&root_p, char_id, slot))
        .await
        .map_err(|e| format!("删除系列失败：{e}"))?
}

/// 读取角色各差分的备注（img_index.db）。
#[tauri::command]
async fn series_remarks(root: String, char_id: i32) -> Result<engine::SeriesRemarks, String> {
    let root_p = PathBuf::from(root);
    tauri::async_runtime::spawn_blocking(move || engine::series_remarks(&root_p, char_id))
        .await
        .map_err(|e| format!("读取差分备注失败：{e}"))?
}

/// 设置某角色某差分的自定义备注（写入 plugins/img_index.db，可撤销）。
#[tauri::command]
async fn set_series_remark(root: String, char_id: i32, slot: i32, remark: String) -> Result<engine::ImportReport, String> {
    let root_p = PathBuf::from(root);
    tauri::async_runtime::spawn_blocking(move || engine::set_series_remark(&root_p, char_id, slot, &remark))
        .await
        .map_err(|e| format!("设置差分备注失败：{e}"))?
}

#[cfg(target_os = "android")]
fn pack_dir() -> Result<PathBuf, String> {
    for base in ["/storage/emulated/0", "/sdcard"] {
        let root = PathBuf::from(base);
        if !root.is_dir() {
            continue;
        }
        let p = root.join("Documents").join("立绘邮差");
        let _ = std::fs::create_dir_all(&p);
        if p.is_dir() {
            return Ok(p);
        }
    }
    Err("找不到可写入的公共目录，请先开启「所有文件访问」权限，再重试".to_string())
}

#[cfg(not(target_os = "android"))]
fn pack_dir() -> Result<PathBuf, String> {
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .ok_or_else(|| "找不到用户目录".to_string())?;
    let p = PathBuf::from(home).join("Documents").join("立绘邮差");
    std::fs::create_dir_all(&p).map_err(|e| format!("创建输出目录失败：{e}"))?;
    Ok(p)
}

#[tauri::command]
async fn export_pack(items: Vec<engine::ItemInput>, size: u32) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let out = pack_dir()?;
        engine::export_pack(&out, &items, size)
    })
    .await
    .map_err(|e| format!("打包任务失败：{e}"))?
}

#[cfg(target_os = "windows")]
#[tauri::command]
fn open_root(root: String) -> Result<(), String> {
    std::process::Command::new("explorer")
        .arg(root.replace('/', "\\"))
        .spawn()
        .map_err(|e| format!("无法打开资源管理器：{e}"))?;
    Ok(())
}

#[cfg(target_os = "android")]
#[tauri::command]
fn open_root(_root: String) -> Result<(), String> {
    Err("手机上不能直接打开文件夹".to_string())
}

#[cfg(all(unix, not(target_os = "android")))]
#[tauri::command]
fn open_root(root: String) -> Result<(), String> {
    std::process::Command::new("xdg-open")
        .arg(root)
        .spawn()
        .map_err(|e| format!("无法打开文件管理器：{e}"))?;
    Ok(())
}

#[tauri::command]
fn which_platform() -> String {
    if cfg!(target_os = "android") {
        "android".to_string()
    } else {
        "desktop".to_string()
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            detect_games,
            pick_folder,
            scan_game,
            list_chars,
            read_files,
            preview,
            import_portraits,
            undo_import,
            edit_slots,
            list_slots,
            slot_preview,
            plan_series,
            create_series,
            copy_series,
            delete_series,
            series_remarks,
            set_series_remark,
            export_pack,
            open_root,
            which_platform
        ])
        .run(tauri::generate_context!())
        .expect("立绘邮差启动失败");
}
