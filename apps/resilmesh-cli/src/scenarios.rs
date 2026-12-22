//! 夜间施工仿真场景：QoS 弱网调度、聊天分区愈合 / 主控离线、推理分片规划、网关契约、安全演示、AI 态势分析。

use crate::sample_data;
use resilmesh_chat::{ChatStore, Location, MessageKind, NewMessage, RoomTemplate, Severity as ChatSeverity, SosGuard};
use resilmesh_core::constants::{PRIORITY_API, PRIORITY_COMMAND, PRIORITY_RPC, PRIORITY_SOS};
use resilmesh_core::Role;
use resilmesh_crypto::api_key::{generate_api_key, mask_key_id, parse_api_key, verify_api_key};
use resilmesh_crypto::shamir::{recover_secret, split_secret};
use resilmesh_crypto::{cert, room, ClusterRootKey, DeviceIdentity, RoomKey, SealParams};
use resilmesh_gateway::{serve, GatewayConfig, GatewayState};
use resilmesh_planner::{
    degrade_after_worker_loss, estimate, kv_cache_bytes, plan_pipeline, score_node, DeviceKind, ModelSpec, NodeProfile, NodeRole, PlannerConfig, SlowNodeTracker, ThermalState,
};
use resilmesh_qos::{Packet, RpcGateEvent, WspRmScheduler};
use resilmesh_situation::{run_analysis, RuleClassification, SituationReport};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const CLASS_NAMES: [&str; 5] = ["P0 求救 SOS", "P1 指挥指令", "P2 聊天（live + sync）", "P3 API 推理", "P4 模型 / RPC 清道夫"];

pub fn write_json(path: &Path, v: &Value) -> Result<(), String> {
    let s = serde_json::to_string_pretty(v).map_err(|e| e.to_string())?;
    fs::write(path, s).map_err(|e| format!("write {}: {e}", path.display()))
}

pub fn write_text(path: &Path, s: &str) -> Result<(), String> {
    fs::write(path, s).map_err(|e| format!("write {}: {e}", path.display()))
}

// ============================== 场景 1：WSP-RM 五级 QoS ==============================

pub fn run_qos_scenario(link_bps: f64, duration_ms: u64) -> Value {
    let start = 0u64;
    let mut sched = WspRmScheduler::new(link_bps, start);
    let chunk = sched.chunk_bytes();
    let mut next_id = 1u64;
    let mut offered_packets = [0u64; 5];
    let mut offered_bytes = [0u64; 5];
    let mut first_sent_ms: [Option<u64>; 5] = [None; 5];
    let mut gate_log: Vec<Value> = Vec::new();

    macro_rules! push {
        ($pkt:expr) => {{
            let pkt = $pkt;
            offered_packets[pkt.class as usize] += 1;
            offered_bytes[pkt.class as usize] += pkt.size as u64;
            let _ = sched.enqueue(pkt);
        }};
    }

    for t in start..duration_ms {
        if t % 2000 == 0 {
            next_id += 1;
            push!(Packet::new(next_id, PRIORITY_SOS, 256, t));
        }
        if t % 1000 == 0 {
            next_id += 1;
            push!(Packet::new(next_id, PRIORITY_COMMAND, 512, t));
        }
        if t % 250 == 0 {
            next_id += 1;
            push!(Packet::chat_live(next_id, 400, t));
        }
        if t % 500 == 0 {
            next_id += 1;
            push!(Packet::chat_sync(next_id, 2048, t));
        }
        if t % 1000 == 0 {
            next_id += 1;
            push!(Packet::new(next_id, PRIORITY_API, 8192, t));
        }
        if t == 8_000 {
            // API 突发：40 个 8 KiB 请求，制造排队与背压
            for _ in 0..40 {
                next_id += 1;
                push!(Packet::new(next_id, PRIORITY_API, 8192, t));
            }
        }
        if t == 0 {
            for _ in 0..12 {
                next_id += 1;
                push!(Packet::new(next_id, PRIORITY_RPC, chunk, 0));
            }
        }
        if t == 12_000 {
            for _ in 0..8 {
                next_id += 1;
                push!(Packet::new(next_id, PRIORITY_RPC, chunk, t));
            }
        }
        if t % 1000 == 0 {
            let _ = sched.expire(t);
        }
        let out = sched.poll(t);
        if let Some(ev) = out.gate_event {
            let name = match ev {
                RpcGateEvent::Pause(r) => format!("pause:{r}"),
                RpcGateEvent::Resume => "resume".to_string(),
            };
            gate_log.push(json!({"ts_ms": t, "event": name}));
        }
        if let Some(d) = out.send {
            let c = d.class as usize;
            if first_sent_ms[c].is_none() {
                first_sent_ms[c] = Some(t);
            }
        }
    }

    let queue_remaining: Vec<u64> = (0..5u8).map(|c| sched.queue_len(c) as u64).collect();
    let stats = &sched.stats;
    let strict = sched.config.strict_priority();

    let mut order: Vec<(u64, usize)> = first_sent_ms.iter().enumerate().filter_map(|(c, t)| t.map(|t| (t, c))).collect();
    order.sort();
    let delivery_order: Vec<&str> = order.iter().map(|(_, c)| CLASS_NAMES[*c]).collect();

    let p0_first = match first_sent_ms[0] {
        Some(t0) => first_sent_ms.iter().enumerate().all(|(c, t)| c == 0 || t.map(|t| t0 <= t).unwrap_or(true)),
        None => false,
    };

    json!({
        "scenario": "qos",
        "link_bps": link_bps,
        "link_label": match link_bps {
            b if b >= 1_000_000.0 => format!("{:.0} Mbps", b / 1_000_000.0),
            b if b >= 1_000.0 => format!("{:.0} kbps", b / 1_000.0),
            b => format!("{b:.0} bps"),
        },
        "duration_ms": duration_ms,
        "chunk_bytes": chunk,
        "strict_priority": strict,
        "shares": {
            "p1": "15%", "p2_live": "12%", "p2_sync": "3%", "p3": "10%", "p4": "70%（仅 P0–P3 全空且 rpc_allowed 时借用）"
        },
        "offered_packets": offered_packets,
        "offered_bytes": offered_bytes,
        "first_sent_ms": (0..5).map(|c| json!({"class": c, "name": CLASS_NAMES[c], "first_sent_ms": first_sent_ms[c]})).collect::<Vec<_>>(),
        "delivery_order": delivery_order,
        "queue_remaining": queue_remaining,
        "rpc_allowed": sched.rpc_allowed,
        "pause_reason": sched.pause_reason(),
        "gate_events": gate_log,
        "stats": {
            "sent_packets": stats.sent_packets,
            "sent_bytes": stats.sent_bytes,
            "dropped_packets": stats.dropped_packets,
            "dropped_bytes": stats.dropped_bytes,
            "pause_events": stats.pause_events,
            "paused_ms": stats.paused_ms,
            "sent_rpc_when_paused": stats.sent_rpc_when_paused,
            "total_delay_samples": stats.total_delay_samples,
        },
        "checks": {
            "p0_all_sent": stats.sent_packets[0] == offered_packets[0] && stats.dropped_packets[0] == 0,
            "p0_delivered_first": p0_first,
            "p4_never_sent_when_strict": if strict { stats.sent_packets[4] == 0 && !sched.rpc_allowed } else { stats.sent_rpc_when_paused == 0 },
            "rpc_never_sent_when_paused": stats.sent_rpc_when_paused == 0,
        },
    })
}

// ============================== 场景 2：聊天 CRDT / 分区愈合 / 主控离线 ==============================

pub fn run_chat_scenario(now_ms: u64) -> Value {
    let t = |secs: u64| now_ms + secs * 1000;
    let mut master = ChatStore::new("master", t(0));
    let room = master.create_room("总指挥中心", RoomTemplate::CommandCenter, t(0));
    let rid = room.room_id.clone();
    let room_name = room.name.clone();
    master.add_member(&rid, "master", "phone-a", "小林", Role::Member, t(0)).unwrap();
    master.add_member(&rid, "master", "phone-b", "小周", Role::Responder, t(0)).unwrap();
    master.add_member(&rid, "master", "tablet-c", "李医生", Role::Responder, t(0)).unwrap();
    let snapshot = master.room(&rid).unwrap().clone();
    let mut a = ChatStore::new("phone-a", t(0));
    let mut b = ChatStore::new("phone-b", t(0));
    let mut c = ChatStore::new("tablet-c", t(0));
    a.join_room(snapshot.clone(), t(0));
    b.join_room(snapshot.clone(), t(0));
    c.join_room(snapshot.clone(), t(0));

    // 1) 主控发布官方通知，三端同步
    let _m_notice = master
        .send_message("master", &rid, NewMessage::official("官方通知：A区供水尚未恢复，救援力量已进入，请勿听信传言。", ChatSeverity::Warning), t(1))
        .unwrap();
    master.sync_with(&mut a, t(2));
    master.sync_with(&mut b, t(2));
    master.sync_with(&mut c, t(2));

    // 2) 网络分区：A 与 B/C 各自离线收发消息，之后愈合
    let m1 = a.send_message("phone-a", &rid, NewMessage::text("A栋3单元2人被困，家里缺水"), t(10)).unwrap();
    let m_sos = a
        .send_message("phone-a", &rid, NewMessage::sos("救命！我们被困在A栋3单元", Some(Location { lat_e6: 23_120_000, lon_e6: 113_260_000, label: "A栋3单元".into() })), t(12))
        .unwrap();
    let m2 = b.send_message("phone-b", &rid, NewMessage::text("B栋5单元有人受伤流血"), t(14)).unwrap();
    let _m3 = c.send_message("tablet-c", &rid, NewMessage::text("收到，医生马上过去"), t(16)).unwrap();
    let rep_bc = b.sync_with(&mut c, t(20));
    let rep_heal_ab = a.sync_with(&mut b, t(30));
    master.sync_with(&mut a, t(31));
    master.sync_with(&mut b, t(32));
    master.sync_with(&mut c, t(33));
    a.sync_with(&mut c, t(34));
    let counts_after_heal = json!({
        "master": master.message_count(&rid),
        "phone-a": a.message_count(&rid),
        "phone-b": b.message_count(&rid),
        "tablet-c": c.message_count(&rid),
    });
    let heal_converged = rep_heal_ab.converged && counts_after_heal.as_object().unwrap().values().all(|v| v.as_u64() == Some(a.message_count(&rid) as u64));

    // 3) 主控离线：成员间继续聊；主控回来后追平
    let master_before_offline = master.message_count(&rid);
    let _m_off1 = b.send_message("phone-b", &rid, NewMessage::text("主控离线期间继续上报：C栋需要药品"), t(60)).unwrap();
    let _m_off2 = a.send_message("phone-a", &rid, NewMessage::text("收到，已联系物资组"), t(61)).unwrap();
    let rep_ab = a.sync_with(&mut b, t(62));
    let counts_during_offline = json!({"master": master.message_count(&rid), "phone-a": a.message_count(&rid), "phone-b": b.message_count(&rid), "tablet-c": c.message_count(&rid)});
    let master_lag = a.message_count(&rid).saturating_sub(master.message_count(&rid));
    let rep_back = master.sync_with(&mut a, t(70));
    let _ = b.sync_with(&mut master, t(71));
    let _ = c.sync_with(&mut master, t(72));
    let final_counts = json!({
        "master": master.message_count(&rid),
        "phone-a": a.message_count(&rid),
        "phone-b": b.message_count(&rid),
        "tablet-c": c.message_count(&rid),
    });

    // 4) 幂等：重复投递同一条消息不产生新副本
    let dup_msg = a.message(&rid, &m1.msg_id).unwrap().clone();
    let duplicate_changed = b.receive_message(&dup_msg, t(73)).unwrap();

    // 5) 非管理员伪造官方通知 → 被拒绝（ForgedOfficialNotice 0x2005）
    let mut forged = m2.clone();
    forged.msg_id = "forged-official-0001".into();
    forged.kind = MessageKind::OfficialNotice;
    forged.priority = PRIORITY_COMMAND;
    forged.severity = ChatSeverity::High;
    let forged_err = b.receive_message(&forged, t(74)).unwrap_err();

    // 6) 禁言后普通消息被拒，SOS 仍可发送
    a.set_muted(&rid, "master", "phone-a", true, t(80)).unwrap();
    let muted_text_err = a.send_message("phone-a", &rid, NewMessage::text("被禁言后的普通消息"), t(81)).unwrap_err();
    let sos_after_mute = a.send_message("phone-a", &rid, NewMessage::sos("SOS：被禁言成员仍可求救", None), t(82));

    // 7) 踢人 → 房间密钥 epoch 轮换
    let epoch_before = master.room(&rid).unwrap().epoch;
    let new_epoch = master.kick_member(&rid, "master", "tablet-c", t(90)).unwrap();

    // 8) 发件箱：发送 → 尝试（退避）→ 失败 → 逐个 ACK
    let m_out = b.send_message("phone-b", &rid, NewMessage::text("发件箱演示：断网期间消息进入重试队列"), t(95)).unwrap();
    let outbox_initial = serde_json::to_value(b.outbox_entry(&m_out.msg_id).unwrap()).unwrap();
    let _ = b.outbox_on_attempt(&m_out.msg_id, t(96));
    let _ = b.outbox_on_failure(&m_out.msg_id, t(97));
    let outbox_after_failure = serde_json::to_value(b.outbox_entry(&m_out.msg_id).unwrap()).unwrap();
    let peers: Vec<String> = b.outbox_entry(&m_out.msg_id).unwrap().pending_peers.iter().cloned().collect();
    for p in &peers {
        b.outbox_on_ack(&m_out.msg_id, p, t(98));
    }
    let outbox_acked = serde_json::to_value(b.outbox_entry(&m_out.msg_id).unwrap()).unwrap();

    // 9) SOS 防误触状态机
    let mut guard = SosGuard::new();
    let armed = guard.arm(0);
    let too_early = guard.try_confirm(500, "sos-guard-1").err().map(|e| format!("{e:?}"));
    let confirmed = guard.try_confirm(2000, "sos-guard-1").is_ok();
    let cooldown = guard.try_confirm(2500, "sos-guard-2").err().map(|e| format!("{e:?}"));

    // 时间线（三端并集）
    let mut timeline_map: BTreeMap<String, Value> = BTreeMap::new();
    for store in [&a, &b, &master] {
        for msg in store.messages_sorted(&rid) {
            timeline_map.insert(
                msg.msg_id.clone(),
                json!({
                    "msg_id": msg.msg_id,
                    "sender_id": msg.sender_id,
                    "sender_name": msg.sender_name,
                    "kind": msg.kind.name(),
                    "kind_code": msg.kind.code(),
                    "priority": msg.priority,
                    "severity": msg.severity.name(),
                    "text": msg.text,
                    "created_at_ms": msg.created_at_ms,
                    "epoch": msg.epoch,
                    "location": msg.location,
                }),
            );
        }
    }
    let mut timeline: Vec<Value> = timeline_map.into_values().collect();
    timeline.sort_by_key(|v| v["created_at_ms"].as_u64().unwrap_or(0));

    json!({
        "scenario": "chat",
        "room_id": rid,
        "room_name": room_name,
        "room_template": "CommandCenter",
        "members": snapshot.members.values().map(|m| json!({"node_id": m.node_id, "name": m.name, "role": format!("{:?}", m.role), "muted": m.muted})).collect::<Vec<_>>(),
        "partition_heal": {
            "b_c_sync": rep_bc,
            "a_b_heal": rep_heal_ab,
            "counts_after_heal": counts_after_heal,
            "converged": heal_converged,
            "sos_msg_id": m_sos.msg_id,
            "sos_location": m_sos.location,
            "sos_priority": m_sos.priority,
        },
        "master_offline": {
            "master_before": master_before_offline,
            "counts_during_offline": counts_during_offline,
            "master_lag_messages": master_lag,
            "ab_sync": rep_ab,
            "master_back_sync": rep_back,
            "final_counts": final_counts,
        },
        "idempotent_duplicate_changed": duplicate_changed,
        "forged_official_notice": {"rejected": true, "code": format!("0x{:04X}", forged_err.code.as_u32()), "code_name": forged_err.code.name(), "message": forged_err.message},
        "mute_and_sos": {
            "muted_text_error": format!("0x{:04X} {}", muted_text_err.code.as_u32(), muted_text_err.code.name()),
            "sos_still_allowed": sos_after_mute.is_ok(),
            "sos_msg_id": sos_after_mute.as_ref().map(|m| m.msg_id.clone()).unwrap_or_default(),
        },
        "kick_epoch_rotation": {"kicked": "tablet-c", "epoch_before": epoch_before, "epoch_after": new_epoch},
        "outbox": {"initial": outbox_initial, "after_attempt_and_failure": outbox_after_failure, "after_all_ack": outbox_acked, "peers": peers},
        "sos_guard": {"armed": armed, "too_early": too_early, "confirmed": confirmed, "cooldown": cooldown},
        "timeline": timeline,
    })
}

// ============================== 场景 3：推理分片 Planner / 降级 ==============================

#[allow(clippy::too_many_arguments)]
fn mk_node(
    id: &str,
    name: &str,
    role: NodeRole,
    kind: DeviceKind,
    bench: f64,
    free_mem: f64,
    rtt: f64,
    bw: f64,
    accel: f64,
    stability: f64,
    batt: u8,
    charging: bool,
    temp: u8,
    thermal: ThermalState,
    load: f64,
    opt_in: bool,
) -> NodeProfile {
    NodeProfile {
        node_id: id.into(),
        name: name.into(),
        role,
        kind,
        bench_tps: bench,
        free_mem_mb: free_mem,
        runtime_overhead_mb: if role == NodeRole::Master { 768.0 } else { 256.0 },
        kv_reserve_mb: if role == NodeRole::Master { 512.0 } else { 384.0 },
        rtt_ms: rtt,
        bw_mbps: bw,
        accel_score: accel,
        stability,
        battery_pct: batt,
        charging,
        temp_c: temp,
        thermal,
        load_1m: load,
        opt_in,
        background_restricted: false,
        unstable: false,
        admin_locked: false,
    }
}

pub fn planner_nodes() -> Vec<NodeProfile> {
    vec![
        mk_node("master-pc", "指挥中心笔记本", NodeRole::Master, DeviceKind::Desktop, 6.0, 6000.0, 5.0, 100.0, 0.9, 0.95, 86, true, 58, ThermalState::Nominal, 0.25, true),
        mk_node("lib-pc", "李老师的笔记本", NodeRole::Worker, DeviceKind::Desktop, 18.0, 7000.0, 9.0, 60.0, 0.75, 0.88, 70, false, 55, ThermalState::Nominal, 0.3, true),
        mk_node("phone-a", "小林的 Mate60", NodeRole::Worker, DeviceKind::Phone, 9.0, 3600.0, 14.0, 25.0, 0.6, 0.8, 62, false, 41, ThermalState::Fair, 0.3, true),
        mk_node("phone-b", "小周的手机", NodeRole::Worker, DeviceKind::Phone, 7.5, 3200.0, 22.0, 15.0, 0.6, 0.72, 55, false, 42, ThermalState::Fair, 0.35, true),
        mk_node("tablet-c", "李医生的平板", NodeRole::Worker, DeviceKind::Tablet, 8.0, 2400.0, 18.0, 30.0, 0.7, 0.7, 16, false, 38, ThermalState::Nominal, 0.2, true),
        mk_node("phone-d", "陈叔的手机", NodeRole::Worker, DeviceKind::Phone, 10.0, 3600.0, 15.0, 20.0, 0.6, 0.5, 66, false, 47, ThermalState::Serious, 0.3, true),
        mk_node("phone-e", "王姐的手机", NodeRole::Worker, DeviceKind::Phone, 11.0, 3800.0, 16.0, 20.0, 0.6, 0.7, 70, false, 40, ThermalState::Fair, 0.2, false),
    ]
}

pub fn run_planner_scenario() -> Value {
    let model = ModelSpec::qwen3_4b_q4();
    let cfg = PlannerConfig::default();
    let nodes = planner_nodes();
    let plan = plan_pipeline(&model, &nodes, &cfg).expect("基准场景应当可规划");
    let estimator = estimate(&model, &nodes, &cfg);

    // 桌面 worker 掉线 → 重规划
    let nodes_after: Vec<NodeProfile> = nodes.iter().filter(|n| n.node_id != "lib-pc").cloned().collect();
    let plan_after = plan_pipeline(&model, &nodes_after, &cfg).ok();
    let estimator_after = estimate(&model, &nodes_after, &cfg);

    // 节点掉线后的降级级别：只统计「通过入住门槛」的剩余 worker（被门槛排除的不算可用）
    let excluded_gate_ids: BTreeSet<&str> = plan_after
        .as_ref()
        .map(|p| p.excluded.iter().filter(|(_, reason)| !reason.contains("未入选")).map(|(id, _)| id.as_str()).collect())
        .unwrap_or_default();
    let remaining_workers = nodes_after
        .iter()
        .filter(|n| n.role == NodeRole::Worker && !excluded_gate_ids.contains(n.node_id.as_str()))
        .count();
    let master_can_run_full = estimator_after.memory.local_feasible;
    let lvl_replan = degrade_after_worker_loss(remaining_workers, master_can_run_full, true);
    let lvl_chain = [
        ("仍有 2 个可用 worker", degrade_after_worker_loss(2, true, true)),
        ("0 个 worker，主控可跑完整模型", degrade_after_worker_loss(0, true, true)),
        ("0 个 worker，主控不可跑完整，有备用小模型", degrade_after_worker_loss(0, false, true)),
        ("0 个 worker，无完整模型、无备用", degrade_after_worker_loss(0, false, false)),
    ];
    let degrade_matrix: Vec<Value> = lvl_chain
        .iter()
        .map(|(case, l)| json!({"case": case, "level": l.code(), "description": l.description()}))
        .collect();

    // 慢节点检测
    let mut tracker = SlowNodeTracker::new();
    let mut flagged_at: Option<usize> = None;
    for i in 0..16usize {
        let actual = if i < 4 { 33.0 } else { 78.0 };
        let flagged = tracker.record("phone-a", 30.0, actual);
        if flagged && flagged_at.is_none() {
            flagged_at = Some(i + 1);
        }
    }

    let scores: Vec<Value> = nodes.iter().map(|n| serde_json::to_value(score_node(n, &cfg)).unwrap()).collect();

    json!({
        "scenario": "planner",
        "model": {"name": model.name, "layers": model.layers, "weight_mb": model.weight_mb, "per_layer_weight_mb": model.per_layer_weight_mb, "hidden_bytes": model.hidden_bytes, "fixed_overhead_ms": model.fixed_overhead_ms},
        "kv_cache_mb_4k": kv_cache_bytes(36, 8, 128, 4096, 2.0) / (1024.0 * 1024.0),
        "scores": scores,
        "plan": plan,
        "estimator": estimator,
        "plan_after_worker_loss": plan_after,
        "estimator_after_worker_loss": estimator_after,
        "loss_demo": {
            "removed": "lib-pc",
            "remaining_workers": remaining_workers,
            "master_can_run_full": master_can_run_full,
            "degrade_level": lvl_replan.code(),
            "degrade_description": lvl_replan.description(),
        },
        "degrade_matrix": degrade_matrix,
        "slow_node": {"node_id": "phone-a", "planned_ms": 30.0, "slow_actual_ms": 78.0, "flagged_at_token": flagged_at, "flagged_now": tracker.is_flagged("phone-a")},
    })
}

// ============================== 场景 4：OpenAI 兼容网关契约演示 ==============================

fn http_roundtrip(addr: &str, raw: &[u8]) -> Result<String, String> {
    let mut s = TcpStream::connect(addr).map_err(|e| e.to_string())?;
    s.set_read_timeout(Some(Duration::from_secs(15))).map_err(|e| e.to_string())?;
    s.write_all(raw).map_err(|e| e.to_string())?;
    s.flush().map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    s.read_to_end(&mut out).map_err(|e| e.to_string())?;
    Ok(String::from_utf8_lossy(&out).to_string())
}

fn split_http(resp: &str) -> (u16, String) {
    let mut parts = resp.splitn(2, "\r\n\r\n");
    let head = parts.next().unwrap_or("");
    let body = parts.next().unwrap_or("").to_string();
    let code = head.lines().next().and_then(|l| l.split_whitespace().nth(1)).and_then(|c| c.parse().ok()).unwrap_or(0);
    (code, body)
}

fn build_http_post(path: &str, bearer: Option<&str>, body: &str) -> Vec<u8> {
    let mut raw = format!("POST {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\n", body.len());
    if let Some(b) = bearer {
        raw.push_str(&format!("Authorization: Bearer {b}\r\n"));
    }
    raw.push_str("\r\n");
    raw.push_str(body);
    raw.into_bytes()
}

fn build_http_get(path: &str, bearer: Option<&str>) -> Vec<u8> {
    let mut raw = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\n");
    if let Some(b) = bearer {
        raw.push_str(&format!("Authorization: Bearer {b}\r\n"));
    }
    raw.push_str("\r\n");
    raw.into_bytes()
}

pub fn run_gateway_demo() -> Value {
    let (mat, rec) = generate_api_key();
    let state = Arc::new(Mutex::new(GatewayState::new(GatewayConfig::default())));
    {
        let mut g = state.lock().unwrap();
        g.insert_record(rec, 1_700_000_000_000);
    }
    let probe = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = probe.local_addr().unwrap().to_string();
    drop(probe);
    let shutdown = Arc::new(AtomicBool::new(false));
    let st2 = Arc::clone(&state);
    let sd2 = Arc::clone(&shutdown);
    let addr2 = addr.clone();
    let handle = std::thread::spawn(move || {
        let _ = serve(&addr2, st2, sd2, None);
    });
    for _ in 0..80 {
        if TcpStream::connect(&addr).is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let key = mat.plaintext.clone();
    let mut results: Vec<Value> = Vec::new();

    // 1) healthz
    let resp = http_roundtrip(&addr, &build_http_get("/healthz", None)).unwrap_or_default();
    let (code, _) = split_http(&resp);
    results.push(json!({"name": "GET /healthz", "status": code}));

    // 2) 无 Key → 401
    let body = r#"{"model":"resilmesh-mock","messages":[{"role":"user","content":"A栋3单元2人被困，缺水"}]}"#;
    let resp = http_roundtrip(&addr, &build_http_post("/v1/chat/completions", None, body)).unwrap_or_default();
    let (code, rbody) = split_http(&resp);
    let err_code = serde_json::from_str::<Value>(&rbody).ok().and_then(|v| v["error"]["code"].as_str().map(|s| s.to_string())).unwrap_or_default();
    results.push(json!({"name": "POST /v1/chat/completions（无 Key）", "status": code, "error_code": err_code}));

    // 3) 非流式
    let resp = http_roundtrip(&addr, &build_http_post("/v1/chat/completions", Some(&key), body)).unwrap_or_default();
    let (code, rbody) = split_http(&resp);
    let v: Value = serde_json::from_str(&rbody).unwrap_or(Value::Null);
    results.push(json!({
        "name": "POST /v1/chat/completions（非流式）",
        "status": code,
        "id": v["id"], "object": v["object"], "model": v["model"],
        "content_preview": v["choices"][0]["message"]["content"].as_str().map(|s| s.chars().take(60).collect::<String>()),
        "usage": v["usage"],
    }));

    // 4) 流式 SSE
    let stream_body = r#"{"model":"resilmesh-mock","messages":[{"role":"user","content":"测试流式输出"}],"stream":true}"#;
    let resp = http_roundtrip(&addr, &build_http_post("/v1/chat/completions", Some(&key), stream_body)).unwrap_or_default();
    let (code, sbody) = split_http(&resp);
    let data_chunks = sbody.matches("data: ").count();
    results.push(json!({
        "name": "POST /v1/chat/completions（流式 SSE）",
        "status": code,
        "sse_data_events": data_chunks,
        "has_done": sbody.contains("data: [DONE]"),
        "has_chunk_object": sbody.contains("chat.completion.chunk"),
        "preview": sbody.chars().take(120).collect::<String>(),
    }));

    // 5) 模型列表
    let resp = http_roundtrip(&addr, &build_http_get("/v1/models", Some(&key))).unwrap_or_default();
    let (code, rbody) = split_http(&resp);
    let models: Vec<String> = serde_json::from_str::<Value>(&rbody)
        .ok()
        .and_then(|v| v["data"].as_array().map(|a| a.iter().filter_map(|m| m["id"].as_str().map(|s| s.to_string())).collect()))
        .unwrap_or_default();
    results.push(json!({"name": "GET /v1/models", "status": code, "models": models}));

    // 6) 预留端点 → 501
    let resp = http_roundtrip(&addr, &build_http_post("/v1/embeddings", Some(&key), "{}")).unwrap_or_default();
    let (code, _) = split_http(&resp);
    results.push(json!({"name": "POST /v1/embeddings（预留）", "status": code}));

    shutdown.store(true, Ordering::SeqCst);
    let _ = handle.join();

    let g = state.lock().unwrap();
    let audit_summary: Vec<Value> = g.audit.iter().map(|a| json!({"request_id": a.request_id, "endpoint": a.endpoint, "status_code": a.status_code, "prompt_tokens": a.prompt_tokens, "completion_tokens": a.completion_tokens, "note": a.note})).collect();
    let usage = g.usage(&mat.key_id).cloned();
    json!({
        "scenario": "gateway",
        "addr": addr,
        "api_key_preview": format!("rm_live_{}…", mask_key_id(&mat.key_id).trim_start_matches("rm_live_")),
        "key_id_masked": mask_key_id(&mat.key_id),
        "requests": results,
        "audit_count": g.audit.len(),
        "audit": audit_summary,
        "usage": usage,
        "in_flight_after": g.in_flight,
    })
}

// ============================== 场景 5：密码学 / 凭证演示 ==============================

pub fn run_security_demo() -> Value {
    let crk = ClusterRootKey::generate();
    let device = DeviceIdentity::generate();
    let signed = cert::issue_cert(&crk, "phone-a", &device, "responder", 0x0FFF, 1, 1_000, 24 * 3600 * 1000);
    let mut crl = cert::RevocationList::new(1);
    let root_vk = crk.verifying_key();
    let cert_ok_before_revoke = cert::verify_cert(&signed, &root_vk, 2_000, &crl).is_ok();
    crl.revoke(1);
    crl.sign(&crk);
    let crl_signature_ok = crl.verify(&root_vk);
    let cert_err_after_revoke = cert::verify_cert(&signed, &root_vk, 2_000, &crl).err().map(|e| format!("0x{:04X} {}", e.code.as_u32(), e.code.name()));

    let room_key = RoomKey::generate();
    let wrapped = crk.wrap_room_key(&room_key, "cmd-1", 3);
    let unwrapped = crk.unwrap_room_key(&wrapped, "cmd-1", 3);
    let unwrap_ok = unwrapped.as_ref().map(|k| k.0 == room_key.0).unwrap_or(false);
    let unwrap_wrong_epoch_rejected = crk.unwrap_room_key(&wrapped, "cmd-1", 4).is_err();
    let epoch_key = room_key.for_epoch("cmd-1", 3);

    let params = SealParams {
        room_id: "cmd-1".into(),
        msg_id: "m-seal-0001".into(),
        sender_id: "phone-a".into(),
        epoch: 3,
        kind: 0,
        priority: 2,
        severity: 1,
        hlc_wall_ms: 1_797_882_012_000,
        hlc_counter: 1,
        hlc_node: "phone-a".into(),
    };
    let plaintext = "A栋3单元2人被困，家里缺水";
    let sealed = room::seal_chat(&epoch_key, &params, plaintext.as_bytes(), device.signing_key()).expect("seal_chat");
    let opened = room::open_chat(&epoch_key, &params, &sealed.nonce, &sealed.ciphertext).expect("open_chat");
    let opened_text = String::from_utf8_lossy(&opened).to_string();
    let mut tampered = sealed.ciphertext.clone();
    if let Some(b) = tampered.get_mut(5) {
        *b ^= 0x01;
    }
    let tamper_rejected = room::open_chat(&epoch_key, &params, &sealed.nonce, &tampered).is_err();
    let mut params_wrong_epoch = params.clone();
    params_wrong_epoch.epoch = 4;
    let aad_epoch_mismatch_rejected = room::open_chat(&epoch_key, &params_wrong_epoch, &sealed.nonce, &sealed.ciphertext).is_err();

    let secret = b"resilmesh-crk-recovery-seed-0001";
    let shares = split_secret(secret, 3, 5).expect("split");
    let subset = vec![shares[0].clone(), shares[2].clone(), shares[4].clone()];
    let recovered = recover_secret(&subset).expect("recover");
    let shamir_recover_ok = recovered == secret;
    let shamir_insufficient_rejected = recover_secret(&shares[..2]).is_err();

    let (mat, rec) = generate_api_key();
    let parsed = parse_api_key(&mat.plaintext);
    let api_key_verify_ok = parsed.as_ref().map(|p| verify_api_key(p, &rec)).unwrap_or(false);
    let api_key_bad_verify = parsed
        .as_ref()
        .map(|p| {
            let mut bad = p.clone();
            bad.secret = "0".repeat(32);
            !verify_api_key(&bad, &rec)
        })
        .unwrap_or(false);

    json!({
        "scenario": "security",
        "certificate": {
            "serial": signed.cert.serial,
            "node_id": signed.cert.node_id,
            "role": signed.cert.role,
            "verify_ok_before_revoke": cert_ok_before_revoke,
            "crl_signature_ok": crl_signature_ok,
            "error_after_revoke": cert_err_after_revoke,
            "device_fingerprint": device.fingerprint(),
        },
        "room_key": {
            "wrapped_ciphertext_bytes": wrapped.ciphertext.len(),
            "unwrap_ok": unwrap_ok,
            "wrong_epoch_rejected": unwrap_wrong_epoch_rejected,
        },
        "chat_seal": {
            "plaintext_chars": plaintext.chars().count(),
            "ciphertext_bytes": sealed.ciphertext.len(),
            "opened_text": opened_text,
            "roundtrip_ok": opened_text == plaintext,
            "tamper_rejected": tamper_rejected,
            "aad_epoch_mismatch_rejected": aad_epoch_mismatch_rejected,
        },
        "shamir": {"threshold": 3, "total": 5, "recover_ok": shamir_recover_ok, "insufficient_shares_rejected": shamir_insufficient_rejected},
        "api_key": {"plaintext_prefix": format!("rm_live_{}…", &mat.key_id), "key_id_masked": mask_key_id(&mat.key_id), "verify_ok": api_key_verify_ok, "bad_secret_rejected": api_key_bad_verify},
    })
}

// ============================== 汇总：demo 全流程 ==============================

pub fn build_dashboard_data(qos_1m: &Value, qos_low: &Value, chat: &Value, planner: &Value, gateway: &Value, security: &Value, situation: &SituationReport, input_json: &Value) -> Value {
    let rep = serde_json::to_value(situation).unwrap_or(Value::Null);
    let input = sample_data::sample_analysis_input();
    let cls_map: BTreeMap<&str, &RuleClassification> = situation.classifications.iter().map(|c| (c.msg_id.as_str(), c)).collect();
    let injection: BTreeSet<&str> = situation.injection_flagged.iter().map(|s| s.as_str()).collect();
    let mut seen = BTreeSet::new();
    let mut messages: Vec<Value> = Vec::new();
    for m in &input.messages {
        if !seen.insert(m.msg_id.as_str()) {
            continue;
        }
        let cls = cls_map.get(m.msg_id.as_str());
        messages.push(json!({
            "msg_id": m.msg_id,
            "room_id": m.room_id,
            "sender": m.sender,
            "ts_ms": m.ts_ms,
            "text": input_json.get("sanitized_texts").and_then(|v| v.get(&m.msg_id)).and_then(|x| x.as_str()).unwrap_or(&m.text),
            "is_sos": m.is_sos,
            "official": m.official,
            "category": cls.map(|c| c.category.as_str()).unwrap_or("not_request"),
            "category_zh": cls.map(|c| c.category.label_zh()).unwrap_or("非求助"),
            "severity": cls.map(|c| c.severity.as_str()).unwrap_or("low"),
            "confidence": cls.map(|c| c.confidence).unwrap_or(0.0),
            "reason": cls.map(|c| c.reason.clone()).unwrap_or_default(),
            "matched_keywords": cls.map(|c| c.matched_keywords.clone()).unwrap_or_default(),
            "injection_flagged": injection.contains(m.msg_id.as_str()),
            "uncertain": cls.map(|c| c.uncertain).unwrap_or(false),
        }));
    }
    messages.sort_by_key(|v| v["ts_ms"].as_u64().unwrap_or(0));

    let rooms: BTreeSet<String> = input.messages.iter().map(|m| m.room_id.clone()).collect();
    let room_names = json!({"cmd-1": "指挥中心", "rescue-1": "A栋救援群", "supply-1": "物资协调群", "rum-1": "居民互助群", "area-2": "片区联络群"});
    let mut room_msg_sets: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for m in &input.messages {
        room_msg_sets.entry(m.room_id.clone()).or_default().insert(m.msg_id.clone());
    }
    let rooms_json: Vec<Value> = rooms
        .iter()
        .map(|r| {
            json!({
                "room_id": r,
                "name": room_names.get(r.as_str()).and_then(|v| v.as_str()).unwrap_or(r),
                "message_count": room_msg_sets.get(r).map(|s| s.len()).unwrap_or(0),
                "official_count": input.messages.iter().filter(|m| &m.room_id == r && m.official).map(|m| m.msg_id.clone()).collect::<BTreeSet<_>>().len(),
            })
        })
        .collect();
    let high_regions = situation.region_risks.iter().filter(|r| r.risk_level == resilmesh_situation::RiskLevel::High).count();

    json!({
        "meta": {
            "title": "ResilMesh 应急兜底自组网平台",
            "subtitle": "夜间施工仿真控制台 · 2026-12-22 03:40:12（UTC+8）· 演示数据均为虚构",
            "version": env!("CARGO_PKG_VERSION"),
            "generated_ts_ms": sample_data::NOW_MS,
            "generated_local": resilmesh_situation::format_local_ts(sample_data::NOW_MS),
            "badge": resilmesh_situation::AI_BADGE,
            "disclaimer": "本控制台所有数据来自离线仿真 / 规则兜底路径，仅用于工程演示，不代表真实灾情，也不构成任何救援、医疗或生死判断依据。",
            "strict_note": "疑似不实信息只提示、不判真假；设备离线只表示失联，不代表人员遇险。"
        },
        "overview": {
            "nodes_total": situation.node_count,
            "nodes_online": situation.online_nodes,
            "rooms": rooms.len(),
            "messages_total": situation.message_count,
            "messages_after_dedupe": situation.deduped_count,
            "clusters": situation.clusters.len(),
            "urgent_alerts": situation.urgent_alerts.len(),
            "high_risk_regions": high_regions,
            "rumor_suspicious": situation.rumor_flags.iter().filter(|f| f.suspicious).count(),
            "injection_flagged": situation.injection_flagged.len(),
            "rule_generated": situation.rule_generated,
            "qos_1mbps_p0_delay_ms": qos_1m["first_sent_ms"][0]["first_sent_ms"],
            "qos_low_kbps_strict": qos_low["strict_priority"],
            "qos_low_kbps_p4_sent": qos_low["stats"]["sent_packets"][4],
            "planner_tps": planner["plan"]["est_tok_per_sec"],
            "planner_single_node": planner["plan"]["single_node"],
            "planner_speedup": planner["plan"]["speedup_vs_master"],
            "planner_after_loss_tps": planner["plan_after_worker_loss"]["est_tok_per_sec"],
            "gateway_ok_count": gateway["requests"].as_array().map(|a| a.iter().filter(|r| r["status"].as_u64().map(|c| c == 200 || c == 501).unwrap_or(false)).count()).unwrap_or(0),
            "gateway_audit_count": gateway["audit_count"],
        },
        "rooms": rooms_json,
        "messages": messages,
        "devices": input.devices,
        "regions": situation.region_risks,
        "clusters": situation.clusters,
        "urgent_alerts": situation.urgent_alerts,
        "rumor_flags": situation.rumor_flags,
        "device_advices": situation.device_advices,
        "injection_flagged": situation.injection_flagged,
        "classifications": situation.classifications,
        "situation_report": rep,
        "brief_markdown": situation.brief.markdown,
        "qos": {"link_1mbps": qos_1m, "link_low_kbps": qos_low},
        "chat": chat,
        "planner": planner,
        "gateway": gateway,
        "security": security,
    })
}

pub fn run_demo(out_dir: &Path) -> Result<Vec<(String, String)>, String> {
    fs::create_dir_all(out_dir).map_err(|e| e.to_string())?;
    let mut written: Vec<(String, String)> = Vec::new();
    fn save(out_dir: &Path, name: &str, v: &Value, written: &mut Vec<(String, String)>) -> Result<(), String> {
        let p = out_dir.join(name);
        write_json(&p, v)?;
        written.push((name.to_string(), p.display().to_string()));
        Ok(())
    }

    let qos_1m = run_qos_scenario(1_000_000.0, 30_000);
    save(out_dir, "sim-qos-1mbps.json", &qos_1m, &mut written)?;
    // 低于 256 kbps 阈值 → 纯严格优先级退化模式；200 kbps 是常见 2G / 应急窄带链路的代表值
    let qos_low = run_qos_scenario(200_000.0, 30_000);
    save(out_dir, "sim-qos-200kbps.json", &qos_low, &mut written)?;
    let chat = run_chat_scenario(sample_data::NOW_MS);
    save(out_dir, "sim-chat.json", &chat, &mut written)?;
    let planner = run_planner_scenario();
    save(out_dir, "sim-planner.json", &planner, &mut written)?;
    let gateway = run_gateway_demo();
    save(out_dir, "gateway-demo.json", &gateway, &mut written)?;
    let security = run_security_demo();
    save(out_dir, "security-demo.json", &security, &mut written)?;

    let input = sample_data::sample_analysis_input();
    let situation = run_analysis(&input);
    let rep_json = serde_json::to_value(&situation).map_err(|e| e.to_string())?;
    save(out_dir, "situation-report.json", &rep_json, &mut written)?;
    write_text(&out_dir.join("briefing.md"), &situation.brief.markdown)?;
    written.push(("briefing.md".into(), out_dir.join("briefing.md").display().to_string()));

    // 清洗后的消息文本（用于控制台展示）
    let mut sanitized = serde_json::Map::new();
    for m in &input.messages {
        sanitized.insert(m.msg_id.clone(), Value::String(resilmesh_situation::sanitize_text(&m.text)));
    }
    let input_json = json!({"sanitized_texts": Value::Object(sanitized)});
    let dashboard = build_dashboard_data(&qos_1m, &qos_low, &chat, &planner, &gateway, &security, &situation, &input_json);
    save(out_dir, "dashboard-data.json", &dashboard, &mut written)?;
    save(out_dir, "overview.json", &dashboard["overview"], &mut written)?;
    Ok(written)
}