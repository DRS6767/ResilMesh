//! ResilMesh 参考实现命令行：`resilmesh <demo|sim|brief|keygen|serve|version>`。
//! 全部仿真离线运行，不访问网络、不读写用户隐私数据。

mod sample_data;
mod scenarios;

use resilmesh_crypto::api_key::generate_api_key;
use resilmesh_gateway::{serve, GatewayConfig, GatewayState};
use resilmesh_situation::{run_analysis, RULE_MODEL_NAME};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

fn print_help() {
    println!(
        r#"ResilMesh 参考实现（resilmesh） v{ver}
应急兜底自组网平台 · 离线优先的局域网通信 + 分布式推理 + AI 态势辅助

用法:
  resilmesh demo [--out <目录>]              运行全部夜间施工仿真场景并写出产物（默认 demo-output/）
  resilmesh sim qos [--link <bps>] [--out <文件>]   仅运行 WSP-RM 五级 QoS 仿真（默认 1 Mbps）
  resilmesh sim chat [--out <文件>]          仅运行聊天分区愈合 / 主控离线 / 防伪造 场景
  resilmesh sim planner [--out <文件>]       仅运行推理分片 Planner / 掉线重规划 / 降级链 场景
  resilmesh sim gateway [--out <文件>]       仅运行 OpenAI 兼容网关契约演示（本地回环）
  resilmesh sim security [--out <文件>]      仅运行证书 / 房间密钥 / 密封 / Shamir / API Key 演示
  resilmesh brief [--out <文件>]             对内置样例运行 AI 态势分析（规则兜底）并输出 Markdown 简报
  resilmesh keygen [--label <名称>]          生成一枚 API Key（明文只显示一次）
  resilmesh serve [--addr <地址>]            启动 OpenAI 兼容模拟网关（默认 127.0.0.1:8443）
  resilmesh version | --help

说明:
  - 未加载真实模型时，AI 态势分析走「规则兜底（规则生成，非AI）」路径；所有 AI 输出标注「需人工复核」。
  - 约定：离线优先、无外网依赖；疑似不实信息只提示不判真假；设备离线不代表人员遇险。
"#,
        ver = env!("CARGO_PKG_VERSION")
    );
}

fn arg_value(args: &[String], key: &str) -> Option<String> {
    args.iter().position(|a| a == key).and_then(|i| args.get(i + 1)).cloned()
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args[0] == "--help" || args[0] == "-h" || args[0] == "help" {
        print_help();
        return;
    }
    let cmd = args[0].as_str();
    match cmd {
        "version" | "--version" => {
            println!("resilmesh {} (ResilMesh 应急兜底自组网平台 · 参考实现)", env!("CARGO_PKG_VERSION"));
        }
        "demo" => {
            let out = arg_value(&args, "--out").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("demo-output"));
            match scenarios::run_demo(&out) {
                Ok(written) => {
                    println!("✅ 夜间施工仿真完成，产物目录: {}", out.display());
                    for (name, path) in &written {
                        println!("  - {name:<28} {path}");
                    }
                    println!("提示：运行 `python3 scripts/build_dashboard.py` 可把 dashboard-data.json 注入 web/index.html。");
                }
                Err(e) => {
                    eprintln!("❌ demo 失败: {e}");
                    std::process::exit(1);
                }
            }
        }
        "sim" => {
            let sub = args.get(1).map(|s| s.as_str()).unwrap_or("");
            let out = arg_value(&args, "--out").map(PathBuf::from);
            let value: Value = match sub {
                "qos" => {
                    let link: f64 = arg_value(&args, "--link").and_then(|s| s.parse().ok()).unwrap_or(1_000_000.0);
                    scenarios::run_qos_scenario(link, 30_000)
                }
                "chat" => scenarios::run_chat_scenario(sample_data::NOW_MS),
                "planner" => scenarios::run_planner_scenario(),
                "gateway" => scenarios::run_gateway_demo(),
                "security" => scenarios::run_security_demo(),
                _ => {
                    eprintln!("未知的 sim 子场景: '{sub}'（可选 qos/chat/planner/gateway/security）");
                    std::process::exit(2);
                }
            };
            match out {
                Some(p) => {
                    if let Some(parent) = p.parent() {
                        if !parent.as_os_str().is_empty() {
                            let _ = std::fs::create_dir_all(parent);
                        }
                    }
                    if let Err(e) = scenarios::write_json(&p, &value) {
                        eprintln!("❌ {e}");
                        std::process::exit(1);
                    }
                    println!("已写出 {}", p.display());
                }
                None => println!("{}", serde_json::to_string_pretty(&value).unwrap_or_default()),
            }
        }
        "brief" => {
            let rep = run_analysis(&sample_data::sample_analysis_input());
            let out = arg_value(&args, "--out").map(PathBuf::from);
            if let Some(p) = out {
                if let Some(parent) = p.parent() {
                    if !parent.as_os_str().is_empty() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                }
                if let Err(e) = scenarios::write_text(&p, &rep.brief.markdown) {
                    eprintln!("❌ {e}");
                    std::process::exit(1);
                }
                eprintln!("已写出 {}（模型 {RULE_MODEL_NAME}，规则兜底）", p.display());
            }
            print!("{}", rep.brief.markdown);
            eprintln!(
                "\n--- 统计：事件 {} 起 · 紧急告警 {} 条 · 疑似不实 {} 条 · 注入标记 {} 条 ---",
                rep.clusters.len(),
                rep.urgent_alerts.len(),
                rep.rumor_flags.iter().filter(|f| f.suspicious).count(),
                rep.injection_flagged.len()
            );
        }
        "keygen" => {
            let (mat, rec) = generate_api_key();
            let out = json!({
                "plaintext": mat.plaintext,
                "key_id": mat.key_id,
                "record": rec,
                "note": "明文只显示这一次；服务端只保存 salt 与哈希。请求头：Authorization: Bearer <plaintext>"
            });
            println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
        }
        "serve" => {
            let addr = arg_value(&args, "--addr").unwrap_or_else(|| "127.0.0.1:8443".to_string());
            let label = arg_value(&args, "--label").unwrap_or_else(|| "demo".to_string());
            let (mat, mut rec) = generate_api_key();
            rec.label = label;
            let mut state = GatewayState::new(GatewayConfig::default());
            state.insert_record(rec, 1_000);
            let state = Arc::new(Mutex::new(state));
            let shutdown = Arc::new(AtomicBool::new(false));
            println!("ResilMesh OpenAI 兼容模拟网关已启动：http://{addr}");
            println!("  - 模型：resilmesh-mock / resilmesh-qwen3-4b-q4km / resilmesh-qwen2.5-1.5b-q4km");
            println!("  - API Key（仅本次显示）: {}", mat.plaintext);
            println!("  - 示例: curl http://{addr}/v1/chat/completions -H 'Authorization: Bearer {}' -H 'Content-Type: application/json' -d '{{\"model\":\"resilmesh-mock\",\"messages\":[{{\"role\":\"user\",\"content\":\"你好\"}}]}}'", mat.plaintext);
            println!("  - 说明：当前为模拟推理引擎，不加载真实 GGUF 权重；按 Ctrl+C 停止。");
            if let Err(e) = serve(&addr, state, shutdown, None) {
                eprintln!("❌ 网关启动失败: {e}");
                std::process::exit(1);
            }
        }
        other => {
            eprintln!("未知命令: '{other}'。运行 `resilmesh --help` 查看用法。");
            std::process::exit(2);
        }
    }
}