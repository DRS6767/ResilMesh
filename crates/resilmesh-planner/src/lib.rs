//! 分布式推理调度：节点打分、可放层数、流水线分片 Planner（子集 DP，精确最优）、
//! 设备适配评估器、慢节点熔断与 L0–L4 降级状态（设计文档第 6 / 9 章）。
//!
//! 与文档公式的对应：
//! - `t_i = 1000 / (bench_i × L)`（ms / 层，bench_i 为整模型 tok/s）；
//! - `r_i = rtt_i + hidden_bytes / bw_i`（单 token 跨 stage 网络开销，ms）；
//! - `T_token = Σ(k_i·t_i + r_i) + T_fixed`，最小化 T_token；
//! - `K_i = floor((free_mem - runtime_overhead - kv_reserve) × 0.85 / per_layer_weight_mb)`。
//!
//! 说明：文档给出的在线算法是"二分答案 + 贪心可行性"；当候选节点 ≤ 6 时，本实现用子集 DP
//! 直接求全局最优（层数 ≤ 128、节点 ≤ 6 时状态数 ≤ 64×129），可以作为二分贪心实现的精确对照基线。

use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};

// ============================== 基础类型 ==============================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeRole {
    Master,
    Worker,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceKind {
    Desktop,
    Tablet,
    Phone,
    EdgeBox,
}

impl DeviceKind {
    pub fn is_mobile(self) -> bool {
        matches!(self, DeviceKind::Tablet | DeviceKind::Phone)
    }
    pub fn name(self) -> &'static str {
        match self {
            DeviceKind::Desktop => "桌面 / 笔记本",
            DeviceKind::Tablet => "平板",
            DeviceKind::Phone => "手机",
            DeviceKind::EdgeBox => "边缘盒子",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThermalState {
    Nominal,
    Fair,
    Serious,
    Critical,
}

/// 节点画像（由 NODE_STATUS 与入网基准测试提供）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NodeProfile {
    pub node_id: String,
    pub name: String,
    pub role: NodeRole,
    pub kind: DeviceKind,
    /// 整模型基准吞吐（tok/s，参考 3B Q4 模型测得；按 `t_i = 1000·L / bench` 折算每层耗时）。
    pub bench_tps: f64,
    /// 可用内存（MB，已扣除 OS 保留）。
    pub free_mem_mb: f64,
    /// 运行时额外开销（主控 512–1024 MB，worker 256 MB）。
    pub runtime_overhead_mb: f64,
    /// 为该节点预留的 KV 缓存与激活缓冲（MB）。
    pub kv_reserve_mb: f64,
    /// 最近 5 次心跳 RTT 中位数（ms）。
    pub rtt_ms: f64,
    /// 最近实测带宽（Mbit/s）。
    pub bw_mbps: f64,
    /// 硬件加速得分（CUDA 1.0 / Metal 0.9 / Vulkan 0.75 / OpenCL 0.7 / Hexagon 0.6 / CPU 0.4）。
    pub accel_score: f64,
    /// 稳定性（0–1，EWMA 7 天）。
    pub stability: f64,
    /// 电量百分比（0–100）。
    pub battery_pct: u8,
    pub charging: bool,
    /// 电池 / SoC 温度（°C）。
    pub temp_c: u8,
    pub thermal: ThermalState,
    /// 归一化的 1 分钟负载（0–1）。
    pub load_1m: f64,
    /// 是否自愿贡献算力（worker 默认 false；主控忽略此项）。
    pub opt_in: bool,
    /// 是否处于 iOS 等"后台即断"的限制环境且当前在后台。
    pub background_restricted: bool,
    /// 过去 10 分钟掉线 ≥ 3 次或心跳丢失率 ≥ 20% → UNSTABLE（只降权，不移除）。
    pub unstable: bool,
    /// 管理员手动锁定：跳过打分，按锁定分片运行（本 Planner 仅做提示）。
    pub admin_locked: bool,
}

impl NodeProfile {
    fn compute_ms_per_layer(&self, model_layers: u32) -> f64 {
        if self.bench_tps <= 0.0 {
            return f64::INFINITY;
        }
        // bench_tps 是"整模型"吞吐：单 token 时延 = 1000 / bench，每层 = 1000 / (bench × L)
        1000.0 / (self.bench_tps * model_layers as f64)
    }

    fn link_ms(&self, hidden_bytes: f64) -> f64 {
        let bw_bytes_per_ms = (self.bw_mbps.max(0.001)) * 1_000_000.0 / 8.0 / 1000.0;
        self.rtt_ms + hidden_bytes / bw_bytes_per_ms
    }
}

/// 模型规格。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelSpec {
    pub name: String,
    pub layers: u32,
    /// 总权重体积（MB，用于单机内存评估）。
    pub weight_mb: f64,
    /// 每层平均权重体积（MB，用于 K_i 计算）。
    pub per_layer_weight_mb: f64,
    /// 每 token 激活在 stage 边界的字节数（FP16：hidden_size × 2）。
    pub hidden_bytes: f64,
    /// 固定开销（采样、调度、tokenize，ms）。
    pub fixed_overhead_ms: f64,
}

impl ModelSpec {
    /// 3B Q4_K_M 参考模型（约 2.0 GB、28 层、hidden 3072）。
    pub fn qwen3_4b_q4() -> Self {
        ModelSpec {
            name: "Qwen3-4B-Instruct-Q4_K_M".into(),
            layers: 36,
            weight_mb: 2500.0,
            per_layer_weight_mb: 62.5,
            hidden_bytes: 2560.0 * 2.0,
            fixed_overhead_ms: 25.0,
        }
    }

    /// 小模型（1.5B 级）参考。
    pub fn small_1_5b_q4() -> Self {
        ModelSpec {
            name: "Qwen2.5-1.5B-Instruct-Q4_K_M".into(),
            layers: 28,
            weight_mb: 1100.0,
            per_layer_weight_mb: 37.0,
            hidden_bytes: 1536.0 * 2.0,
            fixed_overhead_ms: 20.0,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct PlannerConfig {
    /// 最多允许多少个远端 stage（默认 4，加主控共 ≤ 5）。
    pub max_remote_stages: usize,
    /// RTT 超过该值不进入 PP（默认 100 ms）。
    pub max_rtt_ms: f64,
    /// 最多参与 DP 的远端候选数（按打分截断，默认 6）。
    pub max_remote_candidates: usize,
}

impl Default for PlannerConfig {
    fn default() -> Self {
        PlannerConfig { max_remote_stages: 4, max_rtt_ms: 100.0, max_remote_candidates: 6 }
    }
}

// ============================== 节点打分 ==============================

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScoreBreakdown {
    pub node_id: String,
    /// 计算能力分 c_i
    pub c: f64,
    /// 网络分 l_i
    pub l: f64,
    /// 加速分 A_i
    pub a: f64,
    /// 稳定性分 S_i
    pub s: f64,
    /// 能量分 e_i
    pub e: f64,
    /// 负载分 (1 - U_i)
    pub idle: f64,
    pub total: f64,
    pub eligible: bool,
    pub gate_reason: Option<String>,
}

/// 打分公式（设计文档 6.3.2）：
/// `Score = 0.30·c + 0.20·l + 0.15·A + 0.15·S + 0.10·e + 0.10·(1-U)`。
pub fn score_node(node: &NodeProfile, cfg: &PlannerConfig) -> ScoreBreakdown {
    let c = (node.bench_tps / 30.0).clamp(0.0, 1.0);
    let l = 0.5 * (1.0 - node.rtt_ms.min(200.0) / 200.0) + 0.5 * (node.bw_mbps / 50.0).clamp(0.0, 1.0);
    let e = if node.charging || (node.battery_pct >= 60 && node.temp_c < 40) {
        1.0
    } else if (30..60).contains(&node.battery_pct) && node.temp_c < 42 {
        0.7
    } else {
        0.3
    };
    let a = node.accel_score.clamp(0.0, 1.0);
    let s = node.stability.clamp(0.0, 1.0);
    let idle = 1.0 - node.load_1m.clamp(0.0, 1.0);
    let mut total = 0.30 * c + 0.20 * l + 0.15 * a + 0.15 * s + 0.10 * e + 0.10 * idle;
    if node.unstable {
        total *= 0.8;
    }
    let gate_reason = hosting_gate(node, cfg);
    let eligible = gate_reason.is_none() && node.role == NodeRole::Master || (gate_reason.is_none() && node.opt_in);
    ScoreBreakdown {
        node_id: node.node_id.clone(),
        c,
        l,
        a,
        s,
        e,
        idle,
        total,
        eligible,
        gate_reason: if node.role == NodeRole::Worker && !node.opt_in && gate_reason.is_none() {
            Some("未开启算力贡献（opt_in=false）".into())
        } else {
            gate_reason
        },
    }
}

/// 硬门槛（不满足则不能承载层；返回原因）。
fn hosting_gate(node: &NodeProfile, cfg: &PlannerConfig) -> Option<String> {
    if node.background_restricted {
        return Some("应用在后台 / 平台不允许后台持续计算（如 iOS 后台）".into());
    }
    // 移动端电池 / SoC 45°C 即进入保护；桌面 / 笔记本 CPU / GPU 55–80°C 属正常工况，阈值放宽到 85°C
    let temp_limit: u8 = if node.kind.is_mobile() { 45 } else { 85 };
    if node.thermal >= ThermalState::Serious || node.temp_c >= temp_limit {
        return Some(format!("温度 / 热状态触发保护（{}°C, {:?}）", node.temp_c, node.thermal));
    }
    if node.battery_pct <= 20 && !node.charging {
        return Some("电量 ≤ 20% 且未充电（L2 保护阈值）".into());
    }
    if node.role == NodeRole::Worker && node.rtt_ms > cfg.max_rtt_ms {
        return Some(format!("RTT {:.0} ms > {:.0} ms，不进入 PP", node.rtt_ms, cfg.max_rtt_ms));
    }
    if node.role == NodeRole::Worker && node.bench_tps <= 0.0 {
        return Some("缺少基准测试数据".into());
    }
    if node.role == NodeRole::Worker && !node.opt_in {
        return Some("未开启算力贡献".into());
    }
    None
}

/// 节点可承载的层数 K_i（0 表示不能承载）。
pub fn layer_capacity(node: &NodeProfile, model: &ModelSpec, cfg: &PlannerConfig) -> u32 {
    if hosting_gate(node, cfg).is_some() {
        return 0;
    }
    let avail = node.free_mem_mb - node.runtime_overhead_mb - node.kv_reserve_mb;
    if avail <= 0.0 || model.per_layer_weight_mb <= 0.0 {
        return 0;
    }
    ((avail * 0.85) / model.per_layer_weight_mb).floor().max(0.0) as u32
}

// ============================== Planner ==============================

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Stage {
    pub index: u32,
    pub node_id: String,
    pub node_name: String,
    pub layers: u32,
    pub start_layer: u32,
    /// [start_layer, end_layer)
    pub end_layer: u32,
    pub compute_ms: f64,
    pub net_ms: f64,
    pub score: f64,
    pub is_master: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PipelinePlan {
    pub model: String,
    pub stages: Vec<Stage>,
    /// 含固定开销的单 token 端到端时延（ms）。
    pub total_ms_per_token: f64,
    pub est_tok_per_sec: f64,
    pub bottleneck_node: String,
    pub bottleneck_ms: f64,
    pub bottleneck_share: f64,
    /// 主控单机（若可装下完整模型）的估算 tok/s。
    pub master_only_tps: Option<f64>,
    pub speedup_vs_master: Option<f64>,
    /// 是否选择了"仅主控本地"方案（例如主控单机更快）。
    pub single_node: bool,
    pub notes: Vec<String>,
    pub excluded: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanError {
    pub reason: String,
}

impl std::fmt::Display for PlanError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "plan unfeasible: {}", self.reason)
    }
}

impl std::error::Error for PlanError {}

/// 主算法：返回最优（或主控单机更优时的单机）流水线计划。
pub fn plan_pipeline(model: &ModelSpec, nodes: &[NodeProfile], cfg: &PlannerConfig) -> Result<PipelinePlan, PlanError> {
    let l_total = model.layers;
    if l_total == 0 {
        return Err(PlanError { reason: "模型层数为 0".into() });
    }
    let master = nodes
        .iter()
        .find(|n| n.role == NodeRole::Master)
        .ok_or_else(|| PlanError { reason: "缺少主控节点（stage 0 必须是主控）".into() })?;

    let mut excluded: Vec<(String, String)> = Vec::new();
    let master_cap = layer_capacity(master, model, cfg);
    let k0_min = 2.min(l_total);
    if master_cap < k0_min {
        let why = hosting_gate(master, cfg).unwrap_or_else(|| {
            format!(
                "主控可用内存不足：需要至少 {:.0} MB（含 embedding + {k0_min} 层），当前可用 {:.0} MB",
                master.runtime_overhead_mb + master.kv_reserve_mb + k0_min as f64 * model.per_layer_weight_mb / 0.85,
                master.free_mem_mb
            )
        });
        return Err(PlanError { reason: format!("主控无法承载 stage 0：{why}") });
    }

    // 远端候选：先过门槛，再按打分排序，截断到 max_remote_candidates
    let mut candidates: Vec<(&NodeProfile, ScoreBreakdown, u32)> = Vec::new();
    for n in nodes.iter().filter(|n| n.role == NodeRole::Worker) {
        let sb = score_node(n, cfg);
        let cap = layer_capacity(n, model, cfg);
        if sb.gate_reason.is_some() {
            excluded.push((n.node_id.clone(), sb.gate_reason.clone().unwrap_or_default()));
            continue;
        }
        if cap == 0 {
            excluded.push((n.node_id.clone(), "可用内存放不下 1 层".into()));
            continue;
        }
        candidates.push((n, sb, cap));
    }
    candidates.sort_by(|a, b| b.1.total.partial_cmp(&a.1.total).unwrap_or(std::cmp::Ordering::Equal).then_with(|| a.0.node_id.cmp(&b.0.node_id)));
    for (n, _, _) in candidates.iter().skip(cfg.max_remote_candidates) {
        excluded.push((n.node_id.clone(), format!("候选数超过 {}，按打分截断", cfg.max_remote_candidates)));
    }
    candidates.truncate(cfg.max_remote_candidates);

    let t_master = master.compute_ms_per_layer(l_total);
    let k0_cap = master_cap.min(l_total);
    let n = candidates.len();
    let nmask = 1usize << n;
    let lsize = (l_total + 1) as usize;
    let inf = f64::INFINITY;
    let mut dp = vec![vec![inf; lsize]; nmask];
    // parent: Some((prev_mask, added_layers, node_idx_plus1))；基础状态为 (usize::MAX, k0, 0)
    let mut parent: Vec<Vec<Option<(usize, u32, usize)>>> = vec![vec![None; lsize]; nmask];

    for k0 in k0_min..=k0_cap {
        dp[0][k0 as usize] = k0 as f64 * t_master;
        parent[0][k0 as usize] = Some((usize::MAX, k0, 0));
    }

    for mask in 0..nmask {
        let used = mask.count_ones() as usize;
        if used > cfg.max_remote_stages {
            continue;
        }
        for l in 0..=l_total as usize {
            let cur = dp[mask][l];
            if !cur.is_finite() {
                continue;
            }
            if used == cfg.max_remote_stages {
                continue;
            }
            for j in 0..n {
                if mask & (1 << j) != 0 {
                    continue;
                }
                let (node, _, cap_j) = &candidates[j];
                let max_k = (*cap_j).min(l_total - l as u32);
                if max_k == 0 {
                    continue;
                }
                let t_j = node.compute_ms_per_layer(l_total);
                let r_j = node.link_ms(model.hidden_bytes);
                let nm = mask | (1 << j);
                for k in 1..=max_k {
                    let nc = cur + k as f64 * t_j + r_j;
                    let nl = l + k as usize;
                    if nc < dp[nm][nl] {
                        dp[nm][nl] = nc;
                        parent[nm][nl] = Some((mask, k, j + 1));
                    }
                }
            }
        }
    }

    let target = l_total as usize;
    let mut best_mask = 0usize;
    let mut best_cost = inf;
    for mask in 0..nmask {
        if mask.count_ones() as usize > cfg.max_remote_stages {
            continue;
        }
        if dp[mask][target] < best_cost {
            best_cost = dp[mask][target];
            best_mask = mask;
        }
    }
    if !best_cost.is_finite() {
        let cap_sum: u32 = k0_cap + candidates.iter().map(|(_, _, c)| *c).sum::<u32>();
        return Err(PlanError {
            reason: format!("层数不足：主控可放 {k0_cap} 层 + 候选远端合计 {cap_sum} 层 < 模型 {l_total} 层（或 stage 数超过上限）"),
        });
    }

    // 回溯
    let mut alloc: Vec<(usize, u32)> = Vec::new();
    let mut mask = best_mask;
    let mut l = target;
    let k0: u32 = loop {
        let Some((prev_mask, k, node_marker)) = parent[mask][l] else {
            return Err(PlanError { reason: "内部错误：DP 回溯失败".into() });
        };
        if prev_mask == usize::MAX {
            break k;
        }
        alloc.push((node_marker - 1, k));
        l -= k as usize;
        mask = prev_mask;
    };
    // 远端 stage 顺序：按 (link_ms 升序, score 降序)（文档：越靠前的 stage 影响越大）
    alloc.sort_by(|(ia, _), (ib, _)| {
        let na = &candidates[*ia].0;
        let nb = &candidates[*ib].0;
        na.link_ms(model.hidden_bytes)
            .partial_cmp(&nb.link_ms(model.hidden_bytes))
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| candidates[*ib].1.total.partial_cmp(&candidates[*ia].1.total).unwrap_or(std::cmp::Ordering::Equal))
            .then_with(|| na.node_id.cmp(&nb.node_id))
    });

    let build_stages = |k0: u32, alloc: &[(usize, u32)]| -> Vec<Stage> {
        let mut stages = Vec::new();
        let mut cursor = 0u32;
        stages.push(Stage {
            index: 0,
            node_id: master.node_id.clone(),
            node_name: master.name.clone(),
            layers: k0,
            start_layer: 0,
            end_layer: k0,
            compute_ms: k0 as f64 * t_master,
            net_ms: 0.0,
            score: score_node(master, cfg).total,
            is_master: true,
        });
        cursor += k0;
        for (idx, (j, k)) in alloc.iter().enumerate() {
            let (node, sb, _) = &candidates[*j];
            let t_j = node.compute_ms_per_layer(l_total);
            let net = node.link_ms(model.hidden_bytes);
            stages.push(Stage {
                index: (idx + 1) as u32,
                node_id: node.node_id.clone(),
                node_name: node.name.clone(),
                layers: *k,
                start_layer: cursor,
                end_layer: cursor + *k,
                compute_ms: *k as f64 * t_j,
                net_ms: net,
                score: sb.total,
                is_master: false,
            });
            cursor += *k;
        }
        stages
    };

    let single_node_target = format_single_node(master, model, cfg, t_master, k0_cap);
    // 若最优方案其实是主控单机（mask==0），或主控单机存在且更快，则选主控单机
    let single_available = k0_cap >= l_total;
    let best_total_with_overhead = best_cost + model.fixed_overhead_ms;
    if best_mask != 0 && single_available {
        let single_ms = l_total as f64 * t_master + model.fixed_overhead_ms;
        if single_ms <= best_total_with_overhead + 1e-9 {
            return Ok(single_node_target.unwrap());
        }
    }
    if best_mask == 0 {
        return Ok(single_node_target.unwrap());
    }

    let used_js: Vec<usize> = alloc.iter().map(|(j, _)| *j).collect();
    for (j, (node, _, _)) in candidates.iter().enumerate() {
        if !used_js.contains(&j) {
            excluded.push((node.node_id.clone(), "未入选 DP 最优方案（或不超过剩余层数需求）".into()));
        }
    }
    let stages = build_stages(k0, &alloc);
    let total = best_total_with_overhead;
    let (bn_node, bn_ms) = stages
        .iter()
        .map(|s| (s.node_id.clone(), s.compute_ms + s.net_ms))
        .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))
        .unwrap_or((master.node_id.clone(), total));
    let mut notes = Vec::new();
    notes.push(format!("共 {} 个 stage（主控 + {} 个远端），满足最长路径最小化", stages.len(), stages.len() - 1));
    let master_only_tps = single_available.then(|| 1000.0 / (l_total as f64 * t_master + model.fixed_overhead_ms));
    Ok(PipelinePlan {
        model: model.name.clone(),
        stages,
        total_ms_per_token: total,
        est_tok_per_sec: 1000.0 / total,
        bottleneck_node: bn_node,
        bottleneck_ms: bn_ms,
        bottleneck_share: bn_ms / total,
        master_only_tps,
        speedup_vs_master: master_only_tps.map(|b| (1000.0 / total) / b),
        single_node: false,
        notes,
        excluded,
    })
}

fn format_single_node(master: &NodeProfile, model: &ModelSpec, cfg: &PlannerConfig, t_master: f64, k0_cap: u32) -> Option<PipelinePlan> {
    if k0_cap < model.layers {
        return None;
    }
    let total = model.layers as f64 * t_master + model.fixed_overhead_ms;
    Some(PipelinePlan {
        model: model.name.clone(),
        stages: vec![Stage {
            index: 0,
            node_id: master.node_id.clone(),
            node_name: master.name.clone(),
            layers: model.layers,
            start_layer: 0,
            end_layer: model.layers,
            compute_ms: model.layers as f64 * t_master,
            net_ms: 0.0,
            score: score_node(master, cfg).total,
            is_master: true,
        }],
        total_ms_per_token: total,
        est_tok_per_sec: 1000.0 / total,
        bottleneck_node: master.node_id.clone(),
        bottleneck_ms: model.layers as f64 * t_master,
        bottleneck_share: (model.layers as f64 * t_master) / total,
        master_only_tps: Some(1000.0 / total),
        speedup_vs_master: Some(1.0),
        single_node: true,
        notes: vec!["主控本地运行（未使用远端 stage）".into()],
        excluded: vec![],
    })
}

// ============================== 设备适配评估器 ==============================

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RiskLevel {
    /// 可跑（绿色）
    Green,
    /// 勉强（黄色）
    Yellow,
    /// 不可跑（红色）
    Red,
}

impl RiskLevel {
    pub fn name(self) -> &'static str {
        match self {
            RiskLevel::Green => "可跑",
            RiskLevel::Yellow => "勉强可跑",
            RiskLevel::Red => "不可跑",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MemoryEstimate {
    /// 主控单机运行需要的内存（权重 + KV + 运行时开销）。
    pub master_needed_mb: f64,
    pub master_free_mb: f64,
    /// (free - needed) / needed × 100。
    pub headroom_pct: f64,
    pub local_feasible: bool,
    pub cluster_layer_capacity: u32,
    pub model_layers: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QuantOption {
    pub scenario: String,
    pub quant: String,
    pub note: String,
}

/// 量化降级建议（设计文档 9.6 表）。
pub fn recommend_quant(total_available_mb: f64) -> Vec<QuantOption> {
    let mut out = Vec::new();
    if total_available_mb >= 16.0 * 1024.0 {
        out.push(QuantOption { scenario: "桌面独显 / 大内存".into(), quant: "Q6_K / Q8_0".into(), note: "质量最好，8B 级约 6–8 GB".into() });
    }
    if total_available_mb >= 8.0 * 1024.0 {
        out.push(QuantOption { scenario: "桌面核显 / 旧笔记本".into(), quant: "Q5_K_M".into(), note: "质量与速度平衡，8B 约 5.5 GB".into() });
    }
    if total_available_mb >= 4.0 * 1024.0 {
        out.push(QuantOption { scenario: "手机 + 主控混合".into(), quant: "Q4_K_M".into(), note: "默认推荐；3B 约 2 GB、7B 约 4.5 GB".into() });
    }
    out.push(QuantOption { scenario: "内存极紧".into(), quant: "IQ4_XS / Q3_K_M 或换 1.5–3B 模型".into(), note: "质量明显下降，评估器会提示".into() });
    out.push(QuantOption { scenario: "长上下文（≥ 8K）".into(), quant: "Q4_K_M + q8_0 KV".into(), note: "KV 缓存按公式重算".into() });
    out
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EstimatorReport {
    pub model: String,
    pub risk: RiskLevel,
    pub risk_reasons: Vec<String>,
    pub memory: MemoryEstimate,
    pub plan: Option<PipelinePlan>,
    pub plan_error: Option<String>,
    pub est_tok_per_sec: Option<f64>,
    pub bottleneck: Option<String>,
    pub recommendations: Vec<String>,
    pub quant_options: Vec<QuantOption>,
}

/// 设备适配评估（设计文档 9.6）。
pub fn estimate(model: &ModelSpec, nodes: &[NodeProfile], cfg: &PlannerConfig) -> EstimatorReport {
    let master = nodes.iter().find(|n| n.role == NodeRole::Master);
    let (master_needed, master_free, headroom, local_feasible) = match master {
        Some(m) => {
            let needed = model.weight_mb + m.kv_reserve_mb + m.runtime_overhead_mb;
            let headroom = if needed > 0.0 { (m.free_mem_mb - needed) / needed * 100.0 } else { 0.0 };
            (needed, m.free_mem_mb, headroom, m.free_mem_mb >= needed && hosting_gate(m, cfg).is_none())
        }
        None => (0.0, 0.0, 0.0, false),
    };
    let cluster_cap: u32 = nodes.iter().map(|n| layer_capacity(n, model, cfg)).sum();
    let memory = MemoryEstimate {
        master_needed_mb: master_needed,
        master_free_mb: master_free,
        headroom_pct: headroom,
        local_feasible,
        cluster_layer_capacity: cluster_cap,
        model_layers: model.layers,
    };

    let mut reasons: Vec<String> = Vec::new();
    let mut recs: Vec<String> = Vec::new();
    let mut risk = RiskLevel::Green;

    let plan_res = plan_pipeline(model, nodes, cfg);
    let (plan, plan_error) = match plan_res {
        Ok(p) => (Some(p), None),
        Err(e) => {
            risk = RiskLevel::Red;
            reasons.push(format!("无可行分片方案：{}", e.reason));
            recs.push("减少模型层数 / 换更小的量化或模型 / 增加可用设备".into());
            (None, Some(e.reason))
        }
    };

    let mut est_tps = None;
    let mut bottleneck = None;
    if let Some(p) = &plan {
        est_tps = Some(p.est_tok_per_sec);
        bottleneck = Some(format!("{}（{:.0} ms / token，占 {:.0}%）", p.bottleneck_node, p.bottleneck_ms, p.bottleneck_share * 100.0));
        if p.est_tok_per_sec < 1.5 {
            risk = risk.max(RiskLevel::Red);
            reasons.push(format!("预估仅 {:.1} tok/s（< 1.5），交互不可用；瓶颈：{}", p.est_tok_per_sec, p.bottleneck_node));
            recs.push("换更小模型（1.5B）或减少并发 / 降上下文；不要用于实时对话".into());
        } else if p.est_tok_per_sec < 4.0 {
            risk = risk.max(RiskLevel::Yellow);
            reasons.push(format!("预估 {:.1} tok/s（1.5–4），仅适合「勉强可用」的短问答 / 批量摘要", p.est_tok_per_sec));
            recs.push("换 Q4_K_M 或更小模型 / 减少 stage；优先用于应急辅助摘要而非长对话".into());
        }
        if !p.single_node {
            let mobile_stages = p.stages.iter().skip(1).filter(|s| nodes.iter().any(|n| n.node_id == s.node_id && n.kind.is_mobile())).count();
            if mobile_stages >= 3 {
                risk = risk.max(RiskLevel::Yellow);
                reasons.push(format!("依赖 {mobile_stages} 个移动端 stage：Wi-Fi 波动 / 后台限制会放大掉线风险"));
                recs.push("减少移动 stage 数量（≤ 2 个），优先使用桌面 / 平板作为远端 stage".into());
            }
            for s in p.stages.iter().skip(1) {
                if s.net_ms > 80.0 {
                    risk = risk.max(RiskLevel::Yellow);
                    reasons.push(format!("节点 {} 网络开销 {:.0} ms（RTT + 激活传输）偏高", s.node_id, s.net_ms));
                }
            }
            if p.bottleneck_share > 0.45 {
                recs.push(format!("瓶颈节点 {} 占 {:.0}%，建议减少其层数或更换节点", p.bottleneck_node, p.bottleneck_share * 100.0));
            }
        }
    }
    if !local_feasible && plan.is_some() {
        recs.push("主控内存放不下完整模型（单机不可跑），集群方案依赖 worker 在线".into());
    }
    if local_feasible {
        let h = headroom;
        if h < 10.0 {
            risk = risk.max(RiskLevel::Red);
            reasons.push(format!("主控内存余量仅 {:.0}%（< 10%），易 OOM / jetsam", h));
        } else if h < 20.0 {
            risk = risk.max(RiskLevel::Yellow);
            reasons.push(format!("主控内存余量 {:.0}%（10–20%），偏紧", h));
        }
    }
    if let Some(m) = master {
        if m.bench_tps > 0.0 {
            let master_only_ms = model.layers as f64 * (1000.0 * model.layers as f64 / m.bench_tps) + model.fixed_overhead_ms;
            let master_only_tps = 1000.0 / master_only_ms;
            if local_feasible && master_only_tps >= 4.0 && plan.as_ref().map(|p| !p.single_node && p.est_tok_per_sec < master_only_tps).unwrap_or(false) {
                recs.push(format!("主控单机可跑且更快（约 {:.1} tok/s），分布式方案此时并不划算；建议优先单机", master_only_tps));
            }
        }
    }
    if reasons.is_empty() {
        reasons.push("内存余量 ≥ 20%，预估 tok/s ≥ 4，无高延迟节点".into());
    }
    let risk = risk;

    EstimatorReport {
        model: model.name.clone(),
        risk,
        risk_reasons: reasons,
        memory,
        plan,
        plan_error,
        est_tok_per_sec: est_tps,
        bottleneck,
        recommendations: recs,
        quant_options: recommend_quant(cluster_cap as f64 * model.per_layer_weight_mb),
    }
}

/// KV 缓存字节数（设计文档 6.7 公式）：
/// `KV = 2(K,V) × layers × kv_heads × head_dim × ctx × bytes_per_elem`。
pub fn kv_cache_bytes(layers: u32, kv_heads: u32, head_dim: u32, ctx_tokens: u32, bytes_per_elem: f64) -> f64 {
    2.0 * layers as f64 * kv_heads as f64 * head_dim as f64 * ctx_tokens as f64 * bytes_per_elem
}

// ============================== 慢节点熔断 ==============================

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SlowNodeTracker {
    pub window: usize,
    pub factor: f64,
    pub hard_ms: f64,
    pub min_consecutive: usize,
    history: HashMap<String, VecDeque<f64>>,
    consecutive_over: HashMap<String, usize>,
    pub flagged: Vec<String>,
}

impl SlowNodeTracker {
    pub fn new() -> Self {
        SlowNodeTracker { window: 20, factor: 1.8, hard_ms: 2000.0, min_consecutive: 10, history: HashMap::new(), consecutive_over: HashMap::new(), flagged: Vec::new() }
    }

    /// 记录一个 token 的实测耗时；返回该节点是否应标记 SLOW（连续 10 个 token 超过计划 × 1.8 或 > 2 s）。
    pub fn record(&mut self, node_id: &str, planned_ms: f64, actual_ms: f64) -> bool {
        let h = self.history.entry(node_id.to_string()).or_default();
        h.push_back(actual_ms);
        while h.len() > self.window {
            h.pop_front();
        }
        let over = actual_ms > planned_ms * self.factor || actual_ms > self.hard_ms;
        let c = self.consecutive_over.entry(node_id.to_string()).or_insert(0);
        if over {
            *c += 1;
        } else {
            *c = 0;
        }
        let is_slow = *c >= self.min_consecutive;
        if is_slow && !self.flagged.iter().any(|x| x == node_id) {
            self.flagged.push(node_id.to_string());
        }
        is_slow
    }

    pub fn is_flagged(&self, node_id: &str) -> bool {
        self.flagged.iter().any(|x| x == node_id)
    }
}

// ============================== 降级状态机 ==============================

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DegradeLevel {
    /// L0：完整集群分布式推理
    L0Cluster,
    /// L1：重规划（剩余 worker 继续，主控本地兜底）
    L1Replan,
    /// L2：主控单机本地推理
    L2MasterLocal,
    /// L3：主控备用小模型
    L3FallbackModel,
    /// L4：仅聊天 / API 返回 503
    L4ChatOnly,
}

impl DegradeLevel {
    pub fn code(self) -> &'static str {
        match self {
            DegradeLevel::L0Cluster => "L0",
            DegradeLevel::L1Replan => "L1",
            DegradeLevel::L2MasterLocal => "L2",
            DegradeLevel::L3FallbackModel => "L3",
            DegradeLevel::L4ChatOnly => "L4",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            DegradeLevel::L0Cluster => "完整集群：主控 + 远端 worker 流水线推理",
            DegradeLevel::L1Replan => "重规划：在剩余节点上重新分片（≤10 s），会话在 token 边界恢复",
            DegradeLevel::L2MasterLocal => "主控单机：主控内存足够时加载完整模型本地推理",
            DegradeLevel::L3FallbackModel => "备用小模型：主控切换到已预加载的小模型（质量下降，AI 卡片标注）",
            DegradeLevel::L4ChatOnly => "仅聊天：AI 不可用，API 返回 503 AI_UNAVAILABLE，求救 / 聊天照常",
        }
    }
}

/// 事件驱动的降级决策：剩余可用 worker 数、主控能否本地跑完整模型、是否有备用小模型。
pub fn degrade_after_worker_loss(remaining_eligible_workers: usize, master_can_run_full: bool, fallback_model_available: bool) -> DegradeLevel {
    if remaining_eligible_workers > 0 {
        DegradeLevel::L1Replan
    } else if master_can_run_full {
        DegradeLevel::L2MasterLocal
    } else if fallback_model_available {
        DegradeLevel::L3FallbackModel
    } else {
        DegradeLevel::L4ChatOnly
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn master() -> NodeProfile {
        NodeProfile {
            node_id: "master".into(), name: "主控（旧笔记本）".into(), role: NodeRole::Master, kind: DeviceKind::Desktop,
            bench_tps: 3.5, free_mem_mb: 8000.0, runtime_overhead_mb: 768.0, kv_reserve_mb: 500.0,
            rtt_ms: 5.0, bw_mbps: 100.0, accel_score: 0.4, stability: 0.98,
            battery_pct: 100, charging: true, temp_c: 55, thermal: ThermalState::Nominal, load_1m: 0.3,
            opt_in: true, background_restricted: false, unstable: false, admin_locked: false,
        }
    }

    fn worker(id: &str, kind: DeviceKind, bench: f64, rtt: f64, bw: f64, mem: f64) -> NodeProfile {
        NodeProfile {
            node_id: id.into(), name: id.into(), role: NodeRole::Worker, kind,
            bench_tps: bench, free_mem_mb: mem, runtime_overhead_mb: 256.0, kv_reserve_mb: 200.0,
            rtt_ms: rtt, bw_mbps: bw, accel_score: 0.7, stability: 0.95,
            battery_pct: 80, charging: false, temp_c: 38, thermal: ThermalState::Fair, load_1m: 0.2,
            opt_in: true, background_restricted: false, unstable: false, admin_locked: false,
        }
    }

    #[test]
    fn score_formula_matches_hand_computed_example() {
        let n = worker("w1", DeviceKind::Phone, 6.0, 20.0, 25.0, 2500.0);
        let sb = score_node(&n, &PlannerConfig::default());
        let c = 6.0 / 30.0;
        let l = 0.5 * (1.0 - 20.0 / 200.0) + 0.5 * 0.5;
        let e = 1.0; // battery 80, temp 38
        let total = 0.30 * c + 0.20 * l + 0.15 * 0.7 + 0.15 * 0.95 + 0.10 * e + 0.10 * 0.8;
        assert!((sb.c - c).abs() < 1e-9);
        assert!((sb.e - e).abs() < 1e-9);
        assert!((sb.total - total).abs() < 1e-9);
        assert!(sb.eligible);
    }

    #[test]
    fn hard_gates_exclude_unfit_nodes() {
        let cfg = PlannerConfig::default();
        let mut hot = worker("hot", DeviceKind::Phone, 4.0, 20.0, 20.0, 2500.0);
        hot.temp_c = 46;
        assert!(hosting_gate(&hot, &cfg).is_some());
        hot.temp_c = 38;
        hot.thermal = ThermalState::Serious;
        assert!(hosting_gate(&hot, &cfg).is_some());

        let mut low_battery = worker("low", DeviceKind::Phone, 4.0, 20.0, 20.0, 2500.0);
        low_battery.battery_pct = 15;
        assert!(hosting_gate(&low_battery, &cfg).is_some());
        low_battery.charging = true;
        assert!(hosting_gate(&low_battery, &cfg).is_none());

        let far = worker("far", DeviceKind::Desktop, 10.0, 250.0, 5.0, 8000.0);
        assert!(hosting_gate(&far, &cfg).is_some()); // RTT > 100 ms 不进入 PP
        let mut bg = worker("ios-bg", DeviceKind::Phone, 8.0, 20.0, 30.0, 3000.0);
        bg.background_restricted = true;
        assert!(hosting_gate(&bg, &cfg).is_some());
        let mut no_opt = worker("no-opt", DeviceKind::Phone, 8.0, 20.0, 30.0, 3000.0);
        no_opt.opt_in = false;
        assert!(hosting_gate(&no_opt, &cfg).is_some());
    }

    #[test]
    fn layer_capacity_uses_85_percent_and_reserves() {
        let model = ModelSpec::qwen3_4b_q4();
        let cfg = PlannerConfig::default();
        // worker: free 2500 - 256 - 200 = 2044; *0.85 = 1737.4; /62.5 = 27.8 -> 27
        let w = worker("w1", DeviceKind::Phone, 4.0, 20.0, 20.0, 2500.0);
        assert_eq!(layer_capacity(&w, &model, &cfg), 27);
        // master: 8000 - 768 - 500 = 6732; *0.85 = 5722.2; /62.5 = 91.5 -> 91 (capped by L later)
        assert_eq!(layer_capacity(&master(), &model, &cfg), 91);
    }

    #[test]
    fn planner_prefers_distributed_when_faster_than_master_alone() {
        // 主控较弱（2 tok/s），3 台手机更强（各 4 tok/s）。主控内存小到只能放 ~12 层 → 必须分布式
        let model = ModelSpec::qwen3_4b_q4();
        let mut m = master();
        m.free_mem_mb = 1800.0; // 1800-768-500=532; *0.85=452; /62.5 = 7 层
        m.bench_tps = 2.0;
        let nodes = vec![
            m,
            worker("phone-a", DeviceKind::Phone, 4.0, 30.0, 20.0, 2500.0),
            worker("phone-b", DeviceKind::Phone, 4.0, 35.0, 18.0, 2500.0),
            worker("phone-c", DeviceKind::Phone, 4.0, 40.0, 15.0, 2500.0),
        ];
        let plan = plan_pipeline(&model, &nodes, &PlannerConfig::default()).unwrap();
        assert!(!plan.single_node);
        assert_eq!(plan.stages.iter().map(|s| s.layers).sum::<u32>(), model.layers);
        assert_eq!(plan.stages[0].node_id, "master");
        assert!(plan.stages[0].layers >= 2);
        assert_eq!(plan.stages[0].start_layer, 0);
        // 连续覆盖 0..L 无重叠
        for w in plan.stages.windows(2) {
            assert_eq!(w[0].end_layer, w[1].start_layer);
        }
        assert_eq!(plan.stages.last().unwrap().end_layer, model.layers);
        assert!(plan.master_only_tps.is_none()); // 主控单机放不下
        // tok/s = 1000 / total
        assert!((plan.est_tok_per_sec - 1000.0 / plan.total_ms_per_token).abs() < 1e-9);
        // 总耗时 = 各 stage 计算 + 网络 + 固定开销
        let sum: f64 = plan.stages.iter().map(|s| s.compute_ms + s.net_ms).sum::<f64>() + model.fixed_overhead_ms;
        assert!((plan.total_ms_per_token - sum).abs() < 1e-6, "{} vs {}", plan.total_ms_per_token, sum);
    }

    #[test]
    fn dp_matches_brute_force_on_small_instance() {
        // 小实例：L=6 层，主控 2 tok/s（t0=3000ms/层），两个 worker 各 6 tok/s（t=1000ms/层）
        let model = ModelSpec { name: "tiny".into(), layers: 6, weight_mb: 300.0, per_layer_weight_mb: 50.0, hidden_bytes: 2048.0, fixed_overhead_ms: 0.0 };
        let mut m = master();
        m.free_mem_mb = 1800.0; // usable=532; *0.85/50 = 9 层
        m.bench_tps = 2.0;
        let w1 = worker("w1", DeviceKind::Phone, 6.0, 20.0, 20.0, 2500.0);
        let w2 = worker("w2", DeviceKind::Phone, 6.0, 30.0, 20.0, 2500.0);
        let nodes = vec![m, w1.clone(), w2.clone()];
        let plan = plan_pipeline(&model, &nodes, &PlannerConfig::default()).unwrap();
        // 暴力枚举所有 (k0,k1,k2) 与是否用 w2
        let t0 = 1000.0 / (2.0 * 6.0);
        let t1 = 1000.0 / (6.0 * 6.0);
        let r1 = 20.0 + 2048.0 / (20.0 * 1e6 / 8.0 / 1000.0);
        let r2 = 30.0 + 2048.0 / (20.0 * 1e6 / 8.0 / 1000.0);
        let mut best = f64::INFINITY;
        for k0 in 2..=6 {
            if k0 == 6 {
                best = best.min(k0 as f64 * t0);
            }
            for k1 in 1..=(6 - k0) {
                if k0 + k1 == 6 {
                    best = best.min(k0 as f64 * t0 + k1 as f64 * t1 + r1);
                }
                let k2 = 6 - k0 - k1;
                if k2 >= 1 {
                    best = best.min(k0 as f64 * t0 + k1 as f64 * t1 + r1 + k2 as f64 * t1 + r2);
                }
            }
        }
        assert!((plan.total_ms_per_token - best).abs() < 1e-6, "dp={} brute={}", plan.total_ms_per_token, best);
    }

    #[test]
    fn planner_returns_master_only_when_that_is_faster() {
        let model = ModelSpec::small_1_5b_q4();
        let mut m = master();
        m.bench_tps = 30.0; // 强主控
        let nodes = vec![m, worker("slow-phone", DeviceKind::Phone, 1.0, 50.0, 5.0, 2500.0)];
        let plan = plan_pipeline(&model, &nodes, &PlannerConfig::default()).unwrap();
        assert!(plan.single_node);
        assert_eq!(plan.stages.len(), 1);
        assert_eq!(plan.stages[0].node_id, "master");
        assert!((plan.est_tok_per_sec - 1000.0 / (28.0 * (1000.0 / (30.0 * 28.0)) + 20.0)).abs() < 1e-9);
        assert!((plan.speedup_vs_master.unwrap() - 1.0).abs() < 1e-9);
    }

    #[test]
    fn planner_reports_unfeasible_when_layers_insufficient() {
        let model = ModelSpec::qwen3_4b_q4(); // 36 层
        let mut m = master();
        m.free_mem_mb = 1800.0; // 7 层
        let w = worker("phone-a", DeviceKind::Phone, 4.0, 30.0, 20.0, 2500.0); // 27 层 → 共 34 < 36
        let err = plan_pipeline(&model, &[m, w], &PlannerConfig::default()).unwrap_err();
        assert!(err.reason.contains("层数不足"), "{}", err.reason);
    }

    #[test]
    fn planner_respects_max_remote_stages_and_excludes() {
        let model = ModelSpec::qwen3_4b_q4();
        let mut m = master();
        m.free_mem_mb = 1800.0; // 7 层
        m.bench_tps = 2.0;
        let mut nodes = vec![m];
        for i in 0..6 {
            nodes.push(worker(&format!("w{i}"), DeviceKind::Phone, 5.0, 20.0 + i as f64, 20.0, 2500.0));
        }
        let cfg = PlannerConfig { max_remote_stages: 2, ..Default::default() };
        let plan = plan_pipeline(&model, &nodes, &cfg).unwrap();
        assert_eq!(plan.stages.len(), 3); // 主控 + 2 个远端
        assert!(plan.excluded.iter().any(|(id, _)| id == "w5" || id == "w4"));
    }

    #[test]
    fn estimator_marks_barely_runnable_cluster_yellow() {
        let model = ModelSpec::qwen3_4b_q4();
        let mut m = master();
        m.free_mem_mb = 1800.0;
        m.bench_tps = 2.6;
        let nodes = vec![m, worker("phone-a", DeviceKind::Phone, 2.6, 30.0, 25.0, 2500.0), worker("phone-b", DeviceKind::Phone, 2.6, 35.0, 25.0, 2500.0)];
        let rep = estimate(&model, &nodes, &PlannerConfig::default());
        assert!(rep.plan.is_some());
        assert!(rep.memory.local_feasible == false);
        assert!(matches!(rep.risk, RiskLevel::Yellow | RiskLevel::Red));
        assert!(!rep.quant_options.is_empty());
        assert!(!rep.recommendations.is_empty());
    }

    #[test]
    fn estimator_green_for_strong_master_and_red_for_impossible() {
        let model = ModelSpec::small_1_5b_q4();
        let mut m = master();
        m.free_mem_mb = 6000.0;
        m.bench_tps = 12.0;
        let nodes = vec![m.clone(), worker("w", DeviceKind::Desktop, 12.0, 10.0, 100.0, 8000.0)];
        let rep = estimate(&model, &nodes, &PlannerConfig::default());
        assert_eq!(rep.risk, RiskLevel::Green, "{:?}", rep.risk_reasons);
        assert!(rep.memory.local_feasible);
        assert!(rep.memory.headroom_pct >= 20.0);

        m.free_mem_mb = 500.0; // 主控连 2 层都放不下
        let rep2 = estimate(&model, &[m], &PlannerConfig::default());
        assert_eq!(rep2.risk, RiskLevel::Red);
        assert!(rep2.plan_error.is_some());
    }

    #[test]
    fn kv_cache_formula() {
        // 36 层、8 KV heads、head_dim 128、ctx 4096、FP16(2 bytes)
        let b = kv_cache_bytes(36, 8, 128, 4096, 2.0);
        assert_eq!(b, 2.0 * 36.0 * 8.0 * 128.0 * 4096.0 * 2.0);
        assert!((b / 1024.0 / 1024.0 - 576.0).abs() < 1e-6); // 576 MiB
        // q8_0 KV 约减半
        let half = kv_cache_bytes(36, 8, 128, 4096, 1.0);
        assert!((half / b - 0.5).abs() < 1e-9);
    }

    #[test]
    fn slow_node_tracker_flags_after_consecutive_slow_tokens() {
        let mut t = SlowNodeTracker::new();
        for i in 0..9 {
            assert!(!t.record("phone-a", 300.0, 600.0), "token {i}");
        }
        assert!(!t.is_flagged("phone-a"));
        assert!(t.record("phone-a", 300.0, 600.0)); // 第 10 个连续慢 token
        assert!(t.is_flagged("phone-a"));
        // 快 token 重置连续计数
        for _ in 0..20 {
            t.record("phone-b", 300.0, 310.0);
        }
        assert!(!t.is_flagged("phone-b"));
        // 单 token 超过 2s 硬阈值也只计 1 次，需连续 10 次
        for _ in 0..9 {
            assert!(!t.record("phone-c", 300.0, 2100.0));
        }
        assert!(t.record("phone-c", 300.0, 2100.0));
    }

    #[test]
    fn degrade_levels_follow_plan_b() {
        assert_eq!(degrade_after_worker_loss(2, false, false), DegradeLevel::L1Replan);
        assert_eq!(degrade_after_worker_loss(0, true, false), DegradeLevel::L2MasterLocal);
        assert_eq!(degrade_after_worker_loss(0, false, true), DegradeLevel::L3FallbackModel);
        assert_eq!(degrade_after_worker_loss(0, false, false), DegradeLevel::L4ChatOnly);
        assert!(DegradeLevel::L0Cluster < DegradeLevel::L4ChatOnly);
    }
}