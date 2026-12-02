# ADR-020 数据端点验收（待执行）

控制与数据使用同一设备身份、不同 UDP socket 和 ALPN。`candidates/1` 只返回本机数据 socket 的有限 IP 候选集，不解析 RPC。`data/1` 使用 `presets::Minimal`、`RelayMode::Disabled`，不提供动态开启 relay 的端点句柄。所有 fabric RPC（包括 Ping、能力、pack、租约移交、远程任务及响应）都走数据端点。已有 IP 候选、控制端点的 QAD 结果和在线租约均不能授权数据流。

在统一验收环境执行：

1. `cargo test -p quetzalcoatl-fabric --test peer_only_sync`：两份隔离的本地脊柱，显式 IP，同步后接收端须能解密合成标记。
2. `cargo test -p quetzalcoatl-fabric --test real_iroh_go_hub_interop available_bootstrap_relay_cannot_carry_data_rpc`：本地临时 Go Hub、真实 relay、获授权的对端关闭全部 IP transport。四种 RPC 均须拒绝；控制握手计数须为四，relay 上协商数据 ALPN 次数须为零。反向通过 relay 也不能与节点协商数据 ALPN。
3. `cargo test -p quetzalcoatl-daemon --test fabric_integration`：只有一个设备时，租约可以成功，但 `qz status --json` 应返回 `fabric.data_sync=waiting_direct`、`last_direct_sync_ms=null`。已有成功记录时，后续等待保留旧时间。
4. 分别在独立 NAT 后运行设备。记录控制和数据 socket 各自的选路；控制端口的 QAD 映射不能充当数据端口。阻断设备间 UDP、保留 bootstrap，再恢复直连；核对两端数据、等待状态、旧时间戳、relay 计数以及无云 pack 请求。不得以同机测试代替此项。

本分支不迁移、删除或排空 Hub。新心跳不执行云端 pack、MLS 群数据、sealed keys 或恢复包交换；未实现直连替代的交换留待后续。历史 Hub 客户端、显式历史流程与测试不构成新路径的回退。混合版本不能协商数据 ALPN。生产启用、旧服务排空及退役均需单独验收和授权。
