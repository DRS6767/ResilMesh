# ResilMesh 线协议参考 Schema

本目录是与 `crates/resilmesh-proto` 手写线编码**字段一一对应**的 Proto3 参考定义，用于审阅、跨语言客户端生成与后续 `prost` / `tonic` / `protoc` 接入。

| 文件 | 对应模块 | 说明 |
| --- | --- | --- |
| `resilmesh/v1/common.proto` | `resilmesh-core::error`、`resilmesh-core::constants`、`resilmesh-proto` | 统一错误码枚举、五级优先级、通道、帧标志、24B 帧头、NodeStatus、消息类型常量 |
| `resilmesh/v1/transport.proto` | `resilmesh-proto::messages`、`resilmesh-crypto::pake` | Hello/Join 握手、RPC 闸门通知、反熵同步摘要 / 请求 / 响应、ChatPayload、ChatEnvelope、ChatAck |
| `resilmesh/v1/inference.proto` | `resilmesh-planner`、`resilmesh-proto::messages` | 分片计划、装片、推理请求、token 流、完成 / 错误、RPC 帧与信用 |
| `resilmesh/v1/gateway.proto` | `resilmesh-gateway` | OpenAI 兼容 HTTP/JSON 数据形状（非 gRPC）、错误体、审计记录 |

说明：

- Rust 实现的帧格式为自定义二进制头 + Protobuf 风格消息体（varint / length-delimited），不依赖 `protoc` 生成，故本目录文件**不参与编译**；修改线协议时请同步修改 `crates/resilmesh-proto/src/messages.rs` 与本目录。
- 帧头为定长大端序（见 `common.proto` 中 `FrameHeader` 注释），与 `.proto` 的 varint 编码不同，属于帧层而非消息层。
- 文件类型常量（`MessageType`）在 wire 上以 `uint32 msg_type` 传递。
