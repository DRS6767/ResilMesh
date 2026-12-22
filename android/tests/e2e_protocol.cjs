#!/usr/bin/env node
/*
 * ResiliMesh 安卓端双包 —— 协议与界面联动端到端测试
 *
 * 做法：用 jsdom 分别加载 主控端 index.html 与 分机端 index.html，
 * 每个窗口注入假的 NativeBridge（info/cmd/poll），由内存 UDP 总线按
 * “主控固定 47820 端口，分机临时端口，支持 255.255.255.255 广播与 127.0.0.1 回环”的规则路由。
 * 测试通过真实 DOM 点击（批准、禁言、移出、SOS 长按、生成简报等）驱动两端状态机。
 *
 * 运行：先 npm i jsdom（任意目录），再：
 *   JSDOM_PATH=/path/to/node_modules/jsdom node tests/e2e_protocol.cjs
 */
const fs = require('fs');
const path = require('path');
let jsdom;
try {
  jsdom = require(process.env.JSDOM_PATH || 'jsdom');
} catch (e) {
  jsdom = require('/tmp/rmtest/node_modules/jsdom');
}
const { JSDOM, VirtualConsole } = jsdom;

const ROOT = path.resolve(__dirname, '..');
const masterHtml = fs.readFileSync(path.join(ROOT, 'master/assets/www/index.html'), 'utf8');
const memberHtml = fs.readFileSync(path.join(ROOT, 'member/assets/www/index.html'), 'utf8');

let passed = 0, failed = 0;
const failures = [];
function ok(cond, name, extra) {
  if (cond) { passed++; console.log('  ✓ ' + name); }
  else { failed++; failures.push(name + (extra ? ' — ' + extra : '')); console.log('  ✗ ' + name + (extra ? ' — ' + extra : '')); }
}
const sleep = ms => new Promise(r => setTimeout(r, ms));
async function until(fn, timeout, name) {
  const t0 = Date.now();
  while (Date.now() - t0 < (timeout || 3000)) {
    let v = false;
    try { v = !!fn(); } catch (e) { v = false; }
    if (v) return true;
    await sleep(60);
  }
  if (name) ok(false, name + '（等待超时 ' + (timeout || 3000) + 'ms）');
  return false;
}

/* ---------------- 内存 UDP 总线 ---------------- */
const MESH_PORT = 47900;
class Bus {
  constructor() { this.endpoints = []; this.log = []; this.allow = null; this.blockMeshTo = null; }
  add(ep) { if (ep.mesh === undefined) ep.mesh = true; this.endpoints.push(ep); }
  // sock: 'room'（分机临时端口 / 主控 47820）或 'mesh'（所有设备固定 47900）
  route(from, sock, destIp, destPort, data) {
    if (arguments.length === 4) { data = destPort; destPort = destIp; destIp = sock; sock = 'room'; }
    const srcPort = sock === 'mesh' ? MESH_PORT : from.port;
    const event = JSON.stringify({ ev: 'udp', from: from.ip, port: srcPort, sock: sock || 'room', data: data });
    let delivered = 0;
    for (const ep of this.endpoints) {
      if (ep.bridge === from) continue;
      const isMesh = destPort === MESH_PORT;
      const ipMatch = destIp === ep.ip || (destIp === '255.255.255.255' && (isMesh ? ep.mesh : ep.broadcast)) || (destIp === '127.0.0.1' && ep.loopback);
      const portMatch = isMesh ? ep.mesh : destPort === ep.port;
      if (!(ipMatch && portMatch)) continue;
      if (this.allow && !this.allow(from, { sock: sock || 'room', ip: destIp, port: destPort }, ep)) continue;
      ep.enqueue(event); delivered++;
    }
    this.log.push({ from: from.ip + ':' + srcPort, sock: sock || 'room', to: destIp + ':' + destPort, t: data && data.t, code: data && data.code, delivered, bytes: Buffer.byteLength(JSON.stringify(data || {}), 'utf8') });
  }
}

class FakeBridge {
  constructor(bus, opts) {
    this.bus = bus;
    this.ip = opts.ip;
    this.port = opts.port;
    this.mode = opts.mode || 'member';
    this.inbox = [];
    this.cmds = [];
    this.infoData = Object.assign({
      mode: this.mode,
      packageName: 'com.resilmesh.' + this.mode,
      version: '0.2.0',
      model: 'Pixel 8', manufacturer: 'Google', android: '14', sdkInt: 34,
      localIps: [opts.ip], udpReady: true, udpError: '', port: opts.port,
      meshReady: true, meshError: '', meshPort: 47900,
      batteryPct: 82, charging: false, tempC: 31.5
    }, opts.info || {});
  }
  enqueue(json) { this.inbox.push(json); }
  poll() { if (!this.inbox.length) return ''; const batch = this.inbox.splice(0, this.inbox.length); return '[' + batch.join(',') + ']'; }
  info() { return JSON.stringify(this.infoData); }
  cmd(json) {
    let req; try { req = JSON.parse(json); } catch (e) { return 'err:bad_json'; }
    this.cmds.push(req);
    if (req.cmd === 'send') { this.bus.route(this, req.sock || 'room', req.ip, req.port || (req.sock === 'mesh' ? 47900 : 47820), req.data); return 'ok'; }
    return 'ok';
  }
}

/* ---------------- 页面加载与 DOM 工具 ---------------- */
function loadPage(html, bridge, label) {
  const vc = new VirtualConsole();
  const errors = [];
  vc.on('jsdomError', e => {
    const s = String((e && e.message) || e);
    if (!/Could not parse CSS|Error: Not implemented/.test(s)) errors.push(s);
  });
  const dom = new JSDOM(html, {
    runScripts: 'dangerously', pretendToBeVisual: true,
    url: 'https://' + label + '.resilmesh.test/',
    virtualConsole: vc,
    beforeParse(window) { window.NativeBridge = bridge; }
  });
  dom.window.__errors = errors;
  return dom.window;
}
function click(el) {
  if (!el) throw new Error('click: element is null');
  el.dispatchEvent(new el.ownerDocument.defaultView.MouseEvent('click', { bubbles: true, cancelable: true }));
}
function setInput(win, el, value) {
  el.value = value;
  el.dispatchEvent(new win.Event('input', { bubbles: true }));
}
function txt(win) { const app = win.document.getElementById('app'); return (app ? app.textContent : '').replace(/\s+/g, ' '); }
function tab(win, name) { win.__RM.switchTab(name); }

function msgsOf(win) { return win.__RM.state().messages; }

async function main() {
  const bus = new Bus();
  const mBridge = new FakeBridge(bus, { ip: '192.168.1.10', port: 47820, mode: 'master', info: { localIps: ['192.168.1.10'], batteryPct: 88, tempC: 36 } });
  const aBridge = new FakeBridge(bus, { ip: '192.168.1.21', port: 51001, mode: 'member', info: { localIps: ['192.168.1.21'] } });
  const bBridge = new FakeBridge(bus, { ip: '192.168.1.22', port: 51002, mode: 'member', info: { localIps: ['192.168.1.22'] } });
  bus.add({ ip: '192.168.1.10', port: 47820, bridge: mBridge, enqueue: s => mBridge.enqueue(s), broadcast: true, loopback: true });
  bus.add({ ip: '192.168.1.21', port: 51001, bridge: aBridge, enqueue: s => aBridge.enqueue(s), broadcast: false, loopback: false });
  bus.add({ ip: '192.168.1.22', port: 51002, bridge: bBridge, enqueue: s => bBridge.enqueue(s), broadcast: false, loopback: false });
  // 让 bridge 也能被总线识别为 “from”
  mBridge.enqueue = s => mBridge.inbox.push(s);
  aBridge.enqueue = s => aBridge.inbox.push(s);
  bBridge.enqueue = s => bBridge.inbox.push(s);

  console.log('\n== 0. 启动主控与分机 A ==');
  const M = loadPage(masterHtml, mBridge, 'master');
  const A = loadPage(memberHtml, aBridge, 'member-a');
  await sleep(350);
  ok(!!M.__RM && !!A.__RM, '主控端与分机端脚本加载成功');
  ok(A.__RM.state().nodeId.indexOf('phone-') === 0, '分机生成持久化节点 ID：' + A.__RM.state().nodeId);
  ok(A.__RM.net().phase === 'searching', '分机初始处于搜索主控状态');

  console.log('\n== 1. 局域网发现 → 待审批 ==');
  const nodeA = A.__RM.state().nodeId;
  A.__RM.sendDiscover();
  await until(() => A.__RM.net().phase === 'waiting' && M.__RM.state().members[nodeA] && M.__RM.state().members[nodeA].status === 'pending', 3000, '分机进入等待审批，主控收到 pending 申请');
  ok(A.__RM.net().masterIp === '192.168.1.10', '分机从 master_here 学到主控 IP', A.__RM.net().masterIp);
  ok(M.__RM.state().members[nodeA] && M.__RM.state().members[nodeA].status === 'pending', '主控收到入群申请并置为 pending');
  ok(txt(M).indexOf('等待审批入群') >= 0, '主控总览出现待审批提示条');
  ok(txt(A).indexOf('等待主控在「总览」里批准') >= 0 && txt(A).indexOf('世界频道已自动加入') >= 0, '分机横幅显示等待主控批准（同时提示世界频道已自动加入）');
  ok(M.__RM.state().members[nodeA].battery === 82 && M.__RM.state().members[nodeA].opt_in === true, '主控记录分机设备快照（电量 82% / 算力 opt-in=true）');

  console.log('\n== 2. 主控在界面上批准入群 ==');
  const approveABtn = M.document.querySelector('#view [data-act="approve"]');
  click(approveABtn);
  await until(() => A.__RM.net().phase === 'joined', 2500, '分机收到 approved 进入已加入');
  ok(M.__RM.state().members[nodeA].status === 'approved', '主控侧成员状态 approved');
  ok(A.__RM.state().messages.some(m => m.id === 'seed-official-1'), '分机入群后同步到主控的历史官方通知');
  ok(A.__RM.state().messages.some(m => m.kind === 'system' && m.text.indexOf('加入了房间') >= 0), '分机收到“加入房间”系统消息');
  ok(A.__RM.state().epoch === 1, '分机 epoch=1');
  tab(A, 'chat');
  await sleep(100);
  const aInput = A.document.getElementById('chatInput');
  ok(aInput && !aInput.disabled, '入群后分机聊天输入框可用');

  console.log('\n== 3. 分机 → 主控 普通聊天 ==');
  const text1 = 'A栋3单元安全，2 人已撤离，报告完毕';
  setInput(A, A.document.getElementById('chatInput'), text1);
  click(A.document.querySelector('#sendBtn'));
  await until(() => msgsOf(M).some(m => m.text === text1), 2000, '主控收到分机消息');
  const mMsg1 = msgsOf(M).find(m => m.text === text1);
  ok(mMsg1 && mMsg1.sender_id === nodeA && mMsg1.kind === 'text', '主控侧消息 sender_id/kind 正确（不可伪造身份）');
  ok(mMsg1.sender_name === A.__RM.state().nodeName, '主控侧使用登记的节点名称');
  await until(() => A.__RM.state().pendingTexts.length === 0 && msgsOf(A).some(m => m.text === text1), 2000, '分机收到回显并清空待发');
  tab(M, 'chat');
  await sleep(120);
  ok(M.document.getElementById('chatBody').textContent.indexOf(text1) >= 0, '主控聊天页渲染出该消息气泡');

  console.log('\n== 4. 主控 → 分机：普通消息 + 官方通知 ==');
  setInput(M, M.document.getElementById('chatInput'), '请大家报告各单元电量与位置');
  click(M.document.querySelector('#view [data-act="send"]'));
  await until(() => msgsOf(A).some(m => m.text === '请大家报告各单元电量与位置'), 2000, '分机收到主控普通消息');
  click(M.document.querySelector('#view [data-act="chat-mode"][data-id="official"]'));
  const officialText = '官方通知：请各分机保持冷静，等待统一安排。';
  setInput(M, M.document.getElementById('chatInput'), officialText);
  click(M.document.querySelector('#view [data-act="send"]'));
  await until(() => msgsOf(A).some(m => m.kind === 'official' && m.text === officialText), 2000, '分机收到官方通知');
  tab(A, 'chat');
  await sleep(120);
  ok(A.document.getElementById('chatBody').textContent.indexOf('官方通知') >= 0, '分机聊天页以“官方通知”蓝色气泡样式渲染');
  ok(M.__RM.state().messages.some(m => m.kind === 'official' && m.text === officialText), '主控侧记录为 official');

  console.log('\n== 5. SOS：提前松手取消 → 长按 1.2 秒触发 → 主控弹窗确认 ==');
  tab(A, 'sos');
  await sleep(100);
  click(A.document.querySelector('#view [data-act="loc"][data-id="A栋3单元"]'));
  const noteEl = A.document.getElementById('sosNote');
  setInput(A, noteEl, '3楼302有老人');
  const histBefore = A.__RM.state().sosHistory.length;
  // 5a. 提前松手
  A.document.getElementById('sosBtn').dispatchEvent(new A.Event('pointerdown', { bubbles: true, cancelable: true }));
  await sleep(380);
  A.document.getElementById('sosBtn').dispatchEvent(new A.Event('pointerup', { bubbles: true, cancelable: true }));
  await sleep(200);
  ok(A.__RM.state().outbox.length === 0 && A.__RM.state().sosHistory.length === histBefore, '按住 0.38 秒就松手：SOS 被取消，不发包');
  // 5b. 长按 1.2 秒
  A.document.getElementById('sosBtn').dispatchEvent(new A.Event('pointerdown', { bubbles: true, cancelable: true }));
  await until(() => M.__RM.state().alerts.length === 1, 3000, '长按 1.2 秒后主控收到 SOS（约 1.2s + 轮询）');
  const alert1 = M.__RM.state().alerts[0];
  ok(alert1 && alert1.status === 'open' && alert1.node_id === nodeA, '主控生成开放 SOS 告警（node_id 正确）');
  ok(alert1.location === 'A栋3单元' && alert1.text.indexOf('3楼302有老人') >= 0, 'SOS 携带预设位置与补充说明');
  await until(() => A.__RM.state().sosHistory[0] && A.__RM.state().sosHistory[0].status === 'sent' && A.__RM.state().outbox.length === 0, 2500, '分机 SOS 记录变为“已发出”且发件箱清空');
  ok(A.__RM.state().outbox.length === 0, '主控回显后分机发件箱清空');
  ok(M.document.getElementById('mask').classList.contains('show') && M.document.getElementById('sheet').textContent.indexOf('收到 SOS 求救') >= 0, '主控弹出 SOS 确认弹窗');
  click(M.document.querySelector('#mask [data-act="confirm-alert"]'));
  await until(() => A.__RM.state().sosHistory[0].status === 'confirmed', 2500, '主控确认后分机 SOS 变为“主控已确认”');
  ok(M.__RM.state().alerts[0].status === 'confirmed', '主控告警状态 confirmed');
  const sosId1 = A.__RM.state().sosHistory[0].id;
  ok(msgsOf(A).some(m => m.kind === 'official' && m.ref_msg_id === sosId1), '分机收到带 ref_msg_id 的官方确认通知');
  await sleep(150);
  tab(A, 'sos');
  await sleep(100);
  ok(txt(A).indexOf('主控已确认') >= 0, '分机求救记录页显示“主控已确认”');
  // 5c. 冷却
  A.__RM.triggerSos();
  await sleep(350);
  ok(A.__RM.state().outbox.length === 0 && M.__RM.state().alerts.length === 1, '10 秒冷却期内重复触发被拦截');
  A.__RM.state().sosCooldownUntil = 0;

  console.log('\n== 6. 禁言：拦截普通消息，但 SOS 永远放行 ==');
  tab(M, 'network');
  await sleep(120);
  click(M.document.querySelector('#view [data-act="mute"]'));
  await until(() => A.__RM.state().muted === true, 2500, '分机收到 state 禁言');
  tab(A, 'chat');
  await sleep(150);
  ok(A.document.getElementById('chatInput').disabled === true && A.document.getElementById('sendBtn').disabled === true, '禁言后分机输入框与发送按钮被禁用');
  ok(txt(A).indexOf('普通消息不可发送，SOS 求救仍可使用') >= 0, '分机提示“禁言时 SOS 仍可使用”');
  const mutedText = '禁言期间不应该发出去的消息';
  A.document.getElementById('chatInput').disabled = false; // 强制绕过 disabled 以测试逻辑层拦截
  setInput(A, A.document.getElementById('chatInput'), mutedText);
  A.__RM.sendText();
  await sleep(500);
  ok(!msgsOf(M).some(m => m.text === mutedText), '禁言期间普通消息不会到达主控');
  // 逻辑层直接发包：主控必须回 0x2003 permission_denied
  const nodeObjA = { ip: '192.168.1.21', port: 51001 };
  const probeCmdsBefore = aBridge.inbox.length;
  bus.route(aBridge, '192.168.1.10', 47820, { t: 'chat', node_id: nodeA, msg: { id: 'muted-raw-1', kind: 'text', text: 'raw muted', ts: Date.now() } });
  await sleep(350);
  ok(!msgsOf(M).some(m => m.id === 'muted-raw-1'), '绕过 UI 直接发 chat：主控拒绝');
  ok(bus.log.some(l => l.to === '192.168.1.21:51001' && l.t === 'reject' && l.code === '0x2003' && l.delivered === 1), '主控向分机回 0x2003 permission_denied 拒绝回执');
  // 禁言下发 SOS
  A.__RM.state().sosCooldownUntil = 0;
  A.__RM.triggerSos();
  await until(() => M.__RM.state().alerts.length === 2, 2500, '禁言状态下 SOS 仍被主控接收');
  ok(M.__RM.state().alerts[0].status === 'open' && M.__RM.state().alerts[0].node_id === nodeA, '禁言期间 SOS 生成新告警');
  await sleep(150);
  click(M.document.querySelector('#mask [data-act="confirm-alert"]'));
  await until(() => A.__RM.state().sosHistory[0].status === 'confirmed', 2500, '禁言期间 SOS 同样能收到主控确认');
  // 解除禁言
  tab(M, 'network');
  await sleep(120);
  click(M.document.querySelector('#view [data-act="unmute"]'));
  await until(() => A.__RM.state().muted === false, 2500, '分机收到解除禁言');
  tab(A, 'chat');
  await sleep(150);
  ok(!A.document.getElementById('chatInput').disabled, '解除禁言后输入框恢复可用');
  const textAfterUnmute = '禁言已解除，恢复正常通信';
  setInput(A, A.document.getElementById('chatInput'), textAfterUnmute);
  click(A.document.getElementById('sendBtn'));
  await until(() => msgsOf(M).some(m => m.text === textAfterUnmute), 2500, '解除禁言后普通消息恢复正常');

  console.log('\n== 7. 移出房间 → epoch 轮换 → 重新申请 ==');
  tab(M, 'network');
  await sleep(120);
  click(M.document.querySelector('#view [data-act="kick"]'));
  await until(() => M.__RM.state().epoch === 2 && A.__RM.net().phase === 'kicked', 2500, '主控 epoch 1→2 且分机收到 kicked');
  ok(M.__RM.state().members[nodeA].status === 'kicked', '主控侧成员状态 kicked');
  ok(txt(A).indexOf('已被主控移出房间') >= 0, '分机横幅提示已被移出');
  ok(A.__RM.state().epoch === 2, '被移出分机得知新 epoch=2');
  ok(msgsOf(M).some(m => m.kind === 'system' && m.text.indexOf('epoch 轮换为 2') >= 0), '主控记录 epoch 轮换系统消息（广播给其余已入群分机）');
  tab(A, 'chat');
  await sleep(150);
  ok(A.document.getElementById('chatInput').disabled === true, '被移出后分机无法发言');
  // 重新申请
  click(A.document.querySelector('#banner [data-act="reapply"]'));
  await until(() => A.__RM.net().phase === 'waiting' && M.__RM.state().members[nodeA].status === 'pending', 2500, '分机重新申请后回到等待审批');
  ok(M.__RM.state().members[nodeA].status === 'pending', '主控重新把被移出者作为 pending 申请');
  tab(M, 'home');
  await sleep(200);
  const reapprove = M.document.querySelector('#view [data-act="approve"][data-id="' + nodeA + '"]');
  click(reapprove);
  await until(() => A.__RM.net().phase === 'joined' && A.__RM.state().epoch === 2 && M.__RM.state().members[nodeA].status === 'approved', 2500, '主控再次批准，分机以 epoch 2 重新加入');
  tab(A, 'chat');
  await sleep(120);
  const textAfterRejoin = '重新入群成功，继续报告';
  setInput(A, A.document.getElementById('chatInput'), textAfterRejoin);
  click(A.document.getElementById('sendBtn'));
  await until(() => msgsOf(M).some(m => m.text === textAfterRejoin), 2500, '重新入群后聊天恢复正常');

  console.log('\n== 8. 分机 B：离线发件箱 SOS → 入群自动补发 ==');
  const B = loadPage(memberHtml, bBridge, 'member-b');
  await sleep(350);
  ok(!!B.__RM, '分机 B 脚本加载成功');
  B.__RM.triggerSos();
  await sleep(120);
  ok(B.__RM.state().outbox.length === 1 && B.__RM.state().sosHistory[0].status === 'pending', 'B 未入群时 SOS 进入本机发件箱（待补发）');
  const nodeB = B.__RM.state().nodeId;
  B.__RM.sendDiscover();
  await until(() => B.__RM.net().phase === 'waiting', 2500, 'B 发现主控并提交申请');
  await until(() => M.__RM.state().members[nodeB] && M.__RM.state().members[nodeB].status === 'pending', 2000, '主控收到 B 的申请');
  tab(M, 'home');
  await sleep(200);
  click(M.document.querySelector('#view [data-act="approve"][data-id="' + nodeB + '"]'));
  await until(() => B.__RM.net().phase === 'joined', 2500, 'B 获批入群');
  await until(() => M.__RM.state().alerts.length === 3, 2500, 'B 的离线 SOS 在入群后自动补发到主控');
  await until(() => B.__RM.state().outbox.length === 0 && B.__RM.state().sosHistory[0].status === 'sent', 2000, 'B 发件箱清空，记录变为已发出');
  await sleep(200);
  click(M.document.querySelector('#mask [data-act="confirm-alert"]'));
  await until(() => B.__RM.state().sosHistory[0].status === 'confirmed', 2500, 'B 收到主控确认');
  ok(true, '离线 SOS 补发 → 主控确认全链路通过');

  console.log('\n== 9. 去重 / 权限 / 伪造官方通知 ==');
  const alertsBefore = M.__RM.state().alerts.length, msgsBefore = M.__RM.state().messages.length;
  const dupSos = { t: 'sos', node_id: nodeB, msg: { id: 'sos-dup-test', kind: 'sos', text: '重复求助测试', location: 'C栋', ts: Date.now() } };
  bus.route(bBridge, '192.168.1.10', 47820, dupSos);
  bus.route(bBridge, '192.168.1.10', 47820, dupSos);
  await sleep(450);
  ok(M.__RM.state().alerts.length === alertsBefore + 1, '同一 SOS msg_id 重复上报只生成 1 条告警', 'before=' + alertsBefore + ' after=' + M.__RM.state().alerts.length);
  ok(M.__RM.state().messages.filter(m => m.id === 'sos-dup-test').length === 1, '同一 SOS msg_id 在消息流中只出现 1 次');
  const dupChat = { t: 'chat', node_id: nodeB, msg: { id: 'chat-dup-test', kind: 'text', text: '重复聊天测试', ts: Date.now() } };
  bus.route(bBridge, '192.168.1.10', 47820, dupChat);
  bus.route(bBridge, '192.168.1.10', 47820, dupChat);
  await sleep(400);
  ok(M.__RM.state().messages.filter(m => m.id === 'chat-dup-test').length === 1, '同一 chat msg_id 重复上报只记录 1 次');
  // 非成员发 chat → 0x2002
  const probe = { ip: '192.168.1.99', port: 55555, inbox: [], enqueue(s) { this.inbox.push(s); } };
  bus.add(Object.assign({ bridge: probe, broadcast: false, loopback: false }, probe));
  bus.route(probe, '192.168.1.10', 47820, { t: 'chat', node_id: 'phone-evil', msg: { id: 'evil-1', kind: 'text', text: 'I am not a member', ts: Date.now() } });
  await sleep(400);
  ok(probe.inbox.some(s => s.indexOf('0x2002') >= 0 && s.indexOf('not_a_member') >= 0), '未入群节点发消息被拒：0x2002 not_a_member');
  ok(!msgsOf(M).some(m => m.id === 'evil-1'), '非成员消息未进入房间消息流');
  // 伪造官方通知：成员发的 kind:official 只能以普通文本落地
  bus.route(bBridge, '192.168.1.10', 47820, { t: 'chat', node_id: nodeB, msg: { id: 'forge-official-1', kind: 'official', text: '【伪造】主控宣布全部撤离', ts: Date.now() } });
  await sleep(450);
  const forged = msgsOf(M).find(m => m.id === 'forge-official-1');
  ok(forged && forged.kind === 'text' && forged.sender_id === nodeB, '成员伪造 kind=official：主控按普通成员消息落地（不获得官方身份）');
  ok(msgsOf(A).filter(m => m.id === 'forge-official-1').every(m => m.kind === 'text'), '其他分机收到的伪造消息也是普通文本气泡');

  console.log('\n== 10. 断线检测与自动重连 ==');
  A.__RM.net().lastRecv = Date.now() - 9000;
  A.__RM.scheduler();
  ok(A.__RM.net().phase === 'searching', '超过 8 秒无主控报文 → 分机判定断线并重新搜索');
  await until(() => A.__RM.net().phase === 'joined', 3500, '重新发现主控后自动（免重新审批）回到已加入');
  ok(A.__RM.state().epoch === 2, '重连后 epoch 保持为 2');
  ok(msgsOf(A).some(m => m.text === textAfterRejoin), '重连后聊天历史仍在');

  console.log('\n== 11. 主控：事件复核、七节简报、改名 ==');
  tab(M, 'events');
  await sleep(180);
  ok(txt(M).indexOf('规则兜底态势') >= 0 && txt(M).indexOf('inc_20261222_0006') >= 0, '主控事件页展示 9 起种子事件（含位置待核实/优先级排序）');
  const confirmClusterBtn = M.document.querySelector('#view [data-act="cluster-confirm"]');
  click(confirmClusterBtn);
  await sleep(220);
  const confirmedCount = M.__RM.state().clusters.filter(c => c.review_state === 'CONFIRMED').length;
  ok(confirmedCount === 1, '人工确认 1 起事件');
  const confirmedCluster = M.__RM.state().clusters.find(c => c.review_state === 'CONFIRMED');
  ok(confirmedCluster.review_log.length === 1 && confirmedCluster.review_log[0].operator === M.__RM.state().masterName, '复核日志记录操作者与时间');
  click(M.document.querySelector('#view [data-act="make-brief"]'));
  await sleep(200);
  const sheet = M.document.getElementById('sheet');
  ok(M.document.getElementById('mask').classList.contains('show'), '生成简报弹出底部面板');
  ok(sheet.textContent.indexOf('灾情简报') >= 0 && sheet.querySelectorAll('h2').length === 5, '简报包含标题与五个二级小节', 'h2=' + sheet.querySelectorAll('h2').length);
  ok(sheet.textContent.indexOf('已人工确认') >= 0 && sheet.textContent.indexOf('待人工复核') >= 0, '简报反映事件复核状态');
  ok(sheet.textContent.indexOf('规则兜底') >= 0 && sheet.textContent.indexOf('非AI 模型') >= 0, '简报带“规则生成 / 非AI 模型 / 需人工复核”标识');
  click(M.document.querySelector('#mask [data-act="close-sheet"]'));
  await sleep(120);
  ok(!M.document.getElementById('mask').classList.contains('show'), '关闭简报面板');
  tab(M, 'settings');
  await sleep(120);
  setInput(M, M.document.getElementById('nameInput'), '现场指挥-主控A');
  click(M.document.querySelector('#view [data-act="save-name"]'));
  await sleep(160);
  ok(M.__RM.state().masterName === '现场指挥-主控A', '主控改名生效');
  tab(M, 'chat');
  await sleep(120);
  setInput(M, M.document.getElementById('chatInput'), '改名后的主控消息');
  click(M.document.querySelector('#view [data-act="send"]'));
  await until(() => msgsOf(A).some(m => m.text === '改名后的主控消息'), 2500, '分机收到改名后的主控消息');
  ok(msgsOf(A).find(m => m.text === '改名后的主控消息').sender_name === '现场指挥-主控A', '新消息携带新主控名称');

  console.log('\n== 12. 分机设备：电量/温度硬门槛 + 算力开关 + 单机演示 ==');
  const dBridge = new FakeBridge(bus, { ip: '192.168.1.30', port: 51003, mode: 'member', info: { localIps: ['192.168.1.30'], batteryPct: 15, charging: false, tempC: 30 } });
  dBridge.enqueue = s => dBridge.inbox.push(s);
  bus.add({ ip: '192.168.1.30', port: 51003, bridge: dBridge, enqueue: s => dBridge.inbox.push(s), broadcast: false, loopback: false });
  const D = loadPage(memberHtml, dBridge, 'member-d');
  await sleep(350);
  tab(D, 'device');
  await until(() => txt(D).indexOf('stop_compute') >= 0, 4000, '电量 15% 未充电 → 显示 stop_compute（仅保留通信）');
  dBridge.infoData.batteryPct = 80; dBridge.infoData.tempC = 46;
  await until(() => txt(D).indexOf('降级 · 温度过高') >= 0, 4000, '温度 46°C → 显示降级');
  dBridge.infoData.tempC = 30;
  await until(() => txt(D).indexOf('可贡献算力') >= 0, 4000, '电量 80% / 温度 30°C → 可贡献算力');
  click(D.document.querySelector('[data-act="toggle-optin"]'));
  await sleep(200);
  ok(D.__RM.state().optIn === false && txt(D).indexOf('仅通信') >= 0, '关闭算力开关 → opt_in=false 且显示仅通信');
  // 单机演示
  D.__RM.enterDemo();
  await sleep(150);
  ok(D.__RM.net().phase === 'demo' && txt(D).indexOf('单机演示模式') >= 0, '进入单机演示模式');
  tab(D, 'chat');
  await sleep(120);
  setInput(D, D.document.getElementById('chatInput'), '演示消息：有人吗');
  click(D.document.getElementById('sendBtn'));
  await until(() => D.__RM.state().demoMessages.some(m => m.text === '演示消息：有人吗') && D.__RM.state().demoMessages.some(m => m.sender_name === '演练主控' && m.ts > Date.now() - 5000), 3500, '演示模式：消息本地回显 + 演练主控自动回复');
  D.__RM.state().sosCooldownUntil = 0;
  D.__RM.switchTab('sos');
  await sleep(100);
  D.__RM.triggerSos();
  await until(() => D.__RM.state().sosHistory[0] && D.__RM.state().sosHistory[0].status === 'confirmed', 4000, '演示模式：SOS 自动收到演练主控确认');
  ok(D.__RM.state().demoMessages.some(m => m.kind === 'official' && m.ref_msg_id === D.__RM.state().sosHistory[0].id), '演示模式：SOS 收到带 ref_msg_id 的官方确认通知');
  tab(D, 'settings');
  await sleep(120);
  click(D.document.querySelector('[data-act="toggle-demo"]'));
  await sleep(200);
  ok(D.__RM.state().demoMode === false && D.__RM.net().phase !== 'demo', '退出单机演示模式 → 回到真实网络状态（搜索/等待/已加入）', D.__RM.net().phase);
  // 设置页：改名 + 手动主控 IP → 发现 → 主控审批
  tab(D, 'settings');
  await sleep(140);
  setInput(D, D.document.getElementById('nameInput'), '分机-演练D');
  click(D.document.querySelector('#view [data-act="save-name"]'));
  await sleep(180);
  ok(D.__RM.state().nodeName === '分机-演练D', '分机设置页修改节点名称生效');
  setInput(D, D.document.getElementById('ipInput'), '192.168.1.10');
  click(D.document.querySelector('#view [data-act="save-ip"]'));
  await until(() => D.__RM.net().phase === 'waiting' && M.__RM.state().members[D.__RM.state().nodeId] && M.__RM.state().members[D.__RM.state().nodeId].status === 'pending', 3000, '保存手动主控 IP 后分机发现主控并提交申请');
  const nodeD = D.__RM.state().nodeId;
  ok(D.__RM.state().manualIp === '192.168.1.10' && D.__RM.net().masterIp === '192.168.1.10', '手动主控 IP 生效（192.168.1.10）', 'manual=' + D.__RM.state().manualIp + ' masterIp=' + D.__RM.net().masterIp + ' phase=' + D.__RM.net().phase);
  ok(M.__RM.state().members[nodeD].name === '分机-演练D', '主控待审批列表显示分机新名称');
  tab(M, 'home');
  await sleep(180);
  const approveD = M.document.querySelector('#view [data-act="approve"][data-id="' + nodeD + '"]');
  click(approveD);
  await until(() => D.__RM.net().phase === 'joined', 2500, '主控批准手动 IP 发现的分机 D');
  ok(D.__RM.state().roomId === 'hq-001' && D.__RM.state().messages.some(m => m.kind === 'official'), '分机 D 加入后同步房间与历史通知');

  console.log('\n== 12b. 大历史分片同步（避免 UDP 超长包） ==');
  {
    const longText = '（长消息测试）'.repeat(70); // 约 500 个汉字
    const baseCount = M.__RM.state().messages.length;
    for (let i = 0; i < 50; i++) {
      M.__RM.state().messages.push({ id: 'big_' + i, kind: 'text', room_id: 'hq-001', sender_id: 'master', sender_name: '主控', text: longText + i, ts: Date.now() + i, epoch: M.__RM.state().epoch, from_master: true });
    }
    const eBridge = new FakeBridge(bus, { ip: '192.168.1.24', port: 51004, mode: 'member', info: { localIps: ['192.168.1.24'] } });
    bus.add({ ip: '192.168.1.24', port: 51004, bridge: eBridge, enqueue: s => eBridge.inbox.push(s), broadcast: false, loopback: false });
    const sizes = [];
    const origCmd = mBridge.cmd.bind(mBridge);
    mBridge.cmd = (json) => { try { const req = JSON.parse(json); if (req.cmd === 'send' && req.ip === '192.168.1.24') sizes.push(Buffer.byteLength(JSON.stringify(req.data), 'utf8')); } catch (e) {} return origCmd(json); };
    const E = loadPage(memberHtml, eBridge, 'member-e');
    await sleep(250);
    E.__RM.sendDiscover();
    const nodeE = E.__RM.state().nodeId;
    await until(() => M.__RM.state().members[nodeE] && M.__RM.state().members[nodeE].status === 'pending', 3000, '分机 E 提交入群申请');
    M.__RM.approve(nodeE);
    await until(() => E.__RM.net().phase === 'joined', 3000, '主控批准分机 E');
    const bigTotal = M.__RM.state().messages.filter(m => String(m.id).indexOf('big_') === 0).length;
    await until(() => E.__RM.state().messages.length === 50 && E.__RM.state().messages.some(m => m.id === 'big_49') && E.__RM.state().messages.some(m => m.kind === 'system'), 3000, '分机 E 收齐最近 50 条历史（分片 msgs，含 49 条大消息 + 1 条入群系统消息）');
    mBridge.cmd = origCmd;
    const maxSize = Math.max.apply(null, sizes.concat([0]));
    ok(bigTotal === 50 && baseCount >= 1, '主控历史共 ' + (baseCount + 50) + ' 条（含 50 条大消息）');
    ok(maxSize <= 8000, '主控发往分机的单包最大 ' + maxSize + ' 字节（≤ 8000 安全上限）', 'packets=' + sizes.length + ' max=' + maxSize);
    ok(sizes.length >= 3, '大历史经多包分片发送（' + sizes.length + ' 包：join_ack + msgs…）');
    const masterIds = new Set(M.__RM.state().messages.map(m => m.id));
    ok(E.__RM.state().messages.length === 50 && E.__RM.state().messages.every(m => masterIds.has(m.id)) && E.__RM.state().messages.some(m => m.id === 'big_49'), '分机 E 收到窗口内全部 50 条且与主控一致（最新大消息 big_49 在内）');
    ok(E.__RM.net().phase === 'joined', '分片同步不影响分机 E 已加入状态');
    try { E.close(); } catch (e) {}
  }

  console.log('\n== 14. 强制世界频道：打开即入、免审批、不可退出 ==');
  tab(A, 'world');
  await sleep(150);
  ok(A.document.querySelectorAll('#tabbar [data-tab]').length === 5 && !!A.document.querySelector('#tabbar [data-tab="world"]'), '分机底部出现「世界」Tab（共 5 个）');
  ok(M.document.querySelectorAll('#tabbar [data-tab]').length === 6 && !!M.document.querySelector('#tabbar [data-tab="world"]'), '主控底部出现「世界」Tab（共 6 个）');
  ok(A.__RM.net().worldOk === true && A.__RM.state().worldOnline >= 3, '已入群分机自动接入世界频道（worldOk + 在线人数）', 'online=' + A.__RM.state().worldOnline);
  ok(txt(A).indexOf('世界频道') >= 0 && txt(A).indexOf('强制加入') >= 0 && txt(A).indexOf('无需审批') >= 0 && txt(A).indexOf('不可退出') >= 0, '分机世界页展示「世界频道 · 强制加入 · 无需审批 · 不可退出」');
  const pBridge = new FakeBridge(bus, { ip: '192.168.1.26', port: 51006, mode: 'member', info: { localIps: ['192.168.1.26'] } });
  bus.add({ ip: '192.168.1.26', port: 51006, bridge: pBridge, enqueue: s => pBridge.inbox.push(s), broadcast: false, loopback: false });
  const P = loadPage(memberHtml, pBridge, 'member-p');
  await sleep(300);
  P.__RM.sendDiscover();
  const nodeP = P.__RM.state().nodeId;
  await until(() => P.__RM.net().phase === 'waiting' && M.__RM.state().members[nodeP] && M.__RM.state().members[nodeP].status === 'pending' && P.__RM.net().worldOk === true, 3500, '新分机 P 进入演练房间待审批，同时世界频道已自动接入');
  ok(M.__RM.worldOnline().some(w => w.node_id === nodeP), '主控世界频道自动收录待审批分机 P（无需审批）');
  ok(M.__RM.state().members[nodeP].status === 'pending', '演练房间仍按原规则等待主控审批（与世界频道解耦）');
  ok(P.__RM.ui.tab === 'world' && !!P.document.getElementById('worldInput'), '新分机默认落在「世界」页且输入框可用（不因未审批被禁言）');
  const wTextP = '世界频道：我是还没被批准的新人，也能说话';
  setInput(P, P.document.getElementById('worldInput'), wTextP);
  click(P.document.getElementById('worldSendBtn'));
  await until(() => M.__RM.state().worldMessages.some(m => m.text === wTextP && m.sender_id === nodeP) && A.__RM.state().worldMessages.some(m => m.text === wTextP), 3500, '待审批分机 P 的世界频道消息送达主控与其他分机');
  ok(!M.__RM.state().messages.some(m => m.text === wTextP), '世界频道消息不进入演练房间消息流');
  await until(() => P.__RM.state().worldPending.length === 0, 1500, 'P 收到世界频道回显，本地待发清空');
  tab(M, 'world');
  await sleep(150);
  ok(txt(M).indexOf('强制加入') >= 0 && txt(M).indexOf(P.__RM.state().nodeName) >= 0, '主控「世界」页展示强制频道与在线成员 P');
  const wTextM = '主控广播：世界频道对附近所有人强制开放';
  setInput(M, M.document.getElementById('worldInput'), wTextM);
  click(M.document.querySelector('#view [data-act="world-send"]'));
  await until(() => A.__RM.state().worldMessages.some(m => m.text === wTextM) && P.__RM.state().worldMessages.some(m => m.text === wTextM), 3500, '主控世界频道广播送达已入群 A 与待审批 P');
  ok(M.__RM.state().worldMessages.some(m => m.text === wTextM && m.sender_id === 'master'), '主控世界消息以主控身份落地');
  M.__RM.reject(nodeP);
  await until(() => P.__RM.net().phase === 'rejected', 2500, '主控拒绝 P 的演练房间申请');
  await sleep(250);
  ok(P.__RM.net().worldOk === true && P.__RM.state().worldOnline >= 1, '被拒绝后仍强制留在世界频道（worldOk 不受房间审批影响）');
  tab(P, 'world');
  await sleep(120);
  const wTextP2 = '世界频道：被房间拒绝后我还能在世界频道说话';
  setInput(P, P.document.getElementById('worldInput'), wTextP2);
  click(P.document.getElementById('worldSendBtn'));
  await until(() => A.__RM.state().worldMessages.some(m => m.text === wTextP2), 3500, '被拒绝分机继续在世界频道发言成功（不可退出）');

  console.log('\n== 15. 附近小群：每 6 人自动编组 · 小群消息组内隔离 ==');
  ['x1', 'x2', 'x3'].forEach((tag, i) => {
    const bx = new FakeBridge(bus, { ip: '192.168.7.' + (i + 1), port: 53000 + i, mode: 'member', info: { localIps: ['192.168.7.' + (i + 1)] } });
    bus.route(bx, 'room', '192.168.1.10', 47820, { t: 'world_hb', node_id: 'phone-' + tag, name: '附近用户-' + tag.toUpperCase(), ts: Date.now() });
  });
  await sleep(450);
  ok(M.__RM.state().squads.length === 2 && M.__RM.state().squads[0].members.length === 6, '按接入顺序每 6 人自动编组（1组满 6 人，溢出建 2组）', 'squads=' + M.__RM.state().squads.map(q => q.name + ':' + q.members.length).join(','));
  await until(() => A.__RM.state().squad && A.__RM.state().squad.id === M.__RM.state().squads[0].id, 3500, '分机 A 通过 world_ack 收到自己的附近小群编组（1组）');
  ok(P.__RM.state().squad.id === M.__RM.state().squads[0].id, '先接入的 P 与 A 同属 1组（附近的人自然在同一小群）');
  const qBridge = new FakeBridge(bus, { ip: '192.168.1.27', port: 51007, mode: 'member', info: { localIps: ['192.168.1.27'] } });
  bus.add({ ip: '192.168.1.27', port: 51007, bridge: qBridge, enqueue: s => qBridge.inbox.push(s), broadcast: false, loopback: false });
  const Q = loadPage(memberHtml, qBridge, 'member-q');
  await sleep(300);
  Q.__RM.sendDiscover();
  const nodeQ = Q.__RM.state().nodeId;
  await until(() => Q.__RM.net().worldOk && Q.__RM.state().squad && Q.__RM.state().squad.id === M.__RM.state().squads[1].id, 4500, '新分机 Q 自动编入第 2 组（1组已满 6 人，自动开新组）');
  ok(A.__RM.state().squad.id !== Q.__RM.state().squad.id, 'A（1组）与 Q（2组）被编入不同附近小群');
  Q.__RM.switchTab('world');
  await sleep(150);
  click(Q.document.querySelector('#view [data-act="world-seg"][data-id="squad"]'));
  await sleep(150);
  ok(txt(Q).indexOf('我的附近小群') >= 0 && txt(Q).indexOf('2组') >= 0, 'Q 的世界页可切到「我的附近小群 · 2组」');
  const qSquadText = '2组小群：只有2组能收到这条';
  setInput(Q, Q.document.getElementById('worldInput'), qSquadText);
  click(Q.document.getElementById('worldSendBtn'));
  await until(() => Q.__RM.state().squadMessages[Q.__RM.state().squad.id] && Q.__RM.state().squadMessages[Q.__RM.state().squad.id].some(m => m.text === qSquadText) && M.__RM.state().squadMessages[Q.__RM.state().squad.id].some(m => m.text === qSquadText), 3500, 'Q 的附近小群消息送达主控并回显');
  await sleep(450);
  ok(!(A.__RM.state().squadMessages[A.__RM.state().squad.id] || []).some(m => m.text === qSquadText) && !(P.__RM.state().squadMessages[P.__RM.state().squad.id] || []).some(m => m.text === qSquadText), '1组成员 A / P 收不到 2组的小群消息（组内隔离）');
  ok(!A.__RM.state().worldMessages.some(m => m.text === qSquadText), '小群消息不会混入世界频道');
  tab(A, 'world');
  await sleep(150);
  click(A.document.querySelector('#view [data-act="world-seg"][data-id="squad"]'));
  await sleep(150);
  const aSquadText = '1组小群：A组全员报到';
  setInput(A, A.document.getElementById('worldInput'), aSquadText);
  click(A.document.getElementById('worldSendBtn'));
  await until(() => P.__RM.state().squadMessages[A.__RM.state().squad.id] && P.__RM.state().squadMessages[A.__RM.state().squad.id].some(m => m.text === aSquadText), 3500, '同组 P 收到 A 的小群消息');
  await sleep(400);
  ok(!Q.__RM.state().squadMessages[Q.__RM.state().squad.id] || !Q.__RM.state().squadMessages[Q.__RM.state().squad.id].some(m => m.text === aSquadText), '2组成员 Q 收不到 1组的小群消息');
  ok(!Q.__RM.state().worldMessages.some(m => m.text === aSquadText), '1组小群消息不会泄漏到 2组的世界频道视图');
  // 小群之外，世界频道对所有人仍然互通
  tab(Q, 'world');
  await sleep(120);
  click(Q.document.querySelector('#view [data-act="world-seg"][data-id="world"]'));
  await sleep(120);
  const qWorldText = '世界频道：2组的 Q 也能和 1组一起聊';
  setInput(Q, Q.document.getElementById('worldInput'), qWorldText);
  click(Q.document.getElementById('worldSendBtn'));
  await until(() => A.__RM.state().worldMessages.some(m => m.text === qWorldText) && P.__RM.state().worldMessages.some(m => m.text === qWorldText), 3500, 'Q 的世界频道消息同时送达 1组 A / P（跨组互通）');
  tab(M, 'world');
  await sleep(150);
  ok(txt(M).indexOf('1组') >= 0 && txt(M).indexOf('2组') >= 0 && txt(M).indexOf('小群') >= 0, '主控「世界」页显示自动编组的小群切换条（1组 / 2组）');

  // 「仅经中继接入（测试用）」开关：同网段真机也能强制体验中继链路
  tab(Q, 'settings');
  await sleep(200);
  click(Q.document.querySelector('#view [data-act="toggle-relay-only"]'));
  await until(() => Q.__RM.state().relayOnly === true && Q.__RM.net().relayId && Q.__RM.net().hops === 2 && Q.__RM.net().phase === 'waiting' && Q.__RM.net().worldOk === true, 7000, '分机 Q 打开「仅经中继接入（测试用）」后跳过直连，自动挂附近分机中继接入（2 跳）');
  ok(Q.__RM.net().masterIp !== '192.168.1.10' && Q.__RM.net().masterIp !== '', '仅中继模式下主控地址被替换为中继地址', Q.__RM.net().masterIp);
  ok(txt(Q).indexOf('仅经中继接入') >= 0, '分机设置页展示「仅经中继接入（测试用）」开关卡片');
  tab(Q, 'settings');
  await sleep(150);
  click(Q.document.querySelector('#view [data-act="toggle-relay-only"]'));
  await until(() => Q.__RM.state().relayOnly === false && !Q.__RM.net().relayId && Q.__RM.net().phase === 'waiting' && Q.__RM.net().masterIp === '192.168.1.10' && Q.__RM.net().worldOk === true, 6000, '关闭仅中继后 Q 自动恢复直连主控（无需重启）');

  console.log('\n== 16. 多跳中继：直连不到主控的远端分机经附近分机接入（2 跳） ==');
  const rBridge = new FakeBridge(bus, { ip: '10.9.0.7', port: 51100, mode: 'member', info: { localIps: ['10.9.0.7'] } });
  const sBridge = new FakeBridge(bus, { ip: '10.9.0.8', port: 51101, mode: 'member', info: { localIps: ['10.9.0.8'] } });
  bus.add({ ip: '10.9.0.7', port: 51100, bridge: rBridge, enqueue: s => rBridge.inbox.push(s), broadcast: false, loopback: false });
  bus.add({ ip: '10.9.0.8', port: 51101, bridge: sBridge, enqueue: s => sBridge.inbox.push(s), broadcast: false, loopback: false });
  // 拓扑隔离：S 只能听到 R；R 只能听到已入群分机 B（中继）与 S；R、S 都听不到主控，也收不到主控任何广播
  bus.allow = (from, dest, ep) => {
    const pair = (x, y) => (from === x && ep.bridge === y);
    const inChain = (from === rBridge || from === sBridge || ep.bridge === rBridge || ep.bridge === sBridge);
    if (!inChain) return true;
    return pair(rBridge, bBridge) || pair(bBridge, rBridge) || pair(rBridge, sBridge) || pair(sBridge, rBridge);
  };
  const relayB = B.__RM.state().nodeId;
  const R = loadPage(memberHtml, rBridge, 'member-r');
  await sleep(300);
  await until(() => R.__RM.net().relayId === relayB && R.__RM.net().phase === 'waiting' && R.__RM.net().worldOk === true, 8000, '远端分机 R 自动发现中继 B 并经其接入主控（世界频道已通、房间待审批）');
  ok(R.__RM.net().hops === 2 && R.__RM.net().masterIp === '192.168.1.22', 'R 的上行：经中继 B · 2 跳（主控地址被替换为中继地址）', JSON.stringify({ relay: R.__RM.net().relayId, hops: R.__RM.net().hops, ip: R.__RM.net().masterIp }));
  const nodeR = R.__RM.state().nodeId;
  await until(() => M.__RM.state().worldMembers[nodeR] && M.__RM.state().worldMembers[nodeR].hops === 2 && M.__RM.state().worldMembers[nodeR].relay === relayB, 3500, '主控世界频道记录 R 为「经中继 B · 2 跳」');
  ok(M.__RM.state().members[nodeR] && M.__RM.state().members[nodeR].status === 'pending' && M.__RM.state().members[nodeR].ip.indexOf('r:') === 0, '主控演练房间用虚拟中继地址登记 R（仍走正常审批）', M.__RM.state().members[nodeR] && M.__RM.state().members[nodeR].ip);
  tab(R, 'world');
  await sleep(150);
  ok(txt(R).indexOf('经中继') >= 0 && txt(R).indexOf('2 跳') >= 0, 'R 的世界页展示「经中继 · 2 跳」');
  const rWorldText = '远端R：我在2跳外，通过中继B在世界频道发言';
  setInput(R, R.document.getElementById('worldInput'), rWorldText);
  click(R.document.getElementById('worldSendBtn'));
  await until(() => A.__RM.state().worldMessages.some(m => m.text === rWorldText && m.hops === 2), 4000, 'R 的世界频道消息经 B 转发到主控，再广播到 A（带 2 跳标记）');
  ok(M.__RM.state().worldMessages.some(m => m.text === rWorldText && m.relay === relayB && m.hops === 2), '主控记录 R 的世界消息来源中继与跳数');
  await until(() => R.__RM.state().worldPending.length === 0, 2000, 'R 收到经 2 跳回传的世界频道回显');
  ok(R.__RM.state().worldPending.length === 0, 'R 收到经 2 跳回传的世界频道回显');
  M.__RM.approve(nodeR);
  await until(() => R.__RM.net().phase === 'joined', 4000, '主控批准经中继的 R 入群（join_ack 经 r_down 穿越中继）');
  await sleep(250);
  tab(R, 'chat');
  await sleep(150);
  const rRoomText = '中继分机R：经B转发报到，链路正常';
  setInput(R, R.document.getElementById('chatInput'), rRoomText);
  click(R.document.getElementById('sendBtn'));
  await until(() => msgsOf(M).some(m => m.text === rRoomText && m.sender_id === nodeR) && msgsOf(A).some(m => m.text === rRoomText), 4000, 'R 的房间聊天经中继送达主控并广播给其他分机');
  await until(() => R.__RM.state().pendingTexts.length === 0, 2000, 'R 收到经中继回传的送达确认');
  tab(M, 'chat');
  await sleep(150);
  setInput(M, M.document.getElementById('chatInput'), '主控回复R：中继链路正常');
  click(M.document.querySelector('#view [data-act="send"]'));
  await until(() => msgsOf(R).some(m => m.text === '主控回复R：中继链路正常'), 4000, '主控消息经 r_down 穿越中继送达 R');
  R.__RM.state().sosCooldownUntil = 0;
  tab(R, 'sos');
  await sleep(120);
  R.__RM.triggerSos();
  await until(() => M.__RM.state().alerts.some(a => a.node_id === nodeR && a.status === 'open'), 4000, 'R 的 SOS 经中继送达主控并弹出告警');
  await sleep(250);
  click(M.document.querySelector('#mask [data-act="confirm-alert"]'));
  await until(() => R.__RM.state().sosHistory[0] && R.__RM.state().sosHistory[0].status === 'confirmed', 4000, '主控确认经中继 R 的 SOS，官方通知经 r_down 回传');
  tab(B, 'device');
  await sleep(200);
  ok(txt(B).indexOf('作为中继') >= 0 && txt(B).indexOf('正在帮助 1 台设备接入') >= 0, '中继 B 设备页显示「正在帮助 1 台设备接入」');
  tab(M, 'world');
  await sleep(150);
  ok(txt(M).indexOf(R.__RM.state().nodeName) >= 0 && txt(M).indexOf('中继 2 跳') >= 0, '主控「世界」页成员条显示 R 为「中继 2 跳」');

  console.log('\n== 17. 3 跳链式中继：S → R → B → 主控 ==');
  const S = loadPage(memberHtml, sBridge, 'member-s');
  await sleep(300);
  await until(() => S.__RM.net().relayId === nodeR && S.__RM.net().hops === 3 && S.__RM.net().phase === 'waiting' && S.__RM.net().worldOk === true, 9000, 'S 只听到 R，经 R→B→主控 3 跳自动接入（世界频道通、房间待审批）');
  const nodeS = S.__RM.state().nodeId;
  await until(() => M.__RM.state().worldMembers[nodeS] && M.__RM.state().worldMembers[nodeS].hops === 3, 3500, '主控世界频道记录 S 为 3 跳接入');
  ok(M.__RM.state().worldMembers[nodeS].relay === relayB, 'S 的首跳中继记为 B（r_up 由 B 的房间端口送达主控）', M.__RM.state().worldMembers[nodeS].relay);
  await until(() => (R.__RM.state().worldMembers || []).some(m => m.node_id === nodeS && m.hops === 3), 3500, 'R 的世界成员列表也同步到 S（3 跳）');
  ok(R.__RM.downstream()[nodeS] !== undefined, 'R 的中继下游表登记了 S');
  tab(S, 'world');
  await sleep(150);
  ok(txt(S).indexOf('经中继') >= 0 && txt(S).indexOf('3 跳') >= 0, 'S 的世界页展示「经中继 · 3 跳」');
  const sWorldText = '3跳外的S：S→R→B→主控，世界频道收到请回答';
  setInput(S, S.document.getElementById('worldInput'), sWorldText);
  click(S.document.getElementById('worldSendBtn'));
  await until(() => A.__RM.state().worldMessages.some(m => m.text === sWorldText) && P.__RM.state().worldMessages.some(m => m.text === sWorldText), 5000, 'S 的世界消息经 3 跳送达主控并广播到 A / P');
  await until(() => A.__RM.state().worldMessages.some(m => m.text === sWorldText) && S.__RM.state().worldPending.length === 0, 2500, 'S 收到经 3 跳回传的世界频道回显');
  ok(A.__RM.state().worldMessages.find(m => m.text === sWorldText).hops === 3, 'S 的世界消息在接收端标记为 3 跳');
  ok(S.__RM.state().worldPending.length === 0, 'S 收到经 3 跳回传的回显');
  tab(S, 'device');
  await sleep(150);
  ok(txt(S).indexOf('经中继「' + R.__RM.state().nodeName + '」') >= 0 && txt(S).indexOf('3 跳') >= 0 && txt(S).indexOf('10.9.0.7') >= 0, 'S 设备页展示上级中继 R、3 跳链路与中继地址');
  tab(B, 'device');
  await sleep(150);
  ok(txt(B).indexOf('正在帮助 1 台设备接入') >= 0, '链式场景下 B 仍只直连中继 1 台设备（R），说明 S 由 R 转发而非广播直达');

  console.log('\n== 18. 默认深色、多档省电与低电量自动降档 ==');
  // 默认值：不依赖系统外观，直接深色 + 纯黑 OLED + 智能省电
  ok(M.document.documentElement.dataset.theme === 'dark', '主控端默认深色主题（不依赖系统外观）');
  ok(A.document.documentElement.dataset.theme === 'dark', '分机端默认深色主题（不依赖系统外观）');
  ok(M.document.querySelector('meta[name="theme-color"]').getAttribute('content') === '#000000', '深色默认使用 OLED 纯黑主题色 #000000');
  ok(M.__RM.appearance().power.mode === 'smart' && M.__RM.appearance().effectivePower === 'smart' && M.__RM.appearance().profile.poll === 240 && M.__RM.appearance().profile.wifi === 'normal', '主控默认智能省电：收包 240ms + 标准 Wi‑Fi 锁');
  ok(A.__RM.appearance().power.mode === 'smart' && A.__RM.appearance().effectivePower === 'smart' && A.__RM.appearance().profile.sched === 400 && A.__RM.appearance().profile.wifi === 'normal', '分机默认智能省电：调度 400ms + 标准 Wi‑Fi 锁');
  ok(mBridge.cmds.some(c => c.cmd === 'setPowerMode' && c.mode === 'smart'), '原生桥收到 setPowerMode=smart（默认不启用 HIGH_PERF Wi‑Fi 锁）');
  ok(M.document.documentElement.getAttribute('data-motion') === 'off' && M.document.documentElement.getAttribute('data-oled') === 'on', '默认关闭动画与过渡，OLED 纯黑背景生效');

  // 主控设置页：主题 / 省电模式 / 开关真实可交互
  tab(M, 'settings'); await sleep(120);
  const rootM = M.document.documentElement;
  ok(!!M.document.querySelector('[data-act="set-theme"][data-id="dark"].active') && !!M.document.querySelector('[data-act="set-power"][data-id="smart"].active'), '主控设置页渲染主题与省电分段控件（默认深色 / 智能省电）');
  ok(M.document.querySelectorAll('.setting-row .switch').length === 3 && !!M.document.querySelector('[data-act="toggle-auto-low"][aria-checked="true"]') && !!M.document.querySelector('[data-act="toggle-motion"][aria-checked="true"]') && !!M.document.querySelector('[data-act="toggle-oled"][aria-checked="true"]'), '主控设置页渲染 3 个省电开关且默认开启');
  click(M.document.querySelector('[data-act="set-theme"][data-id="light"]')); await sleep(80);
  ok(rootM.dataset.theme === 'light' && M.document.querySelector('meta[name="theme-color"]').getAttribute('content') === '#f2f2f7' && M.localStorage.getItem('rm_theme_v1') === 'light', '主控切换浅色主题同步主题色并写入 localStorage');
  click(M.document.querySelector('[data-act="set-theme"][data-id="system"]')); await sleep(80);
  ok(M.__RM.appearance().theme === 'system' && M.localStorage.getItem('rm_theme_v1') === 'system', '跟随系统外观选项可选中并持久化');
  click(M.document.querySelector('[data-act="set-theme"][data-id="dark"]')); await sleep(80);
  ok(rootM.dataset.theme === 'dark' && M.localStorage.getItem('rm_theme_v1') === 'dark', '切回默认深色主题生效');
  click(M.document.querySelector('[data-act="set-power"][data-id="ultra"]')); await sleep(80);
  ok(M.__RM.appearance().effectivePower === 'ultra' && rootM.dataset.power === 'ultra' && M.__RM.appearance().profile.poll === 600 && M.__RM.appearance().profile.sched === 1000 && M.__RM.appearance().profile.linkTimeout === 12000, '切换深度省电：收包/调度/心跳/超时全部降频');
  ok(mBridge.cmds.some(c => c.cmd === 'setPowerMode' && c.mode === 'ultra') && JSON.parse(M.localStorage.getItem('rm_power_v1')).mode === 'ultra', '深度省电同步原生 setPowerMode=ultra 并持久化');
  click(M.document.querySelector('[data-act="set-power"][data-id="balanced"]')); await sleep(80);
  ok(M.__RM.appearance().effectivePower === 'balanced' && M.__RM.appearance().profile.wifi === 'high' && mBridge.cmds.some(c => c.cmd === 'setPowerMode' && c.mode === 'balanced'), '均衡模式启用高性能 Wi‑Fi 锁（仅显式选择时）');
  click(M.document.querySelector('[data-act="set-power"][data-id="smart"]')); await sleep(80);
  ok(M.__RM.appearance().effectivePower === 'smart' && M.__RM.appearance().profile.poll === 240, '切回智能省电恢复默认轮询节奏');
  click(M.document.querySelector('[data-act="toggle-oled"]')); await sleep(80);
  ok(rootM.dataset.oled === 'off' && M.document.querySelector('meta[name="theme-color"]').getAttribute('content') === '#111113' && JSON.parse(M.localStorage.getItem('rm_power_v1')).oledBlack === false, '关闭 OLED 纯黑 → 深色背景切换为 #111113');
  click(M.document.querySelector('[data-act="toggle-oled"]')); await sleep(80);
  click(M.document.querySelector('[data-act="toggle-motion"]')); await sleep(80);
  ok(rootM.dataset.motion === 'on' && M.__RM.appearance().power.reduceMotion === false, '关闭“关闭动画与过渡”开关 → 恢复动效');
  click(M.document.querySelector('[data-act="toggle-motion"]')); await sleep(80);

  // 分机设置页
  tab(A, 'settings'); await sleep(120);
  ok(!!A.document.querySelector('[data-act="set-theme"][data-id="dark"].active') && !!A.document.querySelector('[data-act="set-power"][data-id="smart"].active') && A.document.querySelectorAll('.setting-row .switch').length === 3, '分机设置页渲染深色省电面板与 3 个省电开关');
  click(A.document.querySelector('[data-act="set-theme"][data-id="light"]')); await sleep(80);
  ok(A.document.documentElement.dataset.theme === 'light' && A.localStorage.getItem('rm_theme_v1') === 'light', '分机可切换浅色主题并持久化');
  click(A.document.querySelector('[data-act="set-theme"][data-id="dark"]')); await sleep(80);

  // 低电量自动深度省电 + 恢复
  const lowBridge = new FakeBridge(bus, { ip: '192.168.1.31', port: 51005, mode: 'member', info: { localIps: ['192.168.1.31'], batteryPct: 15, charging: false, tempC: 30 } });
  bus.add({ ip: '192.168.1.31', port: 51005, bridge: lowBridge, enqueue: s => lowBridge.inbox.push(s), broadcast: false, loopback: false });
  const L = loadPage(memberHtml, lowBridge, 'member-low');
  await sleep(250);
  ok(L.__RM.appearance().power.mode === 'smart' && L.__RM.appearance().effectivePower === 'ultra' && L.document.documentElement.dataset.power === 'ultra' && L.__RM.appearance().profile.poll === 600, '低电量 15% 未充电 → 自动切换深度省电（无需手动）');
  ok(lowBridge.cmds.some(c => c.cmd === 'setPowerMode' && c.mode === 'ultra'), '自动降档同步原生 setPowerMode=ultra');
  tab(L, 'settings'); await sleep(100);
  ok(txt(L).indexOf('低电量 15% → 自动深度省电') >= 0 && !!L.document.querySelector('[data-act="set-power"][data-id="smart"].active'), '设置页显示自动深度省电原因，同时保留用户选择“智能省电”');
  click(L.document.querySelector('[data-act="toggle-auto-low"]')); await sleep(80);
  ok(L.__RM.appearance().effectivePower === 'smart' && L.__RM.appearance().power.autoLowBattery === false && L.document.documentElement.dataset.power === 'smart', '关闭低电量自动降档 → 恢复所选智能省电');
  click(L.document.querySelector('[data-act="toggle-auto-low"]')); await sleep(80);
  ok(L.__RM.appearance().effectivePower === 'ultra', '重新开启自动降档 → 低电量再次触发深度省电');
  lowBridge.infoData.batteryPct = 80; lowBridge.infoData.tempC = 30;
  await until(() => L.__RM.appearance().effectivePower === 'smart', 4500, '电量恢复到 80% → 自动退出深度省电');
  ok(L.__RM.appearance().effectivePower === 'smart' && L.document.documentElement.dataset.power === 'smart', '电量恢复后自动回到用户选择的模式');

  console.log('\n== 13. 返回键钩子与错误检查 ==');
  tab(A, 'device');
  await sleep(100);
  const back1 = A.__nativeBack();
  ok(back1 === true && A.__RM.ui.tab === 'chat', '分机在非聊天页按返回 → 回到聊天页');
  const back2 = A.__nativeBack();
  ok(back2 === false, '分机在聊天页按返回 → 交还系统退出应用');
  for (const [name, win] of [['master', M], ['member-A', A], ['member-B', B], ['member-D', D], ['member-P', P], ['member-Q', Q], ['member-R', R], ['member-S', S], ['member-low', L]]) {
    ok(win.__errors.length === 0, name + ' 运行期无脚本错误', win.__errors.join(' | ').slice(0, 300));
  }

  for (const w of [M, A, B, D, P, Q, R, S, L]) { try { w.close(); } catch (e) {} }

  console.log('\n========================================');
  console.log('测试结果：通过 ' + passed + ' 项，失败 ' + failed + ' 项');
  if (failed) { console.log('失败项：'); failures.forEach(f => console.log('  - ' + f)); process.exit(1); }
  console.log('全部通过 ✅');
  process.exit(0);
}

main().catch(e => { console.error('\n[FATAL]', e); process.exit(2); });