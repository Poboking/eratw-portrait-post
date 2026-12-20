//! 蛇版 eratw 立绘导入引擎：扫描游戏根、解析资源 CSV、写图、改表、备份、撤销。
//!
//! 依据（反编译/语料实据）：
//! - reference/emuera-skia-4.981/Emuera/UI/Game/image/AppContents.cs:266-362
//!   → 递归扫 resources 下全部 *.csv，逐行 name,file,x,y,w,h[,px,py,delay,dw,dh]，
//!     file 相对该 csv 所在目录，同名同帧 INSERT OR REPLACE。
//! - eraTW4.981-261116-EAGLOV3/resources/初期立绘/立ち絵.csv + 顔.csv
//!   → 资源名规则「種類_服装_表情_キャラID_差分」，例如 立絵_服_通常_1 / 顔絵_裸_笑顔_1。
//! - eraTW4.981-261116-EAGLOV3/ERB/グラフィック表示ライブラリ/グラフィック表示.ERB:198-226
//!   → 显示走 img 标签，height 由「默认角色画像横幅(180) * 扩大比率 / 字号」换算，不给 width，
//!     所以方画布 + 内置宽高比即与语料同形，不需要动 ERB。
//!
//! 因此「加一张立绘」= 往 resources 里放一张图 + 把该角色对应资源名的行改指到这张图。
//! 本模块只改语料资源表（立绘/脸图主表，逐格时也含第三方替换套表），不动 ERB、不动原图。
//! 另外支持「立绘差分」：给角色新建一套自己的替换槽位（別立ちN/別顔N），规则见下方
//! 「立绘差分」一节与 Add_Image.ERB / IMAGE.ERB 的 GET_BASESTYLE。

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const BACKUP_DIR_NAME: &str = "_立绘邮差";
const IMPORT_SUBDIR: &str = "_导入";

#[derive(serde::Serialize, Clone)]
pub struct CharInfo {
    pub id: i32,
    pub name: String,
    pub has_stand: bool,
    pub has_face: bool,
    pub variants: i32,
}

#[derive(serde::Serialize, Clone)]
pub struct ScanInfo {
    pub root: String,
    pub chars: usize,
    pub stand_csv: String,
    pub face_csv: String,
    pub rows_patched_hint: usize,
    pub notes: Vec<String>,
    pub android_hint: bool,
}

/// 「这套图用在哪些场合」——三个轴都是**白名单**，空 = 全部（与旧行为一致）。
///
/// 语料里的资源名是「種類_服装_表情_キャラID_差分」（見 立ち絵.csv 头注释），
/// 所以场合可以从名字本身判出来，不需要另立一份映射表。
#[derive(serde::Deserialize, serde::Serialize, Clone, Default)]
pub struct Selection {
    /// 種類：立絵 / 顔絵
    #[serde(default)]
    pub kinds: Vec<String>,
    /// 服装桶：服装 token 里含「服」→ 衣、含「裸」→ 裸、没有服装 token → 无（特效层）
    #[serde(default)]
    pub clothes: Vec<String>,
    /// 表情桶：通常 / 笑顔 / 憤怒 / 発情 / 睡眠 / 性 / トロ顔 / 特效 / 其它
    #[serde(default)]
    pub faces: Vec<String>,
    /// 精确行名白名单（「立绘清单」里逐格勾选时用）：非空即只改这些行；
    /// 三个桶退化成"预勾"辅助，最终裁量权在 names。
    #[serde(default)]
    pub names: Vec<String>,
}

#[derive(serde::Deserialize)]
pub struct ItemInput {
    pub id: i32,
    pub name: String,
    pub image_b64: String,
    pub face_b64: Option<String>,
    /// 不传 = 全部场合（老调用方 / CLI 保持原行为）
    #[serde(default)]
    pub selection: Option<Selection>,
}

#[derive(serde::Serialize, Clone)]
pub struct FileResult {
    pub id: i32,
    pub name: String,
    pub ok: bool,
    pub note: String,
}

#[derive(serde::Serialize, Clone)]
pub struct ImportReport {
    pub ok: bool,
    /// 资源表是否已经真正写回盘（部分角色失败但其余已落盘时为 true；
    /// 写表失败且自动回滚时为 false，前端据此决定能不能把清单当成「已装好」）。
    pub committed: bool,
    pub done: usize,
    pub failed: usize,
    pub rows: usize,
    pub files: Vec<String>,
    pub backup_dir: String,
    pub notes: Vec<String>,
    pub per_char: Vec<FileResult>,
}


// ---------------------------------------------------------------- 立绘清单

/// 该角色在语料里登记的**每一个立绘格**（一行一条）。
///
/// 这是「把某个角色的立绘选项全都罗列出来」的数据面：玩家看到的就是这些格子，
/// 勾哪个改哪个，不再是"三个桶蒙一个组合"。
#[derive(serde::Serialize, Clone)]
pub struct Slot {
    /// 资源名（如 `立絵_服_通常_11`）
    pub name: String,
    /// 所在表（相对 resources，`/` 分隔）
    pub csv: String,
    /// 现在指向的文件（相对该表所在目录）
    pub file: String,
    pub x: i64,
    pub y: i64,
    pub w: i64,
    pub h: i64,
    /// 種類（立絵 / 顔絵 / 別立ち2 …）
    pub kind: String,
    /// 所属立绘差分（槽位号）：0 = 原版，1..10 = 替换套（1 的種類是 別立ち/別顔，2 起带数字）
    pub series: i32,
    /// 服装桶（服 / 裸 / 无）
    pub clothes: String,
    /// 表情桶（通常 / 笑顔 / …）
    pub face: String,
    /// 中段里不属于服装/表情的其它 token（差分 / 日替わり …）
    pub extra: String,
    /// 现在指向的图在不在盘上
    pub exists: bool,
    /// 是否已经指向 `_导入/`（被本工具改过）
    pub patched: bool,
}


/// 资源表的两种载体：
/// - `Csv`：标准 Emuera（蛇版 4.981 等），`resources/**/*.csv`，一行 `名,文件,x,y,w,h[,px,py,delay,dw,dh]`，
///   文件名相对**该 csv 所在目录**（AppContents.cs:266-362 / 290 / 332）。
/// - `Xml`：蛇版 4.980（LazyLoading v3）——`mkResourceXml.py` 把每张 csv 转成 `<sprites>` 的 xml 并把原文件
///   改名成 `.csv.txt`，引擎只读 xml；元素 `<i name="…" src="…" param="x,y,w,h[,px,py,delay,dw,dh]" />`，
///   `src` 相对 **resources**（生成时把目录前缀拼进去了）。
#[derive(Clone, Copy, PartialEq, Debug)]
enum TableKind {
    Csv,
    Xml,
}

fn table_kind_of(p: &Path) -> Option<TableKind> {
    let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "csv" => Some(TableKind::Csv),
        "xml" => Some(TableKind::Xml),
        _ => None,
    }
}

/// 递归收集 resources 下的资源表（csv + 带 `<sprites` 的 xml）。
fn collect_tables(dir: &Path, out: &mut Vec<(PathBuf, TableKind)>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            collect_tables(&p, out);
            continue;
        }
        match table_kind_of(&p) {
            Some(TableKind::Csv) => out.push((p, TableKind::Csv)),
            Some(TableKind::Xml) => {
                let Ok(bytes) = std::fs::read(&p) else { continue };
                let (text, _, _) = decode_text(&bytes);
                if text.contains("<sprites") {
                    out.push((p, TableKind::Xml));
                }
            }
            None => {}
        }
    }
}

/// 一行资源登记（csv 的一行 / xml 的一个 `<i>` 元素）。
#[derive(Clone)]
struct RowRef {
    name: String,
    file: String,
    x: i64,
    y: i64,
    w: i64,
    h: i64,
}

/// 读 xml 元素属性值：`key="..."` 或 `key='...'`（前面必须是空白或 '<'，别把别的属性的尾巴认成键）。
fn xml_attr(line: &str, key: &str) -> Option<String> {
    let bytes = line.as_bytes();
    let mut from = 0usize;
    while from < line.len() {
        let Some(rel) = line[from..].find(key) else { break };
        let i = from + rel;
        let before_ok = i == 0 || bytes[i - 1].is_ascii_whitespace() || bytes[i - 1] == b'<';
        let after = i + key.len();
        if before_ok {
            let rest = line[after..].trim_start();
            if let Some(r) = rest.strip_prefix('=') {
                let r = r.trim_start();
                let mut chars = r.chars();
                if let Some(q) = chars.next() {
                    if q == '"' || q == '\'' {
                        if let Some(end) = r[1..].find(q) {
                            return Some(r[1..1 + end].to_string());
                        }
                    }
                }
            }
        }
        from = after;
    }
    None
}

/// 只把 xml 元素里某个属性值换掉，其余字节（缩进、属性顺序、别的属性）原样保留。
fn replace_xml_attr(line: &str, key: &str, value: &str) -> Option<String> {
    let bytes = line.as_bytes();
    let mut from = 0usize;
    while from < line.len() {
        let Some(rel) = line[from..].find(key) else { break };
        let i = from + rel;
        let before_ok = i == 0 || bytes[i - 1].is_ascii_whitespace() || bytes[i - 1] == b'<';
        let after = i + key.len();
        if before_ok {
            let tail = &line[after..];
            let trimmed = tail.trim_start();
            if trimmed.starts_with('=') {
                let mut j = after + (tail.len() - trimmed.len()) + 1;
                while j < line.len() && bytes[j].is_ascii_whitespace() { j += 1; }
                if j < line.len() && (bytes[j] == b'"' || bytes[j] == b'\'') {
                    let q = bytes[j] as char;
                    if let Some(close_rel) = line[j + 1..].find(q) {
                        let close = j + 1 + close_rel;
                        let mut out = String::with_capacity(line.len() + value.len());
                        out.push_str(&line[..j + 1]);
                        out.push_str(value);
                        out.push_str(&line[close..]);
                        return Some(out);
                    }
                }
            }
        }
        from = after;
    }
    None
}

/// 把 xml 元素里某个属性设为 `value`：已有就只换值，没有就补在自闭合标签前。
/// 其余字节（缩进、属性顺序、别的属性）原样保留。
fn set_xml_attr(line: &str, key: &str, value: &str) -> Option<String> {
    if xml_attr(line, key).is_some() {
        return replace_xml_attr(line, key, value);
    }
    let pos = line.rfind("/>")?;
    let mut out = String::with_capacity(line.len() + key.len() + value.len() + 4);
    out.push_str(&line[..pos]);
    if !out.ends_with(|c: char| c.is_whitespace()) {
        out.push(' ');
    }
    out.push_str(key);
    out.push_str("=\"");
    out.push_str(value);
    out.push('"');
    out.push_str(&line[pos..]);
    Some(out)
}

/// 两种载体统一成一行资源登记。
fn parse_row(kind: TableKind, line: &str) -> Option<RowRef> {
    match kind {
        TableKind::Csv => {
            let p = data_line(line)?;
            let num = |i: usize| p.get(i).and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
            Some(RowRef {
                name: p[0].clone(),
                file: p.get(1).cloned().unwrap_or_default(),
                x: num(2),
                y: num(3),
                w: num(4),
                h: num(5),
            })
        }
        TableKind::Xml => {
            // 只看静态精灵 <i ...>；<a> 是动画容器、<f> 是它的帧，都不算「一格」
            let t = line.trim_start();
            if !t.starts_with("<i") {
                return None;
            }
            let c2 = *t.as_bytes().get(2)?;
            if !(c2.is_ascii_whitespace() || c2 == b'/' || c2 == b'>') {
                return None;
            }
            let name = xml_attr(t, "name")?;
            if name.is_empty() {
                return None;
            }
            let file = xml_attr(t, "src").unwrap_or_default();
            let param = xml_attr(t, "param").unwrap_or_default();
            let vals: Vec<i64> = param
                .split(',')
                .map(|v| v.trim().parse::<i64>().unwrap_or(0))
                .collect();
            let g = |i: usize| vals.get(i).copied().unwrap_or(0);
            Some(RowRef { name, file, x: g(0), y: g(1), w: g(2), h: g(3) })
        }
    }
}

/// 表里写的文件名相对哪一层解析（见 TableKind 注释）。
fn row_file_base(res: &Path, table: &Path, kind: TableKind) -> PathBuf {
    match kind {
        TableKind::Csv => table.parent().map(|p| p.to_path_buf()).unwrap_or_else(|| res.to_path_buf()),
        TableKind::Xml => res.to_path_buf(),
    }
}

/// 写进表里的「新图路径」：csv 相对表所在目录（`_导入/x.png`），
/// xml 相对 resources（`初期立绘/_导入/x.png`）。
fn import_rel(kind: TableKind, res: &Path, table_dir: &Path, base: &str) -> String {
    match kind {
        TableKind::Csv => format!("{}/{}.png", IMPORT_SUBDIR, base),
        TableKind::Xml => {
            let dir_rel = rel_to(res, table_dir).replace('\\', "/");
            let dir_rel = dir_rel.trim_matches('/').to_string();
            if dir_rel.is_empty() || dir_rel == "." {
                format!("{}/{}.png", IMPORT_SUBDIR, base)
            } else {
                format!("{}/{}/{}.png", dir_rel, IMPORT_SUBDIR, base)
            }
        }
    }
}

/// 这一格是不是被本工具改过（指向 `_导入/` 里的图；xml 的路径带目录前缀）。
fn is_patched_file(file: &str) -> bool {
    file.replace('\\', "/").split('/').any(|seg| seg == IMPORT_SUBDIR)
}

/// 含指定行名的资源表（绝对路径；csv 与蛇版 4.980 的 xml 都算）。
///
/// 逐格导入时行可能登记在**任意一张**资源表里：別立ち3 / 別顔3 这些替换套常被第三方
/// 整合包单独摆成一张表（如 `resources/EagloV/EagloV_11.csv` 或 4.980 的 `EagloV_11.xml`），
/// 引擎递归扫 `resources/**` 下的资源表，所以改哪儿都只改那张表里的一行。
fn tables_with_rows(res: &Path, id: i32, names: &[String]) -> Vec<PathBuf> {
    let mut tables: Vec<(PathBuf, TableKind)> = Vec::new();
    collect_tables(res, &mut tables);
    tables.sort_by(|a, b| a.0.cmp(&b.0));
    let mut out: Vec<PathBuf> = Vec::new();
    for (path, kind) in tables {
        let Ok(bytes) = std::fs::read(&path) else { continue };
        let (text, _, _) = decode_text(&bytes);
        let hit = text.lines().any(|l| {
            parse_row(kind, l)
                .map(|r| {
                    row_owner(&r.name) == Some(id)
                        && names.iter().any(|n| n.eq_ignore_ascii_case(&r.name))
                })
                .unwrap_or(false)
        });
        if hit {
            out.push(path);
        }
    }
    out
}
/// 语料里"立绘"的種類前缀白名单（別立ちN / 別顔N 是差替套）。
fn is_portrait_kind(kind: &str) -> bool {
    if matches!(kind, "立絵" | "顔絵" | "highres") {
        return true;
    }
    for k in ["別立ち", "別顔"] {
        if let Some(rest) = kind.strip_prefix(k) {
            return rest.is_empty() || rest.chars().all(|c| c.is_ascii_digit());
        }
    }
    false
}

/// 脸图種類（顔絵 / 別顔N）。
fn is_face_kind(kind: &str) -> bool {
    if kind == "顔絵" {
        return true;
    }
    match kind.strip_prefix("別顔") {
        Some(rest) => rest.is_empty() || rest.chars().all(|c| c.is_ascii_digit()),
        None => false,
    }
}

/// 全身立绘種類（立絵 / 別立ちN / highres）。
fn is_stand_kind(kind: &str) -> bool {
    if matches!(kind, "立絵" | "highres") {
        return true;
    }
    match kind.strip_prefix("別立ち") {
        Some(rest) => rest.is_empty() || rest.chars().all(|c| c.is_ascii_digit()),
        None => false,
    }
}

/// 表里写的相对路径（`/` 或 `\`）安全地拼到基准目录下。
fn join_rel(base: &Path, rel: &str) -> PathBuf {
    let mut p = base.to_path_buf();
    for seg in rel.replace('\\', "/").split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        p.push(seg);
    }
    p
}

/// 扫 `<root>/resources/**` 下的全部资源表（csv + 蛇版 4.980 的 xml），取该角色的全部立绘格。
pub fn list_slots(root: &Path, char_id: i32) -> Result<Vec<Slot>, String> {
    let res = resources_dir(root);
    if !res.is_dir() {
        return Err(format!("找不到 resources 目录：{}", res.display()));
    }
    let mut tables: Vec<(PathBuf, TableKind)> = Vec::new();
    collect_tables(&res, &mut tables);
    tables.sort_by(|a, b| a.0.cmp(&b.0));

    let mut out: Vec<Slot> = Vec::new();
    for (path, kind) in tables {
        let Ok(bytes) = std::fs::read(&path) else { continue };
        let (text, _, _) = decode_text(&bytes);
        let table_rel = rel_to(&res, &path).replace('\\', "/");
        let base = row_file_base(&res, &path, kind);
        for line in text.lines() {
            let Some(row) = parse_row(kind, line) else { continue };
            if row.name.is_empty() || row.file.is_empty() {
                continue;
            }
            if row_owner(&row.name) != Some(char_id) {
                continue;
            }
            let cls = classify(&row.name);
            // 只要"立绘格子"：语料里同一编号还会撞上钟表/体位/身体部件等无关资源，
            // 名字格式对不上就直接跳过，别把清单灌成噪声。
            if !is_portrait_kind(&cls.kind) {
                continue;
            }
            let exists = join_rel(&base, &row.file).is_file();
            out.push(Slot {
                patched: is_patched_file(&row.file),
                extra: cls.extras.join(" / "),
                series: kind_series(&cls.kind),
                kind: cls.kind,
                clothes: cls.closet_bucket,
                face: cls.face,
                name: row.name,
                csv: table_rel.clone(),
                file: row.file,
                x: row.x,
                y: row.y,
                w: row.w,
                h: row.h,
                exists,
            });
        }
    }
    Ok(out)
}
/// 一格现在的样子（缩略图）：给「立绘清单」行内预览用。
#[derive(serde::Serialize, Clone)]
pub struct SlotPreview {
    pub png_b64: String,
    /// 这一格现在指向的文件（相对表所在目录）
    pub file: String,
    pub src_w: u32,
    pub src_h: u32,
    pub out_w: u32,
    pub out_h: u32,
    /// 纯色占位画布：游戏只用它做合成尺寸，不显示这块画面。
    pub blank: bool,
}

/// 按「表 + 行名」现查那一行，再按它的矩形从它现在指向的图里裁出缩略图。
///
/// 前端只传表与行名、不传坐标：坐标以盘上的表为准，免得界面上看到的和实际裁出来的是两回事。
pub fn slot_preview(
    root: &Path,
    csv_rel: &str,
    name: &str,
    box_px: u32,
) -> Result<SlotPreview, String> {
    let res = resources_dir(root);
    let res_can = fs::canonicalize(&res).map_err(|_| "当前目录下没有 resources 文件夹".to_string())?;
    let table = res.join(csv_rel.replace('/', std::path::MAIN_SEPARATOR_STR));
    let table_can = fs::canonicalize(&table).map_err(|e| format!("无法读取这张表：{e}"))?;
    if !table_can.starts_with(&res_can) {
        return Err("这张表不在游戏目录中".to_string());
    }
    let kind = table_kind_of(&table).ok_or_else(|| "表格格式不支持，只能读取 CSV 或 XML".to_string())?;
    let doc = TextDoc::load(&table)?;
    let mut hit: Option<RowRef> = None;
    for l in &doc.lines {
        if let Some(r) = parse_row(kind, l) {
            if r.name.eq_ignore_ascii_case(name) {
                hit = Some(r);
                break;
            }
        }
    }
    let row = hit.ok_or_else(|| "这一行已不存在，可能是表格已被修改".to_string())?;
    let file = row.file.clone();
    if file.is_empty() {
        return Err("这一格没有登记图片".to_string());
    }
    let base = row_file_base(&res, &table, kind);
    let path = join_rel(&base, &file);
    if !path.is_file() {
        return Err(format!("这一格引用的图片不存在：{file}"));
    }
    // 只许读游戏目录范围内的图：表里写的路径即使带 .. 也不能读到目录外。
    let base_can = fs::canonicalize(&base).unwrap_or_else(|_| base.clone());
    let path_can = fs::canonicalize(&path).map_err(|e| format!("无法读取原图：{e}"))?;
    if !path_can.starts_with(&base_can) {
        return Err("这一格引用的图片不在游戏目录中".to_string());
    }
    let bytes = fs::read(&path_can).map_err(|e| format!("无法读取原图：{e}"))?;
    let t = crate::imaging::thumb_region(&bytes, row.x, row.y, row.w, row.h, box_px)?;
    use base64::Engine as _;
    Ok(SlotPreview {
        file,
        src_w: t.src_w,
        src_h: t.src_h,
        out_w: t.out_w,
        out_h: t.out_h,
        blank: t.blank,
        png_b64: base64::engine::general_purpose::STANDARD.encode(&t.png),
    })
}
// ---------------------------------------------------------------- 编码

struct TextDoc {
    utf8: bool,
    bom: bool,
    crlf: bool,
    trailing_nl: bool,
    lines: Vec<String>,
}

/// 解码文本并报告是否有损（true = 解码时出现了无法映射的字节）。
fn decode_text_ex(b: &[u8]) -> (String, bool, bool, bool) {
    if b.starts_with(&[0xEF, 0xBB, 0xBF]) {
        match std::str::from_utf8(&b[3..]) {
            Ok(s) => return (s.to_string(), true, true, false),
            Err(_) => {
                return (
                    String::from_utf8_lossy(&b[3..]).into_owned(),
                    true,
                    true,
                    true,
                );
            }
        }
    }
    match std::str::from_utf8(b) {
        Ok(s) => (s.to_string(), true, false, false),
        Err(_) => {
            let (cow, _, had_errors) = encoding_rs::SHIFT_JIS.decode(b);
            (cow.into_owned(), false, false, had_errors)
        }
    }
}

fn decode_text(b: &[u8]) -> (String, bool, bool) {
    let (s, utf8, bom, _lossy) = decode_text_ex(b);
    (s, utf8, bom)
}

fn encode_text(s: &str, utf8: bool, bom: bool) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    if bom {
        out.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
    }
    if utf8 {
        out.extend_from_slice(s.as_bytes());
    } else {
        let (cow, _, _) = encoding_rs::SHIFT_JIS.encode(s);
        out.extend_from_slice(cow.as_ref());
    }
    out
}

impl TextDoc {
    fn load(path: &Path) -> Result<TextDoc, String> {
        let raw = fs::read(path).map_err(|e| format!("无法读取 {}：{}", path.display(), e))?;
        let (text, utf8, bom, lossy) = decode_text_ex(&raw);
        // 有损解码后再编码会把其它行也写坏：宁可拒绝改这张表，让用户保留原样。
        if lossy {
            return Err(format!(
                "{} 的文本编码不是 UTF-8 或 Shift_JIS。为避免损坏内容，本次不修改这张表",
                path.display()
            ));
        }
        let crlf = text.contains("\r\n");
        let trailing_nl = text.ends_with('\n');
        let norm = text.replace("\r\n", "\n");
        let mut lines: Vec<String> = norm.split('\n').map(|s| s.to_string()).collect();
        if trailing_nl {
            lines.pop();
        }
        Ok(TextDoc { utf8, bom, crlf, trailing_nl, lines })
    }

    fn save(&self, path: &Path) -> Result<(), String> {
        let eol = if self.crlf { "\r\n" } else { "\n" };
        let mut text = self.lines.join(eol);
        if self.trailing_nl {
            text.push_str(eol);
        }
        let bytes = encode_text(&text, self.utf8, self.bom);
        let tmp = path.with_extension(format!(
            "{}.tmp",
            path.extension().and_then(|s| s.to_str()).unwrap_or("csv")
        ));
        if let Err(e) = fs::write(&tmp, &bytes) {
            let _ = fs::remove_file(&tmp);
            return Err(format!("写入临时文件失败：{}", e));
        }
        // Windows 上 rename 覆盖已存在文件会失败：先删目标再改名；仍失败则直接覆写，
        // 保证不会因为「删了目标却没能换上去」把整张资源表弄丢。
        if fs::rename(&tmp, path).is_ok() {
            return Ok(());
        }
        if fs::remove_file(path).is_ok() && fs::rename(&tmp, path).is_ok() {
            return Ok(());
        }
        let _ = fs::remove_file(&tmp);
        fs::write(path, &bytes).map_err(|e| format!("替换 {} 失败：{}", path.display(), e))
    }
}

// ---------------------------------------------------------------- CSV

/// 资源名里的属性切分：種類_服装_表情_キャラID_差分（差分可含下划线）。
fn name_tokens(name: &str) -> Vec<&str> {
    name.split('_').map(|t| t.trim()).collect()
}

/// 资源名归属的角色 ID = **第一个纯数字段**（语料口径：種類_服装_表情_キャラID_差分）。
/// MOB 系是路人资源（種類_服装_表情_MOB_路人名_编号 或 種類_服装_表情_MOB_编号），
/// 末尾数字是路人变体号，不是角色 ID。例：立絵_服_通常_MOB_因幡_2 是因幡销售员第 2 套，
/// 不属于角色 2（留琴）。这类资源不归属任何具名角色。
fn row_owner(name: &str) -> Option<i32> {
    let tokens = name_tokens(name);
    if tokens.iter().any(|t| t.eq_ignore_ascii_case("MOB")) {
        return None;
    }
    for t in tokens {
        if !t.is_empty() && t.len() <= 6 && t.chars().all(|c| c.is_ascii_digit()) {
            if let Ok(v) = t.parse::<i32>() {
                return Some(v);
            }
        }
    }
    None
}

// ---------------------------------------------------------------- 场合分类

#[derive(Debug, Clone)]
struct RowClass {
    kind: String,
    closet_bucket: String,   // 服 / 裸 / 无
    face: String,            // 归一后的桶名
    extras: Vec<String>,     // 其它 token（バニー / 冬服 …）
}

const FACE_TOKENS: &[(&str, &str)] = &[
    ("通常", "通常"),
    ("笑顔", "笑顔"),
    ("憤怒", "憤怒"),
    ("発情", "発情"),
    ("睡眠", "睡眠"),
    ("自慰", "性"),
    ("愛撫", "性"),
    ("性交", "性"),
    ("トロ顔", "トロ顔"),
    ("照れ", "特效"),
    ("吐息", "特效"),
    ("汗", "特效"),
    ("涙", "特效"),
    ("恍惚", "特效"),
];

fn classify(name: &str) -> RowClass {
    let tokens = name_tokens(name);
    let kind = tokens.first().copied().unwrap_or("").to_string();
    let id_idx = tokens
        .iter()
        .position(|t| !t.is_empty() && t.len() <= 6 && t.chars().all(|c| c.is_ascii_digit()));
    let middle: Vec<&str> = match id_idx {
        Some(i) if i > 0 => tokens[1..i].to_vec(),
        _ => tokens.iter().skip(1).copied().collect(),
    };

    let mut clothes: Option<String> = None;
    let mut face: Option<String> = None;
    let mut extras: Vec<String> = Vec::new();
    let mut unknown_face = false;

    for t in middle {
        if t.is_empty() {
            continue;
        }
        if clothes.is_none() && (t.contains('服') || t.contains('裸')) {
            clothes = Some(t.to_string());
            // 巨乳服 / 冬服 这类变体也记进 extra，界面才分得清
            if t != "服" && t != "裸" {
                extras.push(t.to_string());
            }
            continue;
        }
        let mut hit = false;
        for (pat, bucket) in FACE_TOKENS {
            if t.starts_with(pat) {
                face = Some((*bucket).to_string());
                hit = true;
                break;
            }
        }
        if !hit {
            unknown_face = true;
            extras.push(t.to_string());
        }
    }
    // 角色编号后面的差分 token（冬服 / 日替わり / 2 …）也要保留，否则同名格在清单里长得一模一样
    if let Some(i) = id_idx {
        for t in tokens.iter().skip(i + 1) {
            let t = t.trim();
            if !t.is_empty() && !extras.iter().any(|x| x == t) {
                extras.push(t.to_string());
            }
        }
    }

    let closet_bucket = match clothes.as_deref() {
        Some(c) if c.contains('裸') => "裸",
        Some(_) => "服",
        None => "无",
    }
    .to_string();

    let face = face.unwrap_or_else(|| if unknown_face { "其它".into() } else { "通常".into() });

    let _ = &clothes;
    RowClass { kind, closet_bucket, face, extras }
}

fn selection_allows(sel: &Option<Selection>, cls: &RowClass) -> bool {
    let Some(sel) = sel else { return true };
    // 逐格勾选优先：桶只用来预勾，最终裁量权在 names
    if !sel.names.is_empty() {
        return true;
    }
    if !sel.kinds.is_empty() && !sel.kinds.iter().any(|k| k == &cls.kind) {
        return false;
    }
    if !sel.clothes.is_empty() && !sel.clothes.iter().any(|c| c == &cls.closet_bucket) {
        return false;
    }
    if !sel.faces.is_empty() && !sel.faces.iter().any(|f| f == &cls.face) {
        return false;
    }
    true
}

fn data_line(line: &str) -> Option<Vec<String>> {
    let t = line.trim();
    if t.is_empty() || t.starts_with(';') {
        return None;
    }
    let parts: Vec<String> = t.split(',').map(|s| s.trim().to_string()).collect();
    if parts.len() < 2 || parts[0].is_empty() {
        return None;
    }
    Some(parts)
}

/// 在目录里找「登记了某类资源名」最多的资源表（csv 或 4.980 的 xml 都认）。
fn find_csv(dir: &Path, prefer: &[&str], prefix: &str) -> Option<PathBuf> {
    let count_rows = |p: &Path| -> usize {
        let Some(kind) = table_kind_of(p) else { return 0 };
        let Ok(raw) = fs::read(p) else { return 0 };
        let (text, _, _) = decode_text(&raw);
        text.lines()
            .filter(|l| match kind {
                TableKind::Csv => data_line(l)
                    .map(|p| p[0].trim_start().starts_with(prefix))
                    .unwrap_or(false),
                TableKind::Xml => parse_row(kind, l)
                    .map(|r| r.name.starts_with(prefix))
                    .unwrap_or(false),
            })
            .count()
    };
    // 老路径优先，但必须是真含该类行的表：空壳文件 / 改名残留不算，免得跳过内容扫描。
    for p in prefer {
        let c = dir.join(p);
        if c.is_file() && count_rows(&c) > 0 {
            return Some(c);
        }
    }
    let mut best: Option<(usize, PathBuf)> = None;
    let rd = fs::read_dir(dir).ok()?;
    for ent in rd.flatten() {
        let p = ent.path();
        if !p.is_file() {
            continue;
        }
        if table_kind_of(&p).is_none() {
            continue;
        }
        let n = count_rows(&p);
        if n > 0 && best.as_ref().map(|b| n > b.0).unwrap_or(true) {
            best = Some((n, p));
        }
    }
    best.map(|b| b.1)
}

// ---------------------------------------------------------------- 扫描

fn resources_dir(root: &Path) -> PathBuf {
    root.join("resources")
}

/// 找立绘主表与脸图表。两种口径都认：
/// - 标准 Emuera（蛇版 4.981）：`resources/初期立绘/立ち絵.csv`、`顔.csv`（可在任意 `resources/**` 下）；
/// - 蛇版 4.980（LazyLoading v3）：同样的表被 `mkResourceXml.py` 转成 `<sprites>` 的 `.xml`，原 csv 改名成 `.csv.txt`，
///   引擎只读 xml。
///
/// 先走老路径快查（命中就不扫全盘）；否则按内容找：「立絵_」行最多的表 = 立绘主表，
/// 「顔絵_」行最多的表 = 脸图表，没有脸图表就退回主表。
fn locate_tables(res: &Path) -> Result<(PathBuf, PathBuf), String> {
    let stand_dir = res.join("初期立绘");
    let fast = find_csv(
        &stand_dir,
        &["立ち絵.csv", "立絵.csv", "立ち絵.xml", "立絵.xml"],
        "立絵_",
    )
    .or_else(|| find_csv(&res, &["立ち絵.csv", "立ち絵.xml"], "立絵_"));
    if let Some(stand) = fast {
        let dir = stand.parent().map(|p| p.to_path_buf()).unwrap_or_else(|| stand_dir.clone());
        let face = find_csv(&dir, &["顔.csv", "顔絵.csv", "顔.xml", "顔絵.xml"], "顔絵_")
            .unwrap_or_else(|| stand.clone());
        return Ok((stand, face));
    }

    let mut tables: Vec<(PathBuf, TableKind)> = Vec::new();
    collect_tables(res, &mut tables);
    tables.sort_by(|a, b| a.0.cmp(&b.0));
    // 主表判定先看「标准 立絵_/顔絵_ 行数」，没有才退回 別立ち/別顔（第三方替换套表行数再多也不能顶掉主表）
    let mut best_stand: Option<((usize, usize), PathBuf)> = None;
    let mut best_face: Option<((usize, usize), PathBuf)> = None;
    for (path, kind) in &tables {
        let Ok(bytes) = fs::read(path) else { continue };
        let (text, _, _) = decode_text(&bytes);
        let (mut se, mut sa, mut fe, mut fa) = (0usize, 0usize, 0usize, 0usize);
        for line in text.lines() {
            let Some(row) = parse_row(*kind, line) else { continue };
            let k = classify(&row.name).kind;
            if k == "立絵" {
                se += 1;
            }
            if is_stand_kind(&k) {
                sa += 1;
            }
            if k == "顔絵" {
                fe += 1;
            }
            if is_face_kind(&k) {
                fa += 1;
            }
        }
        if sa > 0 {
            let score = (se, sa);
            if best_stand.as_ref().map(|b| score > b.0).unwrap_or(true) {
                best_stand = Some((score, path.clone()));
            }
        }
        if fa > 0 {
            let score = (fe, fa);
            if best_face.as_ref().map(|b| score > b.0).unwrap_or(true) {
                best_face = Some((score, path.clone()));
            }
        }
    }
    match best_stand {
        Some((_, stand)) => {
            let face = best_face.map(|b| b.1).unwrap_or_else(|| stand.clone());
            Ok((stand, face))
        }
        None => Err("没找到立绘资源表，请确认选择的是游戏根目录（含 resources 和 ERB）".to_string()),
    }
}

/// 统计「已经被本工具接管（指向 `_导入/`）的立绘格」数量，给首页提示用。
fn count_patched_rows(res: &Path) -> usize {
    let mut tables: Vec<(PathBuf, TableKind)> = Vec::new();
    collect_tables(res, &mut tables);
    let mut n = 0usize;
    for (path, kind) in tables {
        let Ok(bytes) = fs::read(&path) else { continue };
        let (text, _, _) = decode_text(&bytes);
        for line in text.lines() {
            let Some(row) = parse_row(kind, line) else { continue };
            if row.file.is_empty() || !is_patched_file(&row.file) {
                continue;
            }
            if is_portrait_kind(&classify(&row.name).kind) {
                n += 1;
            }
        }
    }
    n
}

pub fn scan(root: &Path) -> Result<ScanInfo, String> {
    if !root.is_dir() {
        return Err(format!("目录不存在：{}", root.display()));
    }
    let res = resources_dir(root);
    if !res.is_dir() {
        return Err("当前目录没有 resources 文件夹，不像是游戏根目录".to_string());
    }
    let (stand_csv, face_csv) = locate_tables(&res)?;
    let chars = collect_chars(root, &stand_csv, &face_csv)?;
    let mut notes = Vec::new();
    if face_csv == stand_csv {
        notes.push("没找到顔.csv，脸部特写登记在同一张表里".to_string());
    }
    let is_android = cfg!(target_os = "android");

    Ok(ScanInfo {
        root: root.display().to_string(),
        chars: chars.len(),
        stand_csv: rel_to(root, &stand_csv),
        face_csv: rel_to(root, &face_csv),
        rows_patched_hint: count_patched_rows(&res),
        notes,
        android_hint: is_android,
    })
}

fn rel_to(root: &Path, p: &Path) -> String {
    p.strip_prefix(root)
        .map(|r| r.to_string_lossy().replace('\\', "/"))
        .unwrap_or_else(|_| p.display().to_string())
}

/// 角色表（宿主命令 list_chars 的唯一入口）：自己找两张表再合并三种来源。
pub fn chars(root: &Path) -> Result<Vec<CharInfo>, String> {
    let res = resources_dir(root);
    if !res.is_dir() {
        return Err(format!("找不到 resources 目录：{}", res.display()));
    }
    let (stand_csv, face_csv) = locate_tables(&res)?;
    collect_chars(root, &stand_csv, &face_csv)
}
fn collect_chars(root: &Path, stand_csv: &Path, face_csv: &Path) -> Result<Vec<CharInfo>, String> {
    let _ = (stand_csv, face_csv); // 保留签名；标记改为全表扫描，不再只看两张主表
    // 1) 角色名与权威 ID 表：ERB 里 Chara_data_<id>_<名>.ERB 的文件名（167 个，全仓口径）
    let mut names: std::collections::HashMap<i32, String> = std::collections::HashMap::new();
    let erb = root.join("ERB");
    if erb.is_dir() {
        walk_for_chara(&erb, 0, &mut names);
    }

    // 2) 立绘/脸图标记：扫全部资源表，与 list_slots 同一口径。
    //    整合包把 part 角色的原版行放在第三方表（As06MARK-IV / Bionic forest …），
    //    只看主表会把 18 个有立绘的角色误标成「没有立绘」。
    let mut stand_ids: std::collections::HashMap<i32, i32> = std::collections::HashMap::new();
    let mut face_ids: std::collections::HashSet<i32> = std::collections::HashSet::new();
    let res = resources_dir(root);
    if res.is_dir() {
        let mut tables: Vec<(PathBuf, TableKind)> = Vec::new();
        collect_tables(&res, &mut tables);
        for (path, kind) in tables {
            let Ok(bytes) = fs::read(&path) else { continue };
            let (text, _, _) = decode_text(&bytes);
            for l in text.lines() {
                let Some(row) = parse_row(kind, l) else { continue };
                let cls = classify(&row.name);
                let Some(id) = row_owner(&row.name) else { continue };
                if is_face_kind(&cls.kind) {
                    face_ids.insert(id);
                } else if is_stand_kind(&cls.kind) {
                    *stand_ids.entry(id).or_insert(0) += 1;
                }
            }
        }
    }
    let mut ids: std::collections::BTreeSet<i32> = std::collections::BTreeSet::new();
    ids.extend(names.keys().copied());
    // 资源表可能写成 ERB 未定义的编号（如路人 90–95）。以 ERB 名册为准，
    // 没名字的编号不进角色列表，免得清单里冒出幽灵角色。
    if !names.is_empty() {
        let valid: std::collections::BTreeSet<i32> = stand_ids.keys().chain(face_ids.iter())
            .filter(|id| names.contains_key(*id)).copied().collect();
        stand_ids.retain(|id, _| valid.contains(id));
        face_ids.retain(|id| valid.contains(id));
    }
    ids.extend(stand_ids.keys().copied());
    ids.extend(face_ids.iter().copied());
    ids.remove(&0);

    Ok(ids
        .into_iter()
        .map(|id| CharInfo {
            id,
            name: names.get(&id).cloned().unwrap_or_else(|| format!("角色 {}", id)),
            has_stand: stand_ids.contains_key(&id),
            has_face: face_ids.contains(&id),
            variants: *stand_ids.get(&id).unwrap_or(&0),
        })
        .collect())
}

fn walk_for_chara(dir: &Path, depth: usize, out: &mut std::collections::HashMap<i32, String>) {
    if depth > 3 || out.len() > 4000 {
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else { return };
    for ent in rd.flatten() {
        let p = ent.path();
        let Ok(meta) = ent.metadata() else { continue };
        if meta.is_dir() {
            walk_for_chara(&p, depth + 1, out);
            continue;
        }
        let fname = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
        let Some(rest) = fname.strip_prefix("Chara_data_") else { continue };
        let Some(dot) = rest.rfind('.') else { continue };
        let body = &rest[..dot];
        let Some(us) = body.find('_') else { continue };
        let (id_s, name_s) = (&body[..us], &body[us + 1..]);
        if let Ok(id) = id_s.parse::<i32>() {
            if !name_s.is_empty() {
                out.entry(id).or_insert_with(|| name_s.to_string());
            }
        }
    }
}

// ---------------------------------------------------------------- 改表

/// 把一行改指向新图。`kind` 决定这套「改一行」的语法：
/// - csv：重排成 `名,文件,0,0,尺寸,尺寸[,原第7项起…]`（与旧版逐字节一致）；
/// - xml：**只换属性值**（`src` 与 `param`），缩进 / 属性顺序 / 别的属性一个字节不动，
///   免得把蛇版 LazyLoading 生成的表改出别处看不懂的 diff。
fn patch_rows(
    doc: &mut TextDoc,
    kind: TableKind,
    id: i32,
    rel_file: &str,
    size: u32,
    prefixes: &[&str],
    sel: &Option<Selection>,
) -> usize {
    let mut n = 0usize;
    for line in doc.lines.iter_mut() {
        let Some(row) = parse_row(kind, line) else { continue };
        let name = row.name.clone();
        if !prefixes.is_empty() && !prefixes.iter().any(|p| name.starts_with(p)) {
            continue;
        }
        if row_owner(&name) != Some(id) {
            continue;
        }
        // 逐格勾选：给了行名就只认这些行
        if let Some(sel) = sel {
            if !sel.names.is_empty() && !sel.names.iter().any(|n| n.eq_ignore_ascii_case(&name)) {
                continue;
            }
        }
        // 场合白名单：勾了哪些就只改哪些行，没勾的原样留着（继续用原来的图）
        if !selection_allows(sel, &classify(&name)) {
            continue;
        }
        match kind {
            TableKind::Csv => {
                let Some(parts) = data_line(line) else { continue };
                let mut out: Vec<String> = Vec::with_capacity(parts.len().max(6));
                out.push(name);
                out.push(rel_file.to_string());
                out.push("0".to_string());
                out.push("0".to_string());
                out.push(size.to_string());
                out.push(size.to_string());
                // 原行若有第 7 项起（pos/delay/dest 尺寸），原样保留
                for t in parts.iter().skip(6) {
                    out.push(t.clone());
                }
                *line = out.join(",");
            }
            TableKind::Xml => {
                let before = line.clone();
                // 缺 src 又补不上（不是自闭合标签）就整行跳过，别只改半个属性
                let Some(mut changed) = set_xml_attr(line, "src", rel_file) else { continue };
                let old_param = xml_attr(&changed, "param").unwrap_or_default();
                let old_parts: Vec<&str> = old_param.split(',').collect();
                let mut np = format!("0,0,{},{}", size, size);
                // 原来的第 5 项起（px,py,delay,dw,dh）照样留着
                if old_parts.len() > 4 {
                    for p in &old_parts[4..] {
                        np.push(',');
                        np.push_str(p);
                    }
                }
                changed = set_xml_attr(&changed, "param", &np).unwrap_or(changed);
                if changed == before {
                    continue;
                }
                *line = changed;
            }
        }
        n += 1;
    }
    n
}

fn has_rows(doc: &TextDoc, kind: TableKind, id: i32, prefix: &str) -> bool {
    doc.lines.iter().any(|l| {
        parse_row(kind, l)
            .map(|r| r.name.starts_with(prefix) && row_owner(&r.name) == Some(id))
            .unwrap_or(false)
    })
}
fn append_row(doc: &mut TextDoc, kind: TableKind, name: &str, rel_file: &str, size: u32) {
    match kind {
        TableKind::Csv => doc.lines.push(format!("{},{},0,0,{},{}", name, rel_file, size, size)),
        TableKind::Xml => {
            // 插到 </sprites> 之前，保持生成器（ET.indent 4 空格）的写法
            let line = format!(
                "    <i name=\"{}\" src=\"{}\" param=\"0,0,{},{}\" />",
                name, rel_file, size, size
            );
            match doc.lines.iter().position(|l| l.contains("</sprites>")) {
                Some(pos) => doc.lines.insert(pos, line),
                None => doc.lines.push(line),
            }
        }
    }
}

/// 没有原行时按勾选的场合补登记。只补语料里确实存在的那几个常规组合：
/// 種類 × 服装 × 常规表情（通常/笑顔/憤怒）——非常规表情名各 mod 不统一，硬编会把名字造错。
fn append_rows_for(
    doc: &mut TextDoc,
    table: TableKind,
    id: i32,
    rel_file: &str,
    size: u32,
    kind: &str,
    sel: &Option<Selection>,
) -> usize {
    let kinds: Vec<&str> = match sel.as_ref() {
        Some(s) if !s.kinds.is_empty() => s.kinds.iter().map(|x| x.as_str()).collect(),
        _ => vec![kind],
    };
    if !kinds.iter().any(|k| *k == kind) {
        return 0;
    }
    let clothes: Vec<(&str, &str)> = match sel.as_ref() {
        Some(s) if !s.clothes.is_empty() => {
            let mut v: Vec<(&str, &str)> = Vec::new();
            if s.clothes.iter().any(|c| c == "服") {
                v.push(("服", "服"));
            }
            if s.clothes.iter().any(|c| c == "裸") {
                v.push(("裸", "裸"));
            }
            v
        }
        _ => vec![("服", "服"), ("裸", "裸")],
    };
    let faces: Vec<&str> = match sel.as_ref() {
        Some(s) if !s.faces.is_empty() => s
            .faces
            .iter()
            .filter(|f| matches!(f.as_str(), "通常" | "笑顔" | "憤怒"))
            .map(|f| f.as_str())
            .collect(),
        _ => vec!["通常", "笑顔", "憤怒"],
    };

    let mut n = 0usize;
    for (cl, _) in &clothes {
        for f in &faces {
            let name = format!("{}_{}_{}_{}", kind, cl, f, id);
            append_row(doc, table, &name, rel_file, size);
            n += 1;
        }
    }
    n
}

// ---------------------------------------------------------------- 立绘差分（立绘包）

/// 游戏扫描替换套的上限：4.981 是 `IMG_INDEX_MAX = 10`（QoL_Misc.ERH:59），
/// 4.980 的 `ModImg_Set` 直接写死 `FOR LOCAL:1, 1, 11`，同样是 1..10。
pub const IMG_INDEX_MAX: i32 = 10;

/// 種類 → 差分槽位：立絵/顔絵/highres = 0（原版）；別立ち/別顔 = 1；別立ちN/別顔N = N。
fn kind_series(kind: &str) -> i32 {
    if matches!(kind, "立絵" | "顔絵" | "highres") {
        return 0;
    }
    let rest = if let Some(r) = kind.strip_prefix("別立ち") {
        r
    } else if let Some(r) = kind.strip_prefix("別顔") {
        r
    } else {
        return 0;
    };
    if rest.is_empty() {
        1
    } else {
        rest.parse::<i32>().unwrap_or(0)
    }
}

/// 槽位 → 種類前缀：槽位 1 是 `別立ち`/`別顔`（不带数字），2 起是 `別立ち2`/`別顔2`…
/// 依据：GET_BASESTYLE（IMAGE.ERB:870）与 HAS_STANDING/HAS_FACE（WebpChange.ERB:19-30）。
fn series_prefix(base: &str, slot: i32) -> String {
    if slot <= 1 {
        base.to_string()
    } else {
        format!("{}{}", base, slot)
    }
}

fn series_label(slot: i32) -> String {
    format!("差分{}", slot.max(0))
}

fn highest_free_slot(used: &std::collections::BTreeSet<i32>) -> Option<i32> {
    (1..=IMG_INDEX_MAX).rev().find(|s| !used.contains(s))
}

fn find_file_named(dir: &Path, name: &str, depth: usize) -> Option<PathBuf> {
    if depth > 4 {
        return None;
    }
    let rd = fs::read_dir(dir).ok()?;
    let mut subdirs = Vec::new();
    for ent in rd.flatten() {
        let p = ent.path();
        let Ok(meta) = ent.metadata() else { continue };
        if meta.is_dir() {
            subdirs.push(p);
        } else if p
            .file_name()
            .and_then(|s| s.to_str())
            .map(|s| s.eq_ignore_ascii_case(name))
            .unwrap_or(false)
        {
            return Some(p);
        }
    }
    for d in subdirs {
        if let Some(hit) = find_file_named(&d, name, depth + 1) {
            return Some(hit);
        }
    }
    None
}

/// 4.981 的立绘路由单表（`ERB/魔改内容/GRAPH_ROUTE_TABLE.ERB`）：有些（角色, 槽位）固定路由给
/// EagloV / SPIRIT 等合成系统，GET_BASE_RESOURCE 先查它、命中就不走 別立ちN。
/// 这些槽位不能拿来放静态差分，否则新差分会被路由顶掉（实测 4.981 的角色 60 槽位 4 就是这种）。
/// 文件不存在或格式变了就返回空表：4.980 的特殊立绘都落在已有登记行的槽位里，不会撞上。
fn routed_slots(root: &Path) -> std::collections::HashMap<i32, std::collections::BTreeSet<i32>> {
    let mut out: std::collections::HashMap<i32, std::collections::BTreeSet<i32>> =
        std::collections::HashMap::new();
    let Some(path) = find_file_named(&root.join("ERB"), "GRAPH_ROUTE_TABLE.ERB", 0) else {
        return out;
    };
    let Ok(bytes) = fs::read(&path) else { return out };
    let (text, _, _) = decode_text(&bytes);
    let mut in_route = false;
    let mut cur_char: Option<i32> = None;
    for (i, raw) in text.lines().enumerate() {
        let line = if i == 0 { raw.trim_start_matches('\u{feff}') } else { raw };
        let trimmed = line.trim_start();
        if let Some(name) = trimmed.strip_prefix('@') {
            in_route = name.starts_with("GRAPH_ROUTE_TABLE_");
            cur_char = None;
            continue;
        }
        if !in_route {
            continue;
        }
        // 生成的表固定两层：缩进 1 个 tab 的 CASE 是角色，缩进 3 个 tab 的 CASE 是槽位
        let depth = line.chars().take_while(|c| *c == '\t').count();
        let Some(rest) = trimmed.strip_prefix("CASE ") else { continue };
        let Ok(n) = rest.trim().parse::<i32>() else { continue };
        if depth == 1 {
            cur_char = Some(n);
        } else if depth == 3 {
            if let Some(c) = cur_char {
                out.entry(c).or_default().insert(n);
            }
        }
    }
    out
}

/// 扫全部资源表：每个角色已经占了哪些替换槽位（只要表里出现过 別立ちN/別顔N 行就算）。
fn scan_used_slots(res: &Path) -> std::collections::HashMap<i32, std::collections::BTreeSet<i32>> {
    let mut tables: Vec<(PathBuf, TableKind)> = Vec::new();
    collect_tables(res, &mut tables);
    let mut map: std::collections::HashMap<i32, std::collections::BTreeSet<i32>> =
        std::collections::HashMap::new();
    for (path, kind) in tables {
        let Ok(bytes) = fs::read(&path) else { continue };
        let (text, _, _) = decode_text(&bytes);
        for line in text.lines() {
            let Some(row) = parse_row(kind, line) else { continue };
            if row.name.is_empty() {
                continue;
            }
            let cls = classify(&row.name);
            let slot = kind_series(&cls.kind);
            if slot <= 0 {
                continue;
            }
            let Some(id) = row_owner(&row.name) else { continue };
            map.entry(id).or_default().insert(slot);
        }
    }
    map
}

struct SeriesScan {
    names: std::collections::HashMap<i32, String>,
    /// 已被占用（表里有行）或已被路由保留的槽位
    used: std::collections::HashMap<i32, std::collections::BTreeSet<i32>>,
    base: BaseIndex,
}

fn series_scan(root: &Path) -> Result<SeriesScan, String> {
    let res = resources_dir(root);
    if !res.is_dir() {
        return Err("当前目录没有 resources 文件夹，不像是游戏根目录".to_string());
    }
    let (stand_table, face_table) = locate_tables(&res)?;
    let mut used = scan_used_slots(&res);
    for (id, slots) in routed_slots(root) {
        used.entry(id).or_default().extend(slots);
    }
    let mut names = std::collections::HashMap::new();
    if let Ok(list) = collect_chars(root, &stand_table, &face_table) {
        for c in list {
            names.insert(c.id, c.name);
        }
    }
    Ok(SeriesScan { names, used, base: scan_base_lines(&res) })
}

/// 一条原版登记行（立絵 / 顔絵），记着它在哪张表里——新差分的行照抄进同一张表，
/// 这样行里写的相对图片路径、坐标、附加参数都不用改。
#[derive(Clone)]
struct BaseLine {
    table: PathBuf,
    table_kind: TableKind,
    line: String,
    name: String,
}

#[derive(Default)]
struct BaseIndex {
    stand: std::collections::HashMap<i32, Vec<BaseLine>>,
    face: std::collections::HashMap<i32, Vec<BaseLine>>,
    /// 全游戏已有的资源名（小写），新建时用来判重
    all_names: std::collections::HashSet<String>,
}

/// 扫全部资源表，收集每个角色的原版 立絵 / 顔絵 行。
///
/// 不能只看主表：整合包把一部分角色的原版行摆在第三方表里（如 4.981 的 拼接.csv / Face.csv），
/// 只看主表会把它们误判成「没有原版立绘」。
fn scan_base_lines(res: &Path) -> BaseIndex {
    let mut tables: Vec<(PathBuf, TableKind)> = Vec::new();
    collect_tables(res, &mut tables);
    tables.sort_by(|a, b| a.0.cmp(&b.0));
    let mut idx = BaseIndex::default();
    for (path, kind) in tables {
        let Ok(bytes) = fs::read(&path) else { continue };
        let (text, _, _) = decode_text(&bytes);
        for line in text.lines() {
            let Some(row) = parse_row(kind, line) else { continue };
            if row.name.is_empty() {
                continue;
            }
            idx.all_names.insert(row.name.to_lowercase());
            let cls = classify(&row.name);
            let Some(id) = row_owner(&row.name) else { continue };
            let item = BaseLine {
                table: path.clone(),
                table_kind: kind,
                line: line.to_string(),
                name: row.name.clone(),
            };
            if cls.kind == "立絵" {
                idx.stand.entry(id).or_default().push(item);
            } else if cls.kind == "顔絵" {
                idx.face.entry(id).or_default().push(item);
            }
        }
    }
    idx
}

/// 某角色某種類的原版行按名字去重（同名行可能同时登记在两张表里）。
fn unique_base_lines<'a>(list: Option<&'a Vec<BaseLine>>) -> Vec<&'a BaseLine> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for b in list.into_iter().flatten() {
        let key = b.name.to_lowercase();
        if seen.insert(key) {
            out.push(b);
        }
    }
    out
}

/// 某角色某種類要补多少行：原版行数（按名去重）+ 缺锚点时补的 1 行。
/// full = 照抄原版全部行；basic = 每種類只登记锚点行（服_通常），最省格子。
fn base_rows_count(list: Option<&Vec<BaseLine>>, base_kind: &str, id: i32, template: &str) -> usize {
    let lines = unique_base_lines(list);
    if lines.is_empty() {
        return 0;
    }
    if template == "basic" {
        return 1;
    }
    let anchor = format!("{}_服_通常_{}", base_kind, id);
    let has_anchor = lines.iter().any(|b| b.name == anchor);
    lines.len() + if has_anchor { 0 } else { 1 }
}

/// 「新建我的差分」的预演结果：给确认框显示用，不动盘。
#[derive(serde::Serialize, Clone)]
pub struct SeriesPlanItem {
    pub id: i32,
    pub name: String,
    /// 要新建的槽位（0 = 建不了，原因看 note）
    pub slot: i32,
    /// 会补登记多少行（立绘 / 脸部特写）
    pub stand_rows: usize,
    pub face_rows: usize,
    pub note: String,
}

fn plan_from_scan(scan: &SeriesScan, char_ids: &[i32], template: &str) -> Vec<SeriesPlanItem> {
    let mut ids: Vec<i32> = Vec::new();
    for id in char_ids {
        if !ids.contains(id) {
            ids.push(*id);
        }
    }
    let rows_of = |id: i32| -> (usize, usize) {
        (
            base_rows_count(scan.base.stand.get(&id), "立絵", id, template),
            base_rows_count(scan.base.face.get(&id), "顔絵", id, template),
        )
    };
    let empty: std::collections::BTreeSet<i32> = std::collections::BTreeSet::new();
    let is_free = |id: i32, slot: i32| -> bool {
        !scan.used.get(&id).unwrap_or(&empty).contains(&slot)
    };
    let eligible: Vec<i32> = ids
        .iter()
        .copied()
        .filter(|id| {
            let (s, f) = rows_of(*id);
            s > 0 || f > 0
        })
        .collect();
    // 多个角色一起建时尽量放进同一个槽位：游戏里每个角色的「[98] 立绘包」都会显示同一个编号，
    // 更像「一整套差分」。放不下再退回各角色的最高空位。
    let common: Option<i32> = if eligible.len() > 1 {
        (1..=IMG_INDEX_MAX)
            .rev()
            .find(|s| eligible.iter().all(|id| is_free(*id, *s)))
    } else {
        None
    };
    ids.into_iter()
        .map(|id| {
            let name = scan
                .names
                .get(&id)
                .cloned()
                .unwrap_or_else(|| format!("角色 {}", id));
            let (sr, fr) = rows_of(id);
            if sr == 0 && fr == 0 {
                return SeriesPlanItem {
                    id,
                    name,
                    slot: 0,
                    stand_rows: 0,
                    face_rows: 0,
                    note: "没有原版立绘，没东西可复制".to_string(),
                };
            }
            let slot = match common {
                Some(s) => s,
                None => highest_free_slot(scan.used.get(&id).unwrap_or(&empty)).unwrap_or(0),
            };
            let note = if slot == 0 {
                format!("差分位已满（最多 {} 套）", IMG_INDEX_MAX)
            } else {
                String::new()
            };
            SeriesPlanItem {
                id,
                name,
                slot,
                stand_rows: if slot == 0 { 0 } else { sr },
                face_rows: if slot == 0 { 0 } else { fr },
                note,
            }
        })
        .collect()
}

pub fn plan_series(root: &Path, char_ids: &[i32], template: &str) -> Result<Vec<SeriesPlanItem>, String> {
    if char_ids.is_empty() {
        return Err("没有要新建差分的角色".to_string());
    }
    let scan = series_scan(root)?;
    Ok(plan_from_scan(&scan, char_ids, template))
}

/// 只换行名，逗号后的内容（图片、坐标、附加参数）或 xml 的其它属性原样照抄。
fn renamed_line(table: TableKind, line: &str, new_name: &str) -> Option<String> {
    match table {
        TableKind::Csv => {
            let trimmed = line.trim_start_matches('\u{feff}');
            let comma = trimmed.find(',')?;
            Some(format!("{}{}", new_name, &trimmed[comma..]))
        }
        TableKind::Xml => set_xml_attr(line, "name", new_name),
    }
}

fn push_row_line(doc: &mut TextDoc, table: TableKind, line: String) {
    match table {
        TableKind::Csv => doc.lines.push(line),
        TableKind::Xml => match doc.lines.iter().position(|l| l.contains("</sprites>")) {
            Some(pos) => doc.lines.insert(pos, line),
            None => doc.lines.push(line),
        },
    }
}

/// 把某角色的原版行照抄成 `prefix` 开头的差分行（图片、坐标、附加参数不变），返回写入的行数。
///
/// 锚点行（`別立ちN_服_通常_{id}` / `別顔N_服_通常_{id}`）是游戏认这套差分的依据：
/// 原版里没有 服_通常 行时用第一条原版行补一条，免得新建了差分游戏却数不出来。
/// `all_names` 是全局已存在的资源名（小写），新名字已存在就跳过，写完的也登记进去。
/// `template` = "basic" 时只登记锚点行，格子留给用户自己填充。
fn add_series_rows(
    store: &mut DocStore,
    all_names: &mut std::collections::HashSet<String>,
    id: i32,
    base_kind: &str,
    prefix: &str,
    base_lines: &[&BaseLine],
    template: &str,
) -> usize {
    if base_lines.is_empty() {
        return 0;
    }
    let base_anchor = format!("{}_服_通常_{}", base_kind, id);
    let anchor_src = base_lines
        .iter()
        .find(|b| b.name == base_anchor)
        .unwrap_or(&base_lines[0]);
    let mut plan: Vec<(&BaseLine, String)> = Vec::new();
    if template == "basic" {
        plan.push((anchor_src, format!("{}_服_通常_{}", prefix, id)));
    } else {
        for b in base_lines {
            // 種類就是第一个 '_' 之前那段：换掉前缀，后面的 服装_表情_ID_差分 原样保留
            let Some(us) = b.name.find('_') else { continue };
            plan.push((*b, format!("{}{}", prefix, &b.name[us..])));
        }
        if !base_lines.iter().any(|b| b.name == base_anchor) {
            plan.push((anchor_src, format!("{}_服_通常_{}", prefix, id)));
        }
    }
    let mut added = 0usize;
    for (b, new_name) in plan {
        let key = new_name.to_lowercase();
        if all_names.contains(&key) {
            continue;
        }
        let Some(new_line) = renamed_line(b.table_kind, &b.line, &new_name) else { continue };
        let Ok(doc) = store.get(&b.table) else { continue };
        push_row_line(doc, b.table_kind, new_line);
        store.mark_dirty(&b.table);
        all_names.insert(key);
        added += 1;
    }
    added
}

#[derive(serde::Serialize, Clone)]
pub struct SeriesCreated {
    pub id: i32,
    pub name: String,
    pub ok: bool,
    pub slot: i32,
    pub rows: usize,
    pub note: String,
}

#[derive(serde::Serialize, Clone)]
pub struct SeriesReport {
    pub ok: bool,
    pub committed: bool,
    pub created: Vec<SeriesCreated>,
    pub rows: usize,
    pub backup_dir: String,
    pub notes: Vec<String>,
}

/// 给角色新建一套自己的立绘差分（槽位 N）：把该角色原版的 立絵/顔絵 行照抄成
/// 別立ちN/別顔N 行（图片仍指原版图），并确保 服_通常 锚点行存在——游戏的 ModImg_Set
/// 就是靠这两条锚点行数出这个角色有几套立绘（Add_Image.ERB:25-46），差し替え適用 才切得过去。
/// 写前整表备份、写后登记撤销清单；撤销走 undo()，和其他导入共用同一套恢复流程。
pub fn create_series(root: &Path, char_ids: &[i32], template: &str) -> Result<SeriesReport, String> {
    if char_ids.is_empty() {
        return Err("没有要新建差分的角色".to_string());
    }
    let scan = series_scan(root)?;
    let plan = plan_from_scan(&scan, char_ids, template);
    let mut report = SeriesReport {
        ok: true,
        committed: false,
        created: Vec::new(),
        rows: 0,
        backup_dir: String::new(),
        notes: Vec::new(),
    };
    let backup_dir = new_backup_dir(root)?;
    report.backup_dir = rel_to(root, &backup_dir);
    let mut manifest = Manifest {
        version: 1,
        created: now_secs(),
        label: format!("新建立绘差分（{} 个角色）", plan.iter().filter(|p| p.slot > 0).count()),
        entries: Vec::new(),
        created_files: Vec::new(),
        owned_added: Vec::new(),
        undone: false,
    };
    let mut store = DocStore::new();
    let mut all_names = scan.base.all_names.clone();
    let mut any_change = false;

    for p in &plan {
        if p.slot <= 0 {
            report.ok = false;
            report.created.push(SeriesCreated {
                id: p.id,
                name: p.name.clone(),
                ok: false,
                slot: 0,
                rows: 0,
                note: p.note.clone(),
            });
            continue;
        }
        let stand_lines = unique_base_lines(scan.base.stand.get(&p.id));
        let face_lines = unique_base_lines(scan.base.face.get(&p.id));
        // 先把这个角色要动的表都备份、读出来，任何一步失败都不动这个角色
        let mut fail: Option<String> = None;
        for b in stand_lines.iter().chain(face_lines.iter()) {
            if let Err(e) = ensure_backup(&mut manifest, &backup_dir, root, &b.table) {
                fail = Some(format!("备份 {} 失败：{}", rel_to(root, &b.table), e));
                break;
            }
            if let Err(e) = store.get(&b.table) {
                fail = Some(e);
                break;
            }
        }
        if let Some(f) = fail {
            report.ok = false;
            report.created.push(SeriesCreated {
                id: p.id,
                name: p.name.clone(),
                ok: false,
                slot: 0,
                rows: 0,
                note: f,
            });
            continue;
        }
        let mut rows_here = 0usize;
        rows_here += add_series_rows(
            &mut store,
            &mut all_names,
            p.id,
            "立絵",
            &series_prefix("別立ち", p.slot),
            &stand_lines,
            template,
        );
        rows_here += add_series_rows(
            &mut store,
            &mut all_names,
            p.id,
            "顔絵",
            &series_prefix("別顔", p.slot),
            &face_lines,
            template,
        );
        if rows_here == 0 {
            report.ok = false;
            report.created.push(SeriesCreated {
                id: p.id,
                name: p.name.clone(),
                ok: false,
                slot: 0,
                rows: 0,
                note: "没有可复制的原版登记行".to_string(),
            });
            continue;
        }
        any_change = true;
        report.rows += rows_here;
        report.created.push(SeriesCreated {
            id: p.id,
            name: p.name.clone(),
            ok: true,
            slot: p.slot,
            rows: rows_here,
            note: format!("新建为{}：补登记 {} 行", series_label(p.slot), rows_here),
        });
    }

    if !any_change {
        let _ = fs::remove_dir_all(&backup_dir);
        report.notes.push("没有新建任何差分，资源表保持原样".to_string());
        return Ok(report);
    }

    let manifest_txt = match serde_json::to_vec_pretty(&manifest) {
        Ok(t) => t,
        Err(e) => {
            let _ = fs::remove_dir_all(&backup_dir);
            return Err(format!("生成撤销清单失败。为避免误改，本次没有修改资源表：{e}"));
        }
    };
    if let Err(e) = fs::write(backup_dir.join("manifest.json"), &manifest_txt) {
        let _ = fs::remove_dir_all(&backup_dir);
        return Err(format!("无法写入撤销清单（{}），为避免误改，本次没有修改资源表", e));
    }
    if let Err(e) = store.save_dirty() {
        match rollback_manifest(root, &manifest, &backup_dir) {
            Ok(()) => {
                let _ = fs::remove_dir_all(&backup_dir);
                return Err(format!("写回资源表失败：{e}；已自动恢复到新建前的状态"));
            }
            Err(re) => {
                report.ok = false;
                report.committed = false;
                report.notes.push(format!(
                    "写回资源表失败：{e}；自动恢复也失败：{re}。撤销清单已保留，请点「撤销上次导入」恢复"
                ));
                return Ok(report);
            }
        }
    }
    report.committed = true;
    let dirs = list_backup_dirs(root);
    for old in dirs.into_iter().skip(20) {
        let _ = fs::remove_dir_all(old);
    }
    Ok(report)
}

/// 复制某角色的一套差分（別立ちN/別顔N）到该角色最高的空位。
///
/// 逐行照抄源差分的图片、坐标和附加参数，只把名字里的差分前缀换掉；锚点行一并复制，
/// 新差分在游戏里才数得出来。写前整表备份、写后登记撤销清单，撤销走 undo()。
pub fn copy_series(root: &Path, char_id: i32, from_slot: i32) -> Result<SeriesReport, String> {
    if !(1..=IMG_INDEX_MAX).contains(&from_slot) {
        return Err(format!("只能复制 {} 到 {} 号差分", 1, IMG_INDEX_MAX));
    }
    let scan = series_scan(root)?;
    let char_name = scan
        .names
        .get(&char_id)
        .cloned()
        .unwrap_or_else(|| format!("角色 {}", char_id));
    let mut report = SeriesReport {
        ok: true,
        committed: false,
        created: Vec::new(),
        rows: 0,
        backup_dir: String::new(),
        notes: Vec::new(),
    };
    let empty: std::collections::BTreeSet<i32> = std::collections::BTreeSet::new();
    let used = scan.used.get(&char_id).unwrap_or(&empty);
    let Some(target) = highest_free_slot(used) else {
        report.ok = false;
        report.created.push(SeriesCreated {
            id: char_id,
            name: char_name,
            ok: false,
            slot: 0,
            rows: 0,
            note: format!("差分位已满（最多 {} 套）", IMG_INDEX_MAX),
        });
        return Ok(report);
    };

    let res = resources_dir(root);
    let mut tables: Vec<(PathBuf, TableKind)> = Vec::new();
    collect_tables(&res, &mut tables);
    tables.sort_by(|a, b| a.0.cmp(&b.0));
    let mut plans: Vec<(PathBuf, TableKind, Vec<(String, String)>)> = Vec::new();
    let mut all_names = scan.base.all_names.clone();
    for (path, kind) in &tables {
        let Ok(bytes) = fs::read(path) else { continue };
        let (text, _, _) = decode_text(&bytes);
        let mut items: Vec<(String, String)> = Vec::new();
        for line in text.lines() {
            let Some(row) = parse_row(*kind, line) else { continue };
            if row_owner(&row.name) != Some(char_id) {
                continue;
            }
            let cls = classify(&row.name);
            if kind_series(&cls.kind) != from_slot {
                continue;
            }
            let Some(us) = row.name.find('_') else { continue };
            let prefix = if cls.kind.starts_with("別顔") {
                series_prefix("別顔", target)
            } else {
                series_prefix("別立ち", target)
            };
            let new_name = format!("{}{}", prefix, &row.name[us..]);
            if !all_names.insert(new_name.to_lowercase()) {
                continue;
            }
            items.push((line.to_string(), new_name));
        }
        if !items.is_empty() {
            plans.push((path.clone(), *kind, items));
        }
    }
    if plans.is_empty() {
        report.ok = false;
        report.created.push(SeriesCreated {
            id: char_id,
            name: char_name,
            ok: false,
            slot: 0,
            rows: 0,
            note: "这套差分里没有可复制的登记行".to_string(),
        });
        return Ok(report);
    }

    let backup_dir = new_backup_dir(root)?;
    report.backup_dir = rel_to(root, &backup_dir);
    let mut manifest = Manifest {
        version: 1,
        created: now_secs(),
        label: format!(
            "复制立绘差分（角色 {}：{} → {}）",
            char_id,
            series_label(from_slot),
            series_label(target)
        ),
        entries: Vec::new(),
        created_files: Vec::new(),
        owned_added: Vec::new(),
        undone: false,
    };
    let mut store = DocStore::new();
    let mut total = 0usize;
    for (path, kind, items) in &plans {
        if let Err(e) = ensure_backup(&mut manifest, &backup_dir, root, path) {
            report.notes.push(format!("备份 {} 失败：{}", rel_to(root, path), e));
            continue;
        }
        if let Err(e) = store.get(path) {
            report.notes.push(format!("读取 {} 失败：{}", rel_to(root, path), e));
            continue;
        }
        for (line, new_name) in items {
            let Some(new_line) = renamed_line(*kind, line, new_name) else { continue };
            let doc = store.get(path).expect("刚读过");
            push_row_line(doc, *kind, new_line);
            store.mark_dirty(path);
            total += 1;
        }
    }
    if total == 0 {
        let _ = fs::remove_dir_all(&backup_dir);
        report.ok = false;
        report.created.push(SeriesCreated {
            id: char_id,
            name: char_name,
            ok: false,
            slot: 0,
            rows: 0,
            note: "没有可复制的登记行".to_string(),
        });
        return Ok(report);
    }
    let manifest_txt = match serde_json::to_vec_pretty(&manifest) {
        Ok(t) => t,
        Err(e) => {
            let _ = fs::remove_dir_all(&backup_dir);
            return Err(format!("生成撤销清单失败，本次没有修改资源表：{e}"));
        }
    };
    if let Err(e) = fs::write(backup_dir.join("manifest.json"), &manifest_txt) {
        let _ = fs::remove_dir_all(&backup_dir);
        return Err(format!("无法写入撤销清单（{}），为避免误改，本次没有修改资源表", e));
    }
    if let Err(e) = store.save_dirty() {
        match rollback_manifest(root, &manifest, &backup_dir) {
            Ok(()) => {
                let _ = fs::remove_dir_all(&backup_dir);
                return Err(format!("写回资源表失败：{e}；已自动恢复到复制前的状态"));
            }
            Err(re) => {
                report.ok = false;
                report.notes.push(format!(
                    "写回资源表失败：{e}；自动恢复也失败：{re}。撤销清单已保留，请点「撤销上次导入」恢复"
                ));
                return Ok(report);
            }
        }
    }
    report.committed = true;
    report.rows = total;
    report.created.push(SeriesCreated {
        id: char_id,
        name: char_name,
        ok: true,
        slot: target,
        rows: total,
        note: format!("已复制为{}：共 {} 行", series_label(target), total),
    });
    let dirs = list_backup_dirs(root);
    for old in dirs.into_iter().skip(20) {
        let _ = fs::remove_dir_all(old);
    }
    Ok(report)
}

/// 删除某角色的一整套差分（该角色名下全部 別立ちN/別顔N 行，含锚点行）。
///
/// 原版行不受影响；写前整表备份、可撤销。删掉锚点行后游戏里这套差分就消失了，
/// 所以只允许从差分条的右键菜单整套删除，不提供逐格删锚点。
pub fn delete_series(root: &Path, char_id: i32, slot: i32) -> Result<SeriesReport, String> {
    if !(1..=IMG_INDEX_MAX).contains(&slot) {
        return Err(format!("只能删除 {} 到 {} 号差分；差分0 不能删", 1, IMG_INDEX_MAX));
    }
    let res = resources_dir(root);
    if !res.is_dir() {
        return Err(format!("找不到 resources 目录：{}", res.display()));
    }
    let char_name = series_scan(root)
        .ok()
        .and_then(|s| s.names.get(&char_id).cloned())
        .unwrap_or_else(|| format!("角色 {}", char_id));
    let mut report = SeriesReport {
        ok: true,
        committed: false,
        created: Vec::new(),
        rows: 0,
        backup_dir: String::new(),
        notes: Vec::new(),
    };
    let mut tables: Vec<(PathBuf, TableKind)> = Vec::new();
    collect_tables(&res, &mut tables);
    tables.sort_by(|a, b| a.0.cmp(&b.0));
    let mut hits: Vec<(PathBuf, TableKind)> = Vec::new();
    for (path, kind) in &tables {
        let Ok(bytes) = fs::read(path) else { continue };
        let (text, _, _) = decode_text(&bytes);
        let found = text.lines().any(|line| {
            parse_row(*kind, line)
                .map(|r| {
                    row_owner(&r.name) == Some(char_id)
                        && kind_series(&classify(&r.name).kind) == slot
                })
                .unwrap_or(false)
        });
        if found {
            hits.push((path.clone(), *kind));
        }
    }
    if hits.is_empty() {
        report.ok = false;
        report.created.push(SeriesCreated {
            id: char_id,
            name: char_name,
            ok: false,
            slot,
            rows: 0,
            note: "没有找到这套差分的登记行（可能已经删掉了）".to_string(),
        });
        return Ok(report);
    }

    let backup_dir = new_backup_dir(root)?;
    report.backup_dir = rel_to(root, &backup_dir);
    let mut manifest = Manifest {
        version: 1,
        created: now_secs(),
        label: format!("删除立绘差分（角色 {}：{}）", char_id, series_label(slot)),
        entries: Vec::new(),
        created_files: Vec::new(),
        owned_added: Vec::new(),
        undone: false,
    };
    let mut store = DocStore::new();
    let mut total = 0usize;
    for (path, kind) in &hits {
        if let Err(e) = ensure_backup(&mut manifest, &backup_dir, root, path) {
            report.notes.push(format!("备份 {} 失败：{}", rel_to(root, path), e));
            continue;
        }
        if let Err(e) = store.get(path) {
            report.notes.push(format!("读取 {} 失败：{}", rel_to(root, path), e));
            continue;
        }
        let doc = store.get(path).expect("刚读过");
        let before = doc.lines.len();
        doc.lines.retain(|line| {
            let Some(r) = parse_row(*kind, line) else { return true };
            if row_owner(&r.name) != Some(char_id) {
                return true;
            }
            kind_series(&classify(&r.name).kind) != slot
        });
        let removed = before - doc.lines.len();
        if removed > 0 {
            store.mark_dirty(path);
            total += removed;
        }
    }
    if total == 0 {
        let _ = fs::remove_dir_all(&backup_dir);
        report.ok = false;
        report.created.push(SeriesCreated {
            id: char_id,
            name: char_name,
            ok: false,
            slot,
            rows: 0,
            note: "没有删除任何登记行".to_string(),
        });
        return Ok(report);
    }
    let manifest_txt = match serde_json::to_vec_pretty(&manifest) {
        Ok(t) => t,
        Err(e) => {
            let _ = fs::remove_dir_all(&backup_dir);
            return Err(format!("生成撤销清单失败，本次没有修改资源表：{e}"));
        }
    };
    if let Err(e) = fs::write(backup_dir.join("manifest.json"), &manifest_txt) {
        let _ = fs::remove_dir_all(&backup_dir);
        return Err(format!("无法写入撤销清单（{}），为避免误改，本次没有修改资源表", e));
    }
    if let Err(e) = store.save_dirty() {
        match rollback_manifest(root, &manifest, &backup_dir) {
            Ok(()) => {
                let _ = fs::remove_dir_all(&backup_dir);
                return Err(format!("写回资源表失败：{e}；已自动恢复到删除前的状态"));
            }
            Err(re) => {
                report.ok = false;
                report.notes.push(format!(
                    "写回资源表失败：{e}；自动恢复也失败：{re}。撤销清单已保留，请点「撤销上次导入」恢复"
                ));
                return Ok(report);
            }
        }
    }
    report.committed = true;
    report.rows = total;
    report.created.push(SeriesCreated {
        id: char_id,
        name: char_name,
        ok: true,
        slot,
        rows: total,
        note: format!("已删除{}：共 {} 行", series_label(slot), total),
    });
    let dirs = list_backup_dirs(root);
    for old in dirs.into_iter().skip(20) {
        let _ = fs::remove_dir_all(old);
    }
    Ok(report)
}

// ---------------------------------------------------------------- 差分备注（img_index.db）

#[derive(serde::Serialize, Clone)]
pub struct SeriesRemark {
    pub slot: i32,
    pub remark: String,
}

#[derive(serde::Serialize, Clone)]
pub struct SeriesRemarks {
    pub supported: bool,
    pub items: Vec<SeriesRemark>,
    pub note: String,
}

fn remark_db_path(root: &Path) -> PathBuf {
    root.join("plugins").join("img_index.db")
}

/// 包名 → 游戏里悬停显示的文案，与 qol_tachie.ERB 的 IMG_GET_DISPLAY_NAME 一致。
/// 未知包名（用户自定义备注）原样返回。
fn pack_display_name(pack: &str) -> String {
    match pack {
        "kaoru" => "Kaoru绘改".to_string(),
        "dairi" => "Dairi绘改".to_string(),
        "申必人" => "申必人绘（华木流云出资约稿）".to_string(),
        "D红茶" => "D红茶绘".to_string(),
        "薮蛇" => "薮蛇绘".to_string(),
        "EagloV" => "猫包绘".to_string(),
        "youyumekun" => "妖梦君绘".to_string(),
        "fash" => "fash绘".to_string(),
        "Lune" => "Lune绘".to_string(),
        "Maiyatang" => "Maiyatang绘".to_string(),
        "4riON" => "4riON绘".to_string(),
        "Kridy" => "Kridy绘".to_string(),
        "HIDENORI" => "秀则绘".to_string(),
        "Isaac" => "Isaac绘".to_string(),
        "AS06MARKIV" => "AS06MARKIV绘".to_string(),
        "BIONIC" => "BIONIC绘".to_string(),
        "I13" => "I13绘".to_string(),
        "Busan" => "Busan绘".to_string(),
        "大爆发" => "仿大爆发绘".to_string(),
        "智灵奇传" => "仿智灵奇传绘".to_string(),
        "MUGEN" => "仿MUGEN绘".to_string(),
        "" => String::new(),
        other => other.to_string(),
    }
}

/// 读这个角色各差分的备注（img_index.db 的 chara_img_priority.pack_name）。
/// 4.980 没有这个库，返回 supported=false 让界面给出说明。
pub fn series_remarks(root: &Path, char_id: i32) -> Result<SeriesRemarks, String> {
    let db = remark_db_path(root);
    if !db.is_file() {
        return Ok(SeriesRemarks {
            supported: false,
            items: Vec::new(),
            note: "当前游戏没有 plugins/img_index.db（4.980 版不支持差分备注）".to_string(),
        });
    }
    let conn = rusqlite::Connection::open_with_flags(&db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|e| format!("读取差分备注失败：{e}"))?;
    let mut stmt = conn
        .prepare("SELECT pos, pack_name FROM chara_img_priority WHERE char_index = ?1 ORDER BY pos")
        .map_err(|e| format!("读取差分备注失败：{e}"))?;
    let rows = stmt
        .query_map(rusqlite::params![char_id], |row| {
            Ok((row.get::<_, i32>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(|e| format!("读取差分备注失败：{e}"))?;
    let mut items = Vec::new();
    for r in rows {
        let Ok((pos, pack)) = r else { continue };
        if !(1..=IMG_INDEX_MAX).contains(&pos) {
            continue;
        }
        let name = pack_display_name(pack.trim());
        if !name.is_empty() {
            items.push(SeriesRemark { slot: pos, remark: name });
        }
    }
    Ok(SeriesRemarks { supported: true, items, note: String::new() })
}

/// 设置某角色某差分的备注：写进 plugins/img_index.db 的 chara_img_priority.pack_name。
/// 游戏悬停「差分[N]」时显示「现在：<备注>」；空字符串 = 清除备注（回到 可选立绘N）。
/// 写前整库备份、写后登记撤销清单，撤销走 undo()。
pub fn set_series_remark(root: &Path, char_id: i32, slot: i32, remark: &str) -> Result<ImportReport, String> {
    if !(1..=IMG_INDEX_MAX).contains(&slot) {
        return Err(format!("只能给 {} 到 {} 号差分设置备注", 1, IMG_INDEX_MAX));
    }
    let cleaned: String = remark
        .trim()
        .chars()
        .map(|c| if c == '\r' || c == '\n' || c == '\t' { ' ' } else { c })
        .collect();
    if cleaned.chars().count() > 24 {
        return Err("备注最多 24 个字".to_string());
    }
    if cleaned.chars().any(|c| (c as u32) < 0x20 || c == '\u{7f}') {
        return Err("备注里不能有控制字符".to_string());
    }
    let db = remark_db_path(root);
    if !db.is_file() {
        return Err("当前游戏没有 plugins/img_index.db，无法写入差分备注（4.980 版不支持）".to_string());
    }
    let backup_dir = new_backup_dir(root)?;
    let mut manifest = Manifest {
        version: 1,
        created: now_secs(),
        label: format!("设置差分备注（角色 {}：差分{}）", char_id, slot),
        entries: Vec::new(),
        created_files: Vec::new(),
        owned_added: Vec::new(),
        undone: false,
    };
    if let Err(e) = ensure_backup(&mut manifest, &backup_dir, root, &db) {
        let _ = fs::remove_dir_all(&backup_dir);
        return Err(format!("备份差分索引库失败：{e}"));
    }
    if let Ok(txt) = serde_json::to_vec_pretty(&manifest) {
        let _ = fs::write(backup_dir.join("manifest.json"), txt);
    }
    let result = (|| -> Result<(), String> {
        let conn = rusqlite::Connection::open(&db).map_err(|e| format!("打开差分索引库失败：{e}"))?;
        let _ = conn.busy_timeout(std::time::Duration::from_millis(2000));
        conn.execute(
            "CREATE TABLE IF NOT EXISTS chara_img_priority (char_index INTEGER NOT NULL, pos INTEGER NOT NULL, pack_name TEXT DEFAULT '', PRIMARY KEY (char_index, pos))",
            [],
        )
        .map_err(|e| format!("写入差分备注失败：{e}"))?;
        conn.execute(
            "INSERT OR REPLACE INTO chara_img_priority (char_index, pos, pack_name) VALUES (?1, ?2, ?3)",
            rusqlite::params![char_id, slot, cleaned],
        )
        .map_err(|e| format!("写入差分备注失败（游戏可能正在运行，请先关闭游戏）：{e}"))?;
        Ok(())
    })();
    if let Err(e) = result {
        let _ = rollback_manifest(root, &manifest, &backup_dir);
        let _ = fs::remove_dir_all(&backup_dir);
        return Err(e);
    }
    let dirs = list_backup_dirs(root);
    for old in dirs.into_iter().skip(20) {
        let _ = fs::remove_dir_all(old);
    }
    Ok(ImportReport {
        ok: true,
        committed: true,
        done: 1,
        failed: 0,
        rows: 1,
        files: vec![rel_to(root, &db)],
        backup_dir: rel_to(root, &backup_dir),
        notes: Vec::new(),
        per_char: Vec::new(),
    })
}

// ---------------------------------------------------------------- 备份 / 清单

#[derive(serde::Serialize, serde::Deserialize, Clone)]
struct BackupEntry {
    path: String,
    backup: String,
}

#[derive(serde::Serialize, serde::Deserialize, Clone)]
struct Manifest {
    version: u32,
    created: u64,
    label: String,
    entries: Vec<BackupEntry>,
    created_files: Vec<String>,
    owned_added: Vec<String>,
    #[serde(default)]
    undone: bool,
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// 导入批次号用毫秒：同一秒内连着导两次（先全身后脸部）是真实用法，
/// 秒级时间戳会让两批写到同一个文件名上，第二批把第一批的图覆盖掉。
fn now_millis() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

fn backup_root(root: &Path) -> PathBuf {
    root.join(BACKUP_DIR_NAME).join("backup")
}

fn new_backup_dir(root: &Path) -> Result<PathBuf, String> {
    let base = backup_root(root);
    fs::create_dir_all(&base).map_err(|e| format!("创建备份目录失败：{e}"))?;
    let mut stamp = now_secs();
    loop {
        let d = base.join(stamp.to_string());
        if !d.exists() {
            fs::create_dir_all(&d).map_err(|e| format!("创建备份目录失败：{e}"))?;
            return Ok(d);
        }
        stamp += 1;
    }
}

fn list_backup_dirs(root: &Path) -> Vec<PathBuf> {
    let base = backup_root(root);
    let mut v: Vec<(u64, PathBuf)> = Vec::new();
    if let Ok(rd) = fs::read_dir(&base) {
        for ent in rd.flatten() {
            let p = ent.path();
            if !p.is_dir() {
                continue;
            }
            let ts = p
                .file_name()
                .and_then(|s| s.to_str())
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(0);
            v.push((ts, p));
        }
    }
    v.sort_by(|a, b| b.0.cmp(&a.0));
    v.into_iter().map(|x| x.1).collect()
}

// ---------------------------------------------------------------- 玩家资产清单（安卓解包器自愈豁免）

fn update_user_assets(root: &Path, add: &[String]) -> (Vec<String>, Option<String>) {
    let file = root.join("update").join("user-assets.txt");
    let mut lines: Vec<String> = Vec::new();
    if file.is_file() {
        let Ok(raw) = fs::read(&file) else {
            return (Vec::new(), Some("无法读取 update/user-assets.txt，本次没有修改这个文件".to_string()));
        };
        let (text, _, _) = decode_text(&raw);
        for l in text.replace("\r\n", "\n").split('\n') {
            let t = l.trim_end();
            if t.trim().is_empty() || t.trim_start().starts_with('#') {
                continue;
            }
            let ok = t.len() <= 512
                && (t.starts_with("resources/") || t.starts_with("sound/"))
                && !t.chars().any(|c| (c as u32) < 0x20 || c == '\u{7f}');
            if !ok {
                return (
                    Vec::new(),
                    Some(format!("清单中有不符合要求的条目。为避免误写，整份清单都未修改：{}", truncate(t, 60))),
                );
            }
            lines.push(t.to_string());
        }
    }

    let mut added = Vec::new();
    for a in add {
        if !lines.iter().any(|x| x == a) {
            lines.push(a.clone());
            added.push(a.clone());
        }
    }
    if added.is_empty() {
        return (Vec::new(), None);
    }
    if let Some(parent) = file.parent() {
        if let Err(e) = fs::create_dir_all(parent) {
            return (Vec::new(), Some(format!("创建 update 目录失败：{e}")));
        }
    }
    let mut text = String::from("# eratw 玩家资产清单：每行填写一个相对路径（resources/… 或 sound/…）\n");
    for l in &lines {
        text.push_str(l);
        text.push('\n');
    }
    match fs::write(&file, text.as_bytes()) {
        Ok(_) => (added, None),
        Err(e) => (Vec::new(), Some(format!("写入玩家资产清单失败：{e}"))),
    }
}

fn prune_user_assets(root: &Path, remove: &[String]) {
    let file = root.join("update").join("user-assets.txt");
    if !file.is_file() || remove.is_empty() {
        return;
    }
    let Ok(raw) = fs::read(&file) else { return };
    let (text, _, _) = decode_text(&raw);
    let mut out = String::new();
    for l in text.replace("\r\n", "\n").split('\n') {
        let t = l.trim_end();
        if t.trim().is_empty() {
            continue;
        }
        if t.starts_with('#') {
            out.push_str(t);
            out.push('\n');
            continue;
        }
        if remove.iter().any(|r| r == t) {
            continue;
        }
        out.push_str(t);
        out.push('\n');
    }
    let _ = fs::write(&file, out.as_bytes());
}

fn truncate(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        s.chars().take(n).collect::<String>() + "…"
    }
}

// ---------------------------------------------------------------- 逐表文档仓

/// 一次导入里打开的资源表集合。
///
/// 之所以要「仓」而不是两个变量：逐格导入的目标行可能分散在多张表上（主表 + 第三方替换套表），
/// 每张表各自备份、各自写回，**没改过的表一律不落盘**（避免无意义的字节改写）。
struct DocStore {
    docs: Vec<(PathBuf, TextDoc, bool)>,
}

impl DocStore {
    fn new() -> DocStore {
        DocStore { docs: Vec::new() }
    }

    fn get(&mut self, path: &Path) -> Result<&mut TextDoc, String> {
        if let Some(i) = self.docs.iter().position(|(p, _, _)| p == path) {
            return Ok(&mut self.docs[i].1);
        }
        let doc = TextDoc::load(path)?;
        self.docs.push((path.to_path_buf(), doc, false));
        Ok(&mut self.docs.last_mut().expect("刚 push 过").1)
    }

    fn mark_dirty(&mut self, path: &Path) {
        if let Some(i) = self.docs.iter().position(|(p, _, _)| p == path) {
            self.docs[i].2 = true;
        }
    }

    fn dirty_paths(&self) -> Vec<PathBuf> {
        self.docs
            .iter()
            .filter(|(_, _, dirty)| *dirty)
            .map(|(p, _, _)| p.clone())
            .collect()
    }

    fn save_dirty(&self) -> Result<(), String> {
        for (p, doc, dirty) in &self.docs {
            if *dirty {
                doc.save(p)?;
            }
        }
        Ok(())
    }
}

/// 表第一次要被改之前整份备份（撤销时整体还原）。同一张表只备一次。
fn ensure_backup(
    manifest: &mut Manifest,
    backup_dir: &Path,
    root: &Path,
    csv: &Path,
) -> Result<(), String> {
    let rel = rel_to(root, csv);
    if manifest.entries.iter().any(|e| e.path == rel) {
        return Ok(());
    }
    let bname = format!("csv-{}.bak", manifest.entries.len());
    fs::copy(csv, backup_dir.join(&bname)).map_err(|e| format!("备份 {} 失败：{e}", rel))?;
    manifest.entries.push(BackupEntry { path: rel, backup: bname });
    Ok(())
}

/// 某个失败角色这次写下的图要撤回：删盘、从撤销清单里去掉，别留下孤图。
fn cleanup_item_files(root: &Path, files: &[String], manifest: &mut Manifest, owned: &mut Vec<String>) {
    for f in files {
        if let Some(p) = safe_rel_join(root, f) {
            let _ = fs::remove_file(&p);
        }
    }
    manifest.created_files.retain(|x| !files.iter().any(|f| f == x));
    owned.retain(|x| !files.iter().any(|f| f == x));
}

/// 相对路径安全拼接：拒绝绝对路径、`..`、盘符前缀，防止损坏的撤销清单指到游戏目录外。
fn safe_rel_join(root: &Path, rel: &str) -> Option<PathBuf> {
    use std::path::Component;
    let norm = rel.replace('\\', "/");
    let p = Path::new(&norm);
    if p.is_absolute() {
        return None;
    }
    for c in p.components() {
        if !matches!(c, Component::Normal(_)) {
            return None;
        }
    }
    if norm.trim().is_empty() {
        return None;
    }
    Some(root.join(p))
}

/// 写表失败时把已经落盘/备份的表整份还原，并删掉本次写的图；任何一步失败都算回滚失败。
fn rollback_manifest(root: &Path, manifest: &Manifest, backup_dir: &Path) -> Result<(), String> {
    let mut errs: Vec<String> = Vec::new();
    for e in &manifest.entries {
        let Some(dst) = safe_rel_join(root, &e.path) else {
            errs.push(format!("路径格式不符合要求：{}", e.path));
            continue;
        };
        let src = backup_dir.join(&e.backup);
        if let Err(err) = fs::copy(&src, &dst) {
            errs.push(format!("恢复 {} 失败：{}", e.path, err));
        }
    }
    for f in &manifest.created_files {
        if let Some(p) = safe_rel_join(root, f) {
            if let Err(err) = fs::remove_file(&p) {
                if p.exists() {
                    errs.push(format!("删除导入图片 {} 失败：{}", f, err));
                }
            }
        }
    }
    if errs.is_empty() {
        Ok(())
    } else {
        Err(errs.join("；"))
    }
}

// ---------------------------------------------------------------- 导入主流程

pub fn import(root: &Path, items: &[ItemInput], size: u32, use_stand_as_face: bool) -> Result<ImportReport, String> {
    let size = size.clamp(96, 1024);
    if items.is_empty() {
        return Err("没有要导入的图片".to_string());
    }
    let res = resources_dir(root);
    let (stand_csv_path, face_csv_path) = locate_tables(&res)?;
    let stand_dir = stand_csv_path
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| res.join("初期立绘"));

    let import_dir = stand_dir.join(IMPORT_SUBDIR);
    fs::create_dir_all(&import_dir).map_err(|e| format!("创建导入目录失败：{e}"))?;
    // 脸图表可能与立绘表不在同一层（第三方整合包会这么摆）；csv 里的文件名是相对
    // **该 csv 所在目录**解析的（AppContents.cs:290/332），所以那一层也得有图。
    let face_dir = face_csv_path
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| stand_dir.clone());
    let face_import_dir = face_dir.join(IMPORT_SUBDIR);
    if face_dir != stand_dir {
        fs::create_dir_all(&face_import_dir).map_err(|e| format!("创建脸图导入目录失败：{e}"))?;
    }
    let stamp = now_millis();
    let backup_dir = new_backup_dir(root)?;
    let mut manifest = Manifest {
        version: 1,
        created: now_secs(),
        label: format!("导入 {} 个角色的立绘", items.len()),
        entries: Vec::new(),
        created_files: Vec::new(),
        owned_added: Vec::new(),
        undone: false,
    };

    // 改之前整表备份（撤销时整体还原）。逐格导入时目标行可能在某张第三方表里，
    // 那种表在真正要改它之前再补一份（ensure_backup 按路径去重）。
    ensure_backup(&mut manifest, &backup_dir, root, &stand_csv_path)?;
    ensure_backup(&mut manifest, &backup_dir, root, &face_csv_path)?;
    let same_doc = face_csv_path == stand_csv_path;
    // 这次导入碰到的所有资源表（主表 + 逐格勾到的第三方表），各自备份、各自回写
    let mut store = DocStore::new();
    let mut report = ImportReport {
        ok: true,
        committed: false,
        done: 0,
        failed: 0,
        rows: 0,
        files: Vec::new(),
        backup_dir: rel_to(root, &backup_dir),
        notes: Vec::new(),
        per_char: Vec::new(),
    };

    let mut owned: Vec<String> = Vec::new();
    let mut slot_no: std::collections::HashMap<i32, u32> = std::collections::HashMap::new();

    for it in items {
        let bytes = match base64_decode(&it.image_b64) {
            Ok(b) => b,
            Err(e) => {
                report.failed += 1;
                report.ok = false;
                report.per_char.push(FileResult { id: it.id, name: it.name.clone(), ok: false, note: e });
                continue;
            }
        };
        let norm = match crate::imaging::normalize(&bytes, size) {
            Ok(n) => n,
            Err(e) => {
                report.failed += 1;
                report.ok = false;
                report.per_char.push(FileResult { id: it.id, name: it.name.clone(), ok: false, note: e });
                continue;
            }
        };

        // 文件名必须**跨批次唯一**：同一角色可能分几次导入（先全身、后脸部），
        // 复用同名文件会把上一批的图覆盖掉，而上一批的行还指着它。
        // 所以用「导入批次时间戳 + 批内序号」：<id>_<stamp>.png / <id>_<stamp>_2.png
        let slot_idx = {
            let n = slot_no.entry(it.id).or_insert(0);
            let cur = *n;
            *n += 1;
            cur
        };
        let base = if slot_idx == 0 {
            format!("{}_{}", it.id, stamp)
        } else {
            format!("{}_{}_{}", it.id, stamp, slot_idx)
        };
        // 逐格导入：行名白名单决定改哪几行；行在**哪张表**由表本身决定（可能是第三方替换套表）
        let names: Vec<String> = it
            .selection
            .as_ref()
            .map(|s| s.names.clone())
            .unwrap_or_default();

        let mut rows_here: usize = 0;
        // 这张图本次写进盘的文件（相对游戏根）：失败时要撤回，别在 `_导入/` 里留孤图
        let mut created_this_item: Vec<String> = Vec::new();

        if !names.is_empty() {
            let targets = tables_with_rows(&res, it.id, &names);
            if targets.is_empty() {
                report.failed += 1;
                report.ok = false;
                report.per_char.push(FileResult {
                    id: it.id,
                    name: it.name.clone(),
                    ok: false,
                    note: format!("资源表中找不到已勾选的 {} 个格子（可能已被其他工具修改），本次没有修改资源表", names.len()),
                });
                continue;
            }
            let sel = Some(Selection { names: names.clone(), ..Default::default() });
            let mut wrote_dirs: Vec<PathBuf> = Vec::new();
            for table in targets {
                let Some(kind) = table_kind_of(&table) else { continue };
                let dir = table.parent().map(|p| p.to_path_buf()).unwrap_or_else(|| res.clone());
                // 每张表那一层都要有这张图；同一个目录只写一份。
                if !wrote_dirs.iter().any(|d| d == &dir) {
                    let abs = dir.join(IMPORT_SUBDIR).join(format!("{}.png", base));
                    if let Some(parent) = abs.parent() {
                        if let Err(e) = fs::create_dir_all(parent) {
                            report.notes.push(format!("创建导入目录失败（{}）：{}", rel_to(root, parent), e));
                            continue;
                        }
                    }
                    if let Err(e) = fs::write(&abs, &norm.png) {
                        report.notes.push(format!("写入图片失败（{}）：{}", rel_to(root, &abs), e));
                        continue;
                    }
                    let rel_created = rel_to(root, &abs);
                    manifest.created_files.push(rel_created.clone());
                    owned.push(rel_created.clone());
                    created_this_item.push(rel_created);
                    wrote_dirs.push(dir.clone());
                }
                // 表里文件名写法：csv 相对表所在目录；xml 相对 resources（带目录前缀）
                let rel_file = import_rel(kind, &res, &dir, &base);
                if let Err(e) = ensure_backup(&mut manifest, &backup_dir, root, &table) {
                    report.notes.push(format!("备份 {} 失败，本次没有修改这张表：{}", rel_to(root, &table), e));
                    continue;
                }
                let n = match store.get(&table) {
                    Ok(doc) => patch_rows(doc, kind, it.id, &rel_file, size, &[], &sel),
                    Err(e) => {
                        report.notes.push(format!("无法读取资源表 {}：{}", rel_to(root, &table), e));
                        continue;
                    }
                };
                if n > 0 {
                    store.mark_dirty(&table);
                    rows_here += n;
                }
            }
            if rows_here == 0 {
                cleanup_item_files(root, &created_this_item, &mut manifest, &mut owned);
                report.failed += 1;
                report.ok = false;
                report.per_char.push(FileResult {
                    id: it.id,
                    name: it.name.clone(),
                    ok: false,
                    note: "这张图片没有写入任何一行（可能是写入文件或修改表格失败，请看上面的提示）".to_string(),
                });
                continue;
            }
        } else {
            // 旧桶导入（CLI 不带 rows: / 老调用方）：只改主表两张，行为与旧版逐字节一致
            let stand_type = table_kind_of(&stand_csv_path).unwrap_or(TableKind::Csv);
            let face_type = table_kind_of(&face_csv_path).unwrap_or(TableKind::Csv);
            let stand_rel = import_rel(stand_type, &res, &stand_dir, &base);
            let stand_abs = import_dir.join(format!("{}.png", base));
            if let Err(e) = fs::write(&stand_abs, &norm.png) {
                report.failed += 1;
                report.ok = false;
                report.per_char.push(FileResult { id: it.id, name: it.name.clone(), ok: false, note: format!("写入图片失败：{e}") });
                continue;
            }
            let rel_stand = rel_to(root, &stand_abs);
            manifest.created_files.push(rel_stand.clone());
            owned.push(rel_stand.clone());
            created_this_item.push(rel_stand);

            // 脸图：有独立脸稿就用它，没有就复用立绘（只给一张图是最常见的情况）。
            // 两张资源表不在同一层时，脸图那一层也要落一份同名文件，否则那层的 csv 指不到图。
            let has_own_face = it.face_b64.as_ref().map(|s| !s.is_empty()).unwrap_or(false);
            let face_png: Vec<u8> = if has_own_face {
                match base64_decode(it.face_b64.as_deref().unwrap_or(""))
                    .and_then(|b| crate::imaging::normalize(&b, size))
                {
                    Ok(n2) => n2.png,
                    Err(e) => {
                        report
                            .notes
                            .push(format!("角色 {}({}) 的脸部特写图片未能使用：{}；已改用全身立绘", it.id, it.name, e));
                        norm.png.clone()
                    }
                }
            } else {
                norm.png.clone()
            };

            let face_rel = if has_own_face || face_dir != stand_dir {
                let p = face_import_dir.join(format!("{}_顔.png", base));
                match fs::write(&p, &face_png) {
                    Ok(_) => {
                        let rel_face = rel_to(root, &p);
                        manifest.created_files.push(rel_face.clone());
                        owned.push(rel_face.clone());
                        created_this_item.push(rel_face);
                        import_rel(face_type, &res, &face_dir, &format!("{}_顔", base))
                    }
                    Err(e) => {
                        report
                            .notes
                            .push(format!("角色 {}({}) 的脸部特写图片写入失败：{}", it.id, it.name, e));
                        stand_rel.clone()
                    }
                }
            } else {
                let _ = use_stand_as_face;
                stand_rel.clone()
            };

            // 立绘表
            let mut n0 = 0usize;
            match store.get(&stand_csv_path) {
                Ok(doc) => {
                    n0 += patch_rows(doc, stand_type, it.id, &stand_rel, size, &[], &it.selection);
                    if !has_rows(doc, stand_type, it.id, "立絵_") {
                        n0 += append_rows_for(doc, stand_type, it.id, &stand_rel, size, "立絵", &it.selection);
                    }
                }
                Err(e) => report.notes.push(format!("无法读取立绘表：{e}")),
            }
            if n0 > 0 {
                store.mark_dirty(&stand_csv_path);
                rows_here += n0;
            }

            // 脸图表（同一张表时就在同一份文档上再改一遍）
            let face_csv = if same_doc { &stand_csv_path } else { &face_csv_path };
            let mut n1 = 0usize;
            match store.get(face_csv) {
                Ok(doc) => {
                    n1 += patch_rows(doc, face_type, it.id, &face_rel, size, &["顔絵_"], &it.selection);
                    if !has_rows(doc, face_type, it.id, "顔絵_") {
                        n1 += append_rows_for(doc, face_type, it.id, &face_rel, size, "顔絵", &it.selection);
                    }
                }
                Err(e) => report.notes.push(format!("无法读取脸图表：{e}")),
            }
            if n1 > 0 {
                store.mark_dirty(face_csv);
                rows_here += n1;
            }
            if rows_here == 0 {
                cleanup_item_files(root, &created_this_item, &mut manifest, &mut owned);
                report.failed += 1;
                report.ok = false;
                report.per_char.push(FileResult {
                    id: it.id,
                    name: it.name.clone(),
                    ok: false,
                    note: "这张图片没有匹配到可修改的行，请检查勾选项".to_string(),
                });
                continue;
            }
        }
        report.rows += rows_here;
        report.done += 1;
        report.per_char.push(FileResult {
            id: it.id,
            name: it.name.clone(),
            ok: true,
            note: format!("{}×{} → {}×{}，修改 {} 行", norm.src_w, norm.src_h, norm.out_w, norm.out_h, rows_here),
        });
    }

    if report.done == 0 {
        // 全失败时把可能残留的图也清掉，再删备份目录
        for f in &manifest.created_files {
            if let Some(p) = safe_rel_join(root, f) {
                let _ = fs::remove_file(&p);
            }
        }
        let _ = fs::remove_dir_all(&backup_dir);
        return Ok(report);
    }

    // 先把撤销清单落盘，再写回资源表：哪怕中途出错/崩溃，也能靠这份清单整表还原。
    // 清单写不下去就绝不动表——没有撤销记录的修改不能落盘。
    let manifest_txt = match serde_json::to_vec_pretty(&manifest) {
        Ok(t) => t,
        Err(e) => {
            for f in &manifest.created_files {
                if let Some(p) = safe_rel_join(root, f) {
                    let _ = fs::remove_file(&p);
                }
            }
            let _ = fs::remove_dir_all(&backup_dir);
            return Err(format!("生成撤销清单失败。为避免误改，本次没有修改资源表：{e}"));
        }
    };
    if let Err(e) = fs::write(backup_dir.join("manifest.json"), &manifest_txt) {
        for f in &manifest.created_files {
            if let Some(p) = safe_rel_join(root, f) {
                let _ = fs::remove_file(&p);
            }
        }
        let _ = fs::remove_dir_all(&backup_dir);
        return Err(format!("无法写入撤销清单（{}），为避免误改，本次没有修改资源表", e));
    }

    // 只回写真正改过的表（外来的第三方表不会被动）
    if let Err(e) = store.save_dirty() {
        match rollback_manifest(root, &manifest, &backup_dir) {
            Ok(()) => {
                let _ = fs::remove_dir_all(&backup_dir);
                return Err(format!("写回资源表失败：{e}；已自动恢复到导入前的状态"));
            }
            Err(re) => {
                report.ok = false;
                report.committed = false;
                report.notes.push(format!(
                    "写回资源表失败：{e}；自动恢复也失败：{re}。撤销清单已保留，请点「撤销上次导入」恢复"
                ));
                return Ok(report);
            }
        }
    }
    report.committed = true;
    let mut touched: Vec<String> = store.dirty_paths().iter().map(|p| rel_to(root, p)).collect();
    touched.sort();
    touched.dedup();
    report.files = touched.clone();
    owned.extend(touched);
    // 安卓：进玩家资产清单，否则下次启动解包器会按字节数把玩家图打回官方版。
    // PC 版没有这套自愈机制，也不该在游戏根里凭空多出一个 update/ 目录 ⇒ 只在
    // 「安卓」或「清单已存在」两种情况下维护它。
    let ledger = root.join("update").join("user-assets.txt");
    let (added, warn) = if cfg!(target_os = "android") || ledger.is_file() {
        update_user_assets(root, &owned)
    } else {
        (Vec::new(), None)
    };
    if let Some(w) = warn {
        report.notes.push(w);
    }
    manifest.owned_added = added;

    if let Ok(txt) = serde_json::to_vec_pretty(&manifest) {
        if let Err(e) = fs::write(backup_dir.join("manifest.json"), txt) {
            report
                .notes
                .push(format!("补充撤销清单中的玩家资产记录失败（不影响资源表恢复）：{e}"));
        }
    }

    // 只保留最近 20 份备份
    let dirs = list_backup_dirs(root);
    for old in dirs.into_iter().skip(20) {
        let _ = fs::remove_dir_all(old);
    }

    Ok(report)
}

/// 编辑已登记的格子：clear = 恢复指向原版图；delete = 删除登记行。
/// 只接受具名角色的替换差分行（別立ちN / 別顔N），不碰原版 立絵/顔絵，
/// 避免用户误把游戏自带立绘删掉。写前整表备份，撤销复用 undo()。
pub fn edit_slots(root: &Path, char_id: i32, names: &[String], mode: &str) -> Result<ImportReport, String> {
    if names.is_empty() {
        return Err("没有要编辑的格子".to_string());
    }
    if mode != "clear" && mode != "delete" {
        return Err("不支持的编辑方式".to_string());
    }
    let res = resources_dir(root);
    if !res.is_dir() {
        return Err(format!("找不到 resources 目录：{}", res.display()));
    }
    let mut report = ImportReport {
        ok: true,
        committed: false,
        done: 0,
        failed: 0,
        rows: 0,
        files: Vec::new(),
        backup_dir: String::new(),
        notes: Vec::new(),
        per_char: Vec::new(),
    };
    let want: std::collections::HashSet<String> = names.iter().map(|n| n.to_lowercase()).collect();

    // 收集要改的行：表 → 行索引。
    let mut tables: Vec<(PathBuf, TableKind)> = Vec::new();
    collect_tables(&res, &mut tables);
    tables.sort_by(|a, b| a.0.cmp(&b.0));

    // clear 要恢复成「导入前的原版图」。必须从备份里读：当前表已经被改过了。
    let originals: std::collections::HashMap<String, RowRef> = if mode == "clear" {
        let mut map = std::collections::HashMap::new();
        // list_backup_dirs 按时间戳降序（新→旧，skip(20) 裁剪依赖该顺序）；
        // 这里要的是最早备份里的原始行，必须反过来按旧→新遍历，让 or_insert 保留
        // 最早出现的那一行，否则多次导入后清除会恢复成上一次导入图而非原版图。
        for d in list_backup_dirs(root).into_iter().rev() {
            let Ok(raw) = fs::read(d.join("manifest.json")) else { continue };
            let Ok(m) = serde_json::from_slice::<Manifest>(&raw) else { continue };
            for (i, e) in m.entries.iter().enumerate() {
                let Ok(raw) = fs::read(d.join(format!("csv-{}.bak", i))) else { continue };
                let (text, _, _) = decode_text(&raw);
                let kind = table_kind_of(&root.join(&e.path)).unwrap_or(TableKind::Csv);
                for line in text.lines() {
                    let Some(r) = parse_row(kind, line) else { continue };
                    map.entry(r.name.to_lowercase()).or_insert(r);
                }
            }
        }
        map
    } else {
        std::collections::HashMap::new()
    };

    let backup_dir = new_backup_dir(root)?;
    report.backup_dir = rel_to(root, &backup_dir);
    let mut manifest = Manifest {
        version: 1,
        created: now_secs(),
        label: format!("{}（{}）", if mode == "clear" { "清除格子" } else { "删除格子" }, char_id),
        entries: Vec::new(),
        created_files: Vec::new(),
        owned_added: Vec::new(),
        undone: false,
    };
    let mut store = DocStore::new();

    for (path, kind) in &tables {
        let Ok(bytes) = fs::read(path) else { continue };
        let (text, _, _) = decode_text(&bytes);
        let mut hit_any = false;
        for line in text.lines() {
            let Some(row) = parse_row(*kind, line) else { continue };
            if !want.contains(&row.name.to_lowercase()) {
                continue;
            }
            // 删除时保护原版行；清除时原版行可以恢复成导入前的图
            if mode == "delete" {
                let cls = classify(&row.name);
                if matches!(cls.kind.as_str(), "立絵" | "顔絵" | "highres") {
                    report.notes.push(format!("跳过原版行：{}", row.name));
                    continue;
                }
            }
            if row_owner(&row.name) != Some(char_id) {
                continue;
            }
            hit_any = true;
        }
        if !hit_any {
            continue;
        }
        if let Err(e) = ensure_backup(&mut manifest, &backup_dir, root, path) {
            report.notes.push(format!("备份 {} 失败：{}", rel_to(root, path), e));
            continue;
        }
        if let Err(e) = store.get(path) {
            report.notes.push(format!("读取 {} 失败：{}", rel_to(root, path), e));
            continue;
        }
        let doc = store.get(path).expect("刚读过");
        let mut changed = 0usize;
        if mode == "delete" {
            doc.lines.retain(|line| {
                let Some(r) = parse_row(*kind, line) else { return true };
                if !want.contains(&r.name.to_lowercase()) {
                    return true;
                }
                let cls = classify(&r.name);
                if matches!(cls.kind.as_str(), "立絵" | "顔絵" | "highres") {
                    report.notes.push(format!("跳过原版行：{}", r.name));
                    return true;
                }
                // 锚点行（服_通常_{id}）是游戏认这套差分的据点，删了整套差分会消失
                if r.name.ends_with(&format!("_服_通常_{}", char_id)) {
                    report.notes.push(format!("跳过锚点行（删掉整套差分会消失）：{}", r.name));
                    return true;
                }
                row_owner(&r.name) == Some(char_id) && { changed += 1; false }
            });
        } else {
            for line in doc.lines.iter_mut() {
                let Some(r) = parse_row(*kind, line) else { continue };
                if !want.contains(&r.name.to_lowercase()) {
                    continue;
                }
                if row_owner(&r.name) != Some(char_id) {
                    continue;
                }
                let cls = classify(&r.name);
                // 原版行恢复成自己导入前的样子；替换行映射回原版名
                let orig = if matches!(cls.kind.as_str(), "立絵" | "顔絵" | "highres") {
                    r.name.clone()
                } else if cls.kind.starts_with("別顔") {
                    format!("顔絵{}", &r.name[cls.kind.len()..])
                } else {
                    format!("立絵{}", &r.name[cls.kind.len()..])
                };
                let Some(src) = originals.get(&orig.to_lowercase()) else {
                    report.notes.push(format!("找不到原版行 {}，跳过 {}", orig, r.name));
                    continue;
                };
                let rel_file = r.file.clone();
                let replaced = match *kind {
                    TableKind::Csv => {
                        let Some(parts) = data_line(line) else { continue };
                        let mut out = vec![
                            r.name.clone(), src.file.clone(),
                            src.x.to_string(), src.y.to_string(),
                            src.w.to_string(), src.h.to_string(),
                        ];
                        for t in parts.iter().skip(6) { out.push(t.clone()); }
                        Some(out.join(","))
                    }
                    TableKind::Xml => {
                        let Some(mut next) = set_xml_attr(line, "src", &src.file) else { continue };
                        next = set_xml_attr(&next, "param", &format!("{},{},{},{}", src.x, src.y, src.w, src.h)).unwrap_or(next);
                        Some(next)
                    }
                };
                if let Some(next) = replaced {
                    if next != *line {
                        *line = next;
                        changed += 1;
                        if is_patched_file(&rel_file) {
                            report.files.push(rel_file);
                        }
                    }
                }
            }
        }
        if changed > 0 {
            store.mark_dirty(path);
            report.rows += changed;
            report.done += 1;
        }
    }

    if report.rows == 0 {
        report.ok = false;
        report.failed = 1;
        report.per_char.push(FileResult {
            id: char_id,
            name: format!("角色 {}", char_id),
            ok: false,
            note: "这些格子没有改动（可能已经恢复原版，或行名不存在）".to_string(),
        });
        return Ok(report);
    }
    store.save_dirty()?;
    if let Ok(txt) = serde_json::to_vec_pretty(&manifest) {
        let _ = fs::write(backup_dir.join("manifest.json"), txt);
    }
    report.committed = true;
    report.per_char.push(FileResult {
        id: char_id,
        name: format!("角色 {}", char_id),
        ok: true,
        note: format!("{} {} 个格子", if mode == "clear" { "清除" } else { "删除" }, report.rows),
    });
    let dirs = list_backup_dirs(root);
    for old in dirs.into_iter().skip(20) {
        let _ = fs::remove_dir_all(old);
    }
    Ok(report)
}

pub fn undo(root: &Path) -> Result<ImportReport, String> {
    let dirs = list_backup_dirs(root);
    let mut target: Option<(PathBuf, Manifest)> = None;
    for d in dirs {
        let mp = d.join("manifest.json");
        let Ok(raw) = fs::read(&mp) else { continue };
        let Ok(m) = serde_json::from_slice::<Manifest>(&raw) else { continue };
        if m.undone {
            continue;
        }
        target = Some((d, m));
        break;
    }
    let Some((dir, mut manifest)) = target else {
        return Err("没有可以撤销的导入记录".to_string());
    };

    let mut report = ImportReport {
        ok: true,
        committed: false,
        done: 0,
        failed: 0,
        rows: 0,
        files: Vec::new(),
        backup_dir: rel_to(root, &dir),
        notes: Vec::new(),
        per_char: Vec::new(),
    };

    let mut restored = 0usize;
    for e in &manifest.entries {
        let Some(dst) = safe_rel_join(root, &e.path) else {
            report.ok = false;
            report.notes.push(format!("撤销清单中的路径不符合要求：{}", e.path));
            continue;
        };
        // 备份文件名只能是单个文件名，防止清单被改后指到别处
        let bname = e.backup.replace('\\', "/");
        if bname.contains('/') || bname.is_empty() || bname == ".." || bname == "." {
            report.ok = false;
            report.notes.push(format!("备份文件名不符合要求：{}", e.backup));
            continue;
        }
        let src = dir.join(&bname);
        match fs::copy(&src, &dst) {
            Ok(_) => {
                restored += 1;
                report.files.push(e.path.clone());
            }
            Err(err) => {
                report.ok = false;
                report.notes.push(format!("恢复 {} 失败：{}", e.path, err));
            }
        }
    }
    // 只要有一张表没还原成功，就保留写入的图和撤销记录，允许再点一次撤销重试。
    if report.ok {
        for f in &manifest.created_files {
            let Some(p) = safe_rel_join(root, f) else { continue };
            if let Err(err) = fs::remove_file(&p) {
                if p.exists() {
                    report.notes.push(format!("删除导入图片 {} 失败：{}", f, err));
                }
            }
        }
        prune_user_assets(root, &manifest.owned_added);
        manifest.undone = true;
        if let Ok(txt) = serde_json::to_vec_pretty(&manifest) {
            let _ = fs::write(dir.join("manifest.json"), txt);
        }
    }
    report.done = restored;
    report.committed = report.ok;
    Ok(report)
}


// ---------------------------------------------------------------- 素材包导出（手机内嵌数据用）

/// 把处理好的图打成一个「素材包」zip：游戏根进不去的时候（安卓移植包把数据解在应用私有目录），
/// 玩家可以用游戏自带的「素材导入」把这个 zip 塞进去。
///
/// 包里带一份**补充资源表**（不是替换原表）：资源名与语料一致（立絵_服_通常_<id> / 顔絵_…），
/// 所以原本没有立绘的角色一定能生效；原本已经有立绘的角色，两张表同名同帧时谁后加载谁赢
/// （引擎是 INSERT OR REPLACE，见 AppContents.cs:270），这条不确定性在包内说明里写明。
pub fn export_pack(out_dir: &Path, items: &[ItemInput], size: u32) -> Result<String, String> {
    let mut created: Option<PathBuf> = None;
    let r = export_pack_inner(out_dir, items, size, &mut created);
    if r.is_err() {
        if let Some(p) = created {
            let _ = fs::remove_file(&p);
        }
    }
    r
}

fn export_pack_inner(
    out_dir: &Path,
    items: &[ItemInput],
    size: u32,
    created: &mut Option<PathBuf>,
) -> Result<String, String> {
    use std::io::Write;
    let size = size.clamp(96, 1024);
    if items.is_empty() {
        return Err("没有要打包的图片".to_string());
    }
    fs::create_dir_all(out_dir).map_err(|e| format!("创建输出目录失败：{e}"))?;
    let mut stamp = now_millis();
    let mut zip_path = out_dir.join(format!("立绘包-{}.zip", stamp));
    while zip_path.exists() {
        stamp += 1;
        zip_path = out_dir.join(format!("立绘包-{}.zip", stamp));
    }
    *created = Some(zip_path.clone());
    let file = fs::File::create(&zip_path).map_err(|e| format!("创建 zip 失败：{e}"))?;
    let mut zip = zip::ZipWriter::new(file);
    let opt = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);

    let mut csv = String::new();
    csv.push_str(";立绘邮差补充资源表（资源名,文件,x,y,width,height）\r\n");
    csv.push_str(";本表只添加资源名，不覆盖游戏原有行；同名行的最终顺序由引擎的 INSERT OR REPLACE 决定。\r\n");

    let mut done = 0usize;
    let stamp = now_millis();
    let mut slot_no: std::collections::HashMap<i32, u32> = std::collections::HashMap::new();
    for it in items {
        let bytes = match base64_decode(&it.image_b64) {
            Ok(b) => b,
            Err(_) => continue,
        };
        let Ok(norm) = crate::imaging::normalize(&bytes, size) else { continue };
        let slot_idx = {
            let n = slot_no.entry(it.id).or_insert(0);
            let cur = *n;
            *n += 1;
            cur
        };
        let base = if slot_idx == 0 {
            format!("{}_{}", it.id, stamp)
        } else {
            format!("{}_{}_{}", it.id, stamp, slot_idx)
        };
        let entry = format!("resources/初期立绘/{}/{}.png", IMPORT_SUBDIR, base);
        zip.start_file(entry, opt).map_err(|e| format!("写入 zip 失败：{e}"))?;
        zip.write_all(&norm.png).map_err(|e| format!("写入 zip 失败：{e}"))?;
        // 场合白名单同样生效：逐格勾选时只登记勾到的那几格；没勾名字才退回三轴/默认组合。
        let names: Vec<&str> = match it.selection.as_ref() {
            Some(s) if !s.names.is_empty() => s.names.iter().map(|x| x.as_str()).collect(),
            _ => Vec::new(),
        };
        if !names.is_empty() {
            let mut seen = std::collections::HashSet::new();
            for n in names {
                if !seen.insert(n) {
                    continue;
                }
                csv.push_str(&format!(
                    "{},_导入/{}.png,0,0,{},{}\r\n",
                    n, base, size, size
                ));
            }
            done += 1;
            continue;
        }
        let kinds: Vec<&str> = match it.selection.as_ref() {
            Some(s) if !s.kinds.is_empty() => s.kinds.iter().map(|x| x.as_str()).collect(),
            _ => vec!["立絵", "顔絵"],
        };
        let clothes: Vec<&str> = match it.selection.as_ref() {
            Some(s) if !s.clothes.is_empty() => {
                let mut v: Vec<&str> = Vec::new();
                if s.clothes.iter().any(|c| c == "服") {
                    v.push("服");
                }
                if s.clothes.iter().any(|c| c == "裸") {
                    v.push("裸");
                }
                v
            }
            _ => vec!["服", "裸"],
        };
        let faces: Vec<&str> = match it.selection.as_ref() {
            Some(s) if !s.faces.is_empty() => s
                .faces
                .iter()
                .filter(|f| matches!(f.as_str(), "通常" | "笑顔" | "憤怒"))
                .map(|f| f.as_str())
                .collect(),
            _ => vec!["通常", "笑顔", "憤怒"],
        };
        for k in &kinds {
            for c in &clothes {
                for f in &faces {
                    csv.push_str(&format!(
                        "{}_{}_{}_{},_导入/{}.png,0,0,{},{}\r\n",
                        k, c, f, it.id, base, size, size
                    ));
                }
            }
        }
        done += 1;
    }
    if done == 0 {
        return Err("没有可处理的图片".to_string());
    }

    let mut csv_bytes = vec![0xEF, 0xBB, 0xBF];
    csv_bytes.extend_from_slice(csv.as_bytes());
    zip.start_file("resources/初期立绘/立绘邮差.csv", opt)
        .map_err(|e| format!("写入 zip 失败：{e}"))?;
    zip.write_all(&csv_bytes).map_err(|e| format!("写入 zip 失败：{e}"))?;

    let readme = "立绘邮差素材包\r\n\r\n\
使用方法：打开 eratw「设置」→「素材导入」→ 选择这个 zip → 重启游戏。\r\n\
\r\n\
素材包会把图片放进 resources/初期立绘/_导入/，并在 resources/初期立绘/立绘邮差.csv 中登记资源名。\r\n\
\r\n\
· 原本没有立绘的角色：导入后可以正常显示。\r\n\
· 原本已有立绘的角色：如果导入后仍然显示旧图，可能是游戏自带的表和素材包使用了同一个资源名。最终显示哪张图取决于引擎的加载顺序，素材包本身无法保证覆盖。\r\n\
\r\n\
遇到这种情况，请改用 PC 版「立绘邮差.exe」直接导入。PC 版会修改原表，不受这个加载顺序影响。\r\n";
    zip.start_file("立绘邮差-说明.txt", opt)
        .map_err(|e| format!("写入 zip 失败：{e}"))?;
    zip.write_all(readme.as_bytes()).map_err(|e| format!("写入 zip 失败：{e}"))?;

    zip.finish().map_err(|e| format!("完成 zip 文件失败：{e}"))?;
    Ok(zip_path.display().to_string())
}

pub fn base64_decode(s: &str) -> Result<Vec<u8>, String> {
    use base64::Engine as _;
    let cleaned: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    let payload = if let Some(idx) = cleaned.find("base64,") {
        &cleaned[idx + 7..]
    } else {
        &cleaned[..]
    };
    base64::engine::general_purpose::STANDARD
        .decode(payload)
        .map_err(|_| "图片数据不是有效的 base64".to_string())
}
