# `quetzalcoatl-semantic`

语义检索与按需零遥测端侧模型实验，不是 2.0.0 GA 的已交付用户能力。

- `hybrid_search`：嵌入版本、混合索引与 `reembed()` 队列。
- `ort_loader`：签名模型包、原子安装、验签缓存与 ORT 遥测双杀。

当前产品召回仍以词法/全文检索为主；本 crate 仅在 workspace 中独立编译和测试。
冻结的 AEC/VAD、双工语音、ONNX VAD 资产与 daemon `voice_frame` 入口已移除。

```bash
cargo test -p quetzalcoatl-semantic
```
