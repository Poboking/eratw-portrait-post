//! 无界面命令行入口（同时是本仓的自测通道）：
//!   portrait-cli slots  <游戏根> <角色ID>          ← 该角色的全部立绘格（勾选用）
//!   portrait-cli import <游戏根> <角色ID> <图片> [尺寸] [种类] [服装] [表情]
//!   portrait-cli import <游戏根> <角色ID> <图片> [尺寸] rows:名字1|名字2   ← 逐格导入
//!   portrait-cli scan   <游戏根>
//!   portrait-cli chars  <游戏根> [N]
//!   portrait-cli import <游戏根> <角色ID> <图片路径> [画布尺寸]
//!   portrait-cli undo   <游戏根>
//!
//! 走与 GUI 完全相同的引擎代码（include 同一份 engine.rs / imaging.rs），
//! 所以这里的读数就是 GUI 点「一键装进游戏」时的真实行为。

#[path = "../engine.rs"]
mod engine;

#[path = "../imaging.rs"]
mod imaging;

use std::path::Path;

fn cli_series_ids(root: &Path, arg: Option<&String>) -> Vec<i32> {
    match arg.map(|s| s.as_str()) {
        Some("all") => engine::chars(root)
            .map(|v| v.into_iter().filter(|c| c.has_stand || c.has_face).map(|c| c.id).collect())
            .unwrap_or_default(),
        Some(s) => s
            .split(|c| c == ',' || c == '|')
            .filter_map(|x| x.trim().parse::<i32>().ok())
            .collect(),
        None => Vec::new(),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 3 {
        eprintln!("用法：portrait-cli scan|chars|import|undo <游戏根> [...]");
        std::process::exit(2);
    }
    let cmd = args[1].as_str();
    let root = Path::new(&args[2]);

    match cmd {
        "scan" => match engine::scan(root) {
            Ok(info) => println!("{}", serde_json::to_string_pretty(&info).unwrap_or_default()),
            Err(e) => {
                eprintln!("扫描失败：{e}");
                std::process::exit(1);
            }
        },
        "chars" => {
            let n: usize = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(12);
            match engine::chars(root) {
                Ok(list) => {
                    println!("共找到 {} 个角色", list.len());
                    for c in list.iter().take(n) {
                        println!(
                            "#{:<4} {:<14} 立绘={} 脸图={} 变体={}",
                            c.id, c.name, c.has_stand, c.has_face, c.variants
                        );
                    }
                }
                Err(e) => {
                    eprintln!("读取角色列表失败：{e}");
                    std::process::exit(1);
                }
            }
        }
        "slots" => {
            let Some(id) = args.get(3).and_then(|s| s.parse::<i32>().ok()) else {
                eprintln!("用法：portrait-cli slots <游戏根> <角色ID>");
                std::process::exit(2);
            };
            match engine::list_slots(root, id) {
                Ok(list) => {
                    println!("共找到 {} 个格子", list.len());
                    for sl in &list {
                        println!(
                            "{:<28} {:<9} {:<4} {:<6} {:>4}x{:<4} {} {}",
                            sl.name,
                            sl.kind,
                            sl.clothes,
                            sl.face,
                            sl.w,
                            sl.h,
                            if sl.exists { "有图" } else { "缺图" },
                            if sl.patched { "已改" } else { "" },
                        );
                    }
                }
                Err(e) => {
                    eprintln!("读立绘清单失败：{e}");
                    std::process::exit(1);
                }
            }
        }
        // 机器可读的清单（前端验收台 / 脚本用）：一行一条 JSON
        "slots-json" => {
            let Some(id) = args.get(3).and_then(|s| s.parse::<i32>().ok()) else {
                eprintln!("用法：portrait-cli slots-json <游戏根> <角色ID>");
                std::process::exit(2);
            };
            match engine::list_slots(root, id) {
                Ok(list) => println!("{}", serde_json::to_string(&list).unwrap_or_default()),
                Err(e) => {
                    eprintln!("读立绘清单失败：{e}");
                    std::process::exit(1);
                }
            }
        }
        // 某一格现在的样子：portrait-cli thumb <游戏根> <表> <行名> [盒边长] [输出png]
        "thumb" => {
            if args.len() < 5 {
                eprintln!("用法：portrait-cli thumb <游戏根> <表> <行名> [盒边长] [输出png]");
                std::process::exit(2);
            }
            let csv = args[3].clone();
            let name = args[4].clone();
            let box_px: u32 = args.get(5).and_then(|s| s.parse().ok()).unwrap_or(120);
            match engine::slot_preview(root, &csv, &name, box_px) {
                Ok(p) => {
                    if let Some(out) = args.get(6) {
                        match engine::base64_decode(&p.png_b64) {
                            Ok(bytes) => {
                                if let Err(e) = std::fs::write(out, &bytes) {
                                    eprintln!("写入预览图失败：{e}");
                                    std::process::exit(1);
                                }
                            }
                            Err(e) => {
                                eprintln!("预览数据损坏：{e}");
                                std::process::exit(1);
                            }
                        }
                    }
                    println!(
                        "{}",
                        serde_json::json!({
                            "file": p.file,
                            "src_w": p.src_w,
                            "src_h": p.src_h,
                            "out_w": p.out_w,
                            "out_h": p.out_h,
                            "blank": p.blank,
                            "bytes_b64": p.png_b64.len(),
                        })
                    );
                }
                Err(e) => {
                    eprintln!("获取预览失败：{e}");
                    std::process::exit(1);
                }
            }
        }
        "import" => {
            if args.len() < 5 {
                eprintln!("用法：portrait-cli import <游戏根> <角色ID> <图片路径> [画布尺寸]");
                std::process::exit(2);
            }
            let id: i32 = args[3].parse().unwrap_or(-1);
            let path = Path::new(&args[4]);
            let size: u32 = args.get(5).and_then(|s| s.parse().ok()).unwrap_or(360);
            let bytes = match std::fs::read(path) {
                Ok(b) => b,
                Err(e) => {
                    eprintln!("读取图片失败：{e}");
                    std::process::exit(1);
                }
            };
            use base64::Engine as _;
            // 第 7/8/9 个参数依次是「种类 / 服装 / 表情」白名单，用逗号分隔，"-" = 全部
            fn parse_axis(arg: Option<&String>) -> Vec<String> {
                match arg {
                    Some(s) if s.as_str() != "-" && !s.is_empty() => s
                        .split(',')
                        .map(|x| x.trim().to_string())
                        .filter(|x| !x.is_empty())
                        .collect(),
                    _ => Vec::new(),
                }
            }
            let use_sel = args.len() > 6;
            // rows:名字1|名字2 —— 逐格导入（GUI「立绘清单」勾选走的就是这条）
            let rows_arg = args.get(6).filter(|s| s.starts_with("rows:"));
            let names: Vec<String> = match rows_arg {
                Some(s) => s[5..]
                    .split('|')
                    .map(|x| x.trim().to_string())
                    .filter(|x| !x.is_empty())
                    .collect(),
                None => Vec::new(),
            };
            let sel = engine::Selection {
                kinds: if rows_arg.is_some() { Vec::new() } else { parse_axis(args.get(6)) },
                clothes: parse_axis(args.get(7)),
                faces: parse_axis(args.get(8)),
                names,
            };
            let item = engine::ItemInput {
                id,
                name: format!("角色 {id}"),
                image_b64: base64::engine::general_purpose::STANDARD.encode(&bytes),
                face_b64: None,
                selection: if use_sel { Some(sel) } else { None },
            };
            match engine::import(root, &[item], size, true) {
                Ok(rep) => {
                    println!("{}", serde_json::to_string_pretty(&rep).unwrap_or_default());
                    if !rep.ok {
                        std::process::exit(1);
                    }
                }
                Err(e) => {
                    eprintln!("导入失败：{e}");
                    std::process::exit(1);
                }
            }
        }
        "pack" => {
            if args.len() < 5 {
                eprintln!("用法：portrait-cli pack <输出目录> <角色ID> <图片路径> [画布尺寸] [rows:名字1|名字2]");
                std::process::exit(2);
            }
            let out = Path::new(&args[2]);
            let id: i32 = args[3].parse().unwrap_or(-1);
            let size: u32 = args.get(5).and_then(|s| s.parse().ok()).unwrap_or(360);
            let Ok(bytes) = std::fs::read(&args[4]) else {
                eprintln!("读取图片失败");
                std::process::exit(1);
            };
            use base64::Engine as _;
            let names: Vec<String> = match args.get(6) {
                Some(s) if s.starts_with("rows:") => s[5..]
                    .split('|')
                    .map(|x| x.trim().to_string())
                    .filter(|x| !x.is_empty())
                    .collect(),
                _ => Vec::new(),
            };
            let item = engine::ItemInput {
                id,
                name: format!("角色 {id}"),
                image_b64: base64::engine::general_purpose::STANDARD.encode(&bytes),
                face_b64: None,
                selection: if names.is_empty() {
                    None
                } else {
                    Some(engine::Selection { names, ..Default::default() })
                },
            };
            match engine::export_pack(out, &[item], size) {
                Ok(p) => println!("zip: {p}"),
                Err(e) => {
                    eprintln!("打包失败：{e}");
                    std::process::exit(1);
                }
            }
        }
        "series-plan" => {
            let ids = cli_series_ids(root, args.get(3));
            let tpl = if args.get(4).map(|s| s == "basic").unwrap_or(false) { "basic" } else { "full" };
            match engine::plan_series(root, &ids, tpl) {
                Ok(list) => println!("{}", serde_json::to_string_pretty(&list).unwrap_or_default()),
                Err(e) => {
                    eprintln!("读取系列方案失败：{e}");
                    std::process::exit(1);
                }
            }
        }
        "series" => {
            let ids = cli_series_ids(root, args.get(3));
            let tpl = if args.get(4).map(|s| s == "basic").unwrap_or(false) { "basic" } else { "full" };
            match engine::create_series(root, &ids, tpl) {
                Ok(rep) => println!("{}", serde_json::to_string_pretty(&rep).unwrap_or_default()),
                Err(e) => {
                    eprintln!("新建系列失败：{e}");
                    std::process::exit(1);
                }
            }
        }
        // 复制 / 删除整套系列（右键系列条走的就是这两条）：
        //   portrait-cli series-copy <游戏根> <角色ID> <源系列号>
        //   portrait-cli series-delete <游戏根> <角色ID> <系列号>
        "series-copy" | "series-delete" => {
            let id: i32 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(-1);
            let slot: i32 = args.get(4).and_then(|s| s.parse().ok()).unwrap_or(-1);
            let r = if cmd == "series-copy" {
                engine::copy_series(root, id, slot)
            } else {
                engine::delete_series(root, id, slot)
            };
            match r {
                Ok(rep) => println!("{}", serde_json::to_string_pretty(&rep).unwrap_or_default()),
                Err(e) => {
                    eprintln!("系列操作失败：{e}");
                    std::process::exit(1);
                }
            }
        }
        // 差分备注：portrait-cli remarks <游戏根> <角色ID>
        //           portrait-cli remark <游戏根> <角色ID> <差分号> <备注文本>
        "remarks" => {
            let id: i32 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(-1);
            match engine::series_remarks(root, id) {
                Ok(r) => println!("{}", serde_json::to_string_pretty(&r).unwrap_or_default()),
                Err(e) => {
                    eprintln!("读取差分备注失败：{e}");
                    std::process::exit(1);
                }
            }
        }
        "remark" => {
            let id: i32 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(-1);
            let slot: i32 = args.get(4).and_then(|s| s.parse().ok()).unwrap_or(-1);
            let text = args.get(5).cloned().unwrap_or_default();
            match engine::set_series_remark(root, id, slot, &text) {
                Ok(rep) => println!("{}", serde_json::to_string_pretty(&rep).unwrap_or_default()),
                Err(e) => {
                    eprintln!("设置差分备注失败：{e}");
                    std::process::exit(1);
                }
            }
        }
        "undo" => match engine::undo(root) {
            Ok(rep) => println!("{}", serde_json::to_string_pretty(&rep).unwrap_or_default()),
            Err(e) => {
                eprintln!("撤销失败：{e}");
                std::process::exit(1);
            }
        },
        // 清除格子（恢复指向原版图）/ 删除登记行：
        //   portrait-cli clear <游戏根> <角色ID> 名字1|名字2
        //   portrait-cli delete <游戏根> <角色ID> 名字1|名字2
        "clear" | "delete" => {
            let Some(id) = args.get(3).and_then(|s| s.parse::<i32>().ok()) else {
                eprintln!("用法：portrait-cli {} <游戏根> <角色ID> 名字1|名字2", args[1]);
                std::process::exit(2);
            };
            let names: Vec<String> = args.get(4)
                .map(|s| s.split('|').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect())
                .unwrap_or_default();
            let mode = if args[1] == "clear" { "clear" } else { "delete" };
            match engine::edit_slots(root, id, &names, mode) {
                Ok(rep) => println!("{}", serde_json::to_string_pretty(&rep).unwrap_or_default()),
                Err(e) => {
                    eprintln!("编辑格子失败：{e}");
                    std::process::exit(1);
                }
            }
        }
        other => {
            eprintln!("未知命令：{other}");
            std::process::exit(2);
        }
    }
}
