# ADR-020 数据端点验收（待执行）

控制与数据使用同一设备身份、不同 UDP socket 和 ALPN。`candidates/1` 只返回本机数据 socket 的有限 IP 候选集，不解析 RPC。`data/2` 使用 `presets::Minimal`、`RelayMode::Disabled`，不提供动态开启 relay 的端点句柄。所有 fabric RPC（包括 Ping、能力、pack、租约移交、远程任务及响应）都走数据端点。已有 IP 候选、控制端点的 QAD 结果和在线租约均不能授权数据流。

**本地验收开关**：以下涉及数据传输的 Cargo 命令均加 `--features quetzalcoatl-fabric/direct-objects`，运行进程前 `export QUETZALCOATL_DIRECT_OBJECTS=local-acceptance`。两者缺一，数据端点不注册 `scoped-pack/2`，pack 操作拒绝且不回退到内联。`fabric.direct_objects_enabled` 只说明是否允许尝试，不表示连接或同步成功。

启用时 RPC 列出分块引用 `{hash,bytes,epoch,header,end}`。一个密封包从独立元数据块开始，随后每块最多 1 MiB 原始密文。Bao GET 只向当前 RPC 的 TLS 对端和已选中的数据 socket 拨号，只允许读取当前纪元、指定收件设备的临时授权，拒绝 Push/GetMany/Observe/集合。每块独立验 Bao 和键控前缀，末块到齐再核原 v2 密文 pack_id，随后由脊柱验 AEAD、链和事件签名。旧对象协议不兼容，不回退。解压后单包仍限 16 MiB，不支持 1 GiB 单包。

Registry 双方按各自已落库的设备链头拉取下一页，每页只读取同一作者下一组序号相交的包，跨分舱不拆开验链。单次对账每个对端最多取八页；超出后续轮继续。空页且对端已看到本机链头才记双向成功。64 MiB / 256 引用限制的是一页及在途授权，**不是历史总量**。不可拆的重叠组超过 63 MiB 密文或引用上限仍会等待；失败不会跳过该组。接收端逐块追加到原密文缓冲，仍需容纳单页数据，未实现任意大小单包的磁盘流式验证。

在统一验收环境执行：

1. `cargo test -p quetzalcoatl-fabric --test peer_only_sync`：两份隔离的本地脊柱，显式 IP，同步后接收端须能解密合成标记。
2. `cargo test -p quetzalcoatl-fabric --test real_iroh_go_hub_interop available_bootstrap_relay_cannot_carry_data_rpc`：本地临时 Go Hub、真实 relay、获授权的对端关闭全部 IP transport。四种 RPC 均须拒绝；控制握手计数须为四，relay 上协商数据 ALPN 次数须为零。反向通过 relay 也不能与节点协商数据 ALPN。
3. `cargo test -p quetzalcoatl-daemon --test fabric_integration`：只有一个设备时，租约可以成功，但 `qz status --json` 应返回 `fabric.data_sync=waiting_direct`、`last_direct_sync_ms=null`。已有成功记录时，后续等待保留旧时间。
4. 分别在独立 NAT 后运行设备。记录控制和数据 socket 各自的选路；控制端口的 QAD 映射不能充当数据端口。阻断设备间 UDP、保留 bootstrap，再恢复直连；核对两端数据、等待状态、旧时间戳、relay 计数以及无云 pack 请求。不得以同机测试代替此项。

软件双 NAT 验收入口：在仓库根执行 `bash crates/quetzalcoatl-fabric/tests/direct_only_netns.sh`。需要 Linux 非特权 user/net/mount/PID namespace、iproute2、nftables、conntrack、Rust、Go 和已缓存的 Go Hub 依赖。脚本在新 namespace 中建立两条独立 SNAT 路径，固定外部端口作为本轮模拟候选；每轮清空隔离 NAT 的连接表，产生临时身份，两边按同一时刻发起真实 Pack RPC。输出 20 轮成功数和各侧往返时延，另有全阻断轮与仅允许 relay 的独立 Go fixture。脚本不修改宿主路由，不请求生产协调接口。固定端口候选不代表公网映射能被发现；真实设备移动、候选签名与跨运营商 NAT 仍须另验。

本分支不迁移、删除或排空 Hub。新心跳不执行云端 pack、MLS 群数据、sealed keys 或恢复包交换；未实现直连替代的交换留待后续。历史 Hub 客户端、显式历史流程与测试不构成新路径的回退。混合版本不能协商数据 ALPN。生产启用、旧服务排空及退役均需单独验收和授权。

**完整 iroh-gossip 继续禁用**：0.103.0 的 `net::Builder::spawn` 接受指定端点，但 `proto/plumtree.rs::on_gossip` 对 Swarm 消息校验内容散列后就缓存并转发，没有应用侧的转发前签名检查。`broadcast_neighbors` 无法约束对端。`notice-contract` 不编译网络 actor，也不注册 gossip ALPN。

**单跳唤醒**：registry 在已连接的独立 DirectIp 数据端点发送 72 字节通知（8 字节本设备链头、64 字节签名；签名域绑定 agent、当前纪元密钥和发送设备）。只接受当前名册成员的固定长度、已结束帧；按发送设备与纪元去重，不转发、不触发租约。新链头唤醒本地分页对账；丢包或断线后仍轮询。它不提供 gossip 的多跳传播或集群送达保证。

## Registry 集成交接（本地，未验收）

`registry` 保留独立的名册/租约线程。直连节点只在本地验收双开关均开启且 registry 客户端已配置时创建；它不读取历史 Hub 会话，不注册 Hub 群同步、租约移交或后台上传。`legacy-hub` 仍需单独显式选择。即使已有 witness 或 R2 发行物可下载，也不能据此写入用户 payload。

数据授权取本机设备环与最近一次通过签名链、根 pin 和检查点验证的名册交集；两侧纪元、设备 ID、签名公钥、X-Wing 公钥摘要都须匹配。只读名册视图自读取开始最多有效 20 秒；名册验证错误即撤掉授权。租约竞争失败不妨碍已验成员直连。`qz status --json` 的 `fabric.data_sync` 只有在完成对象交换且仍有已授权 DirectIp 路径时才可显示 `synced`；等待时保留上一次实际成功时间。

**候选协调（第三个显式开关）**：在上述 registry 和 direct-objects 条件之外设置 `QUETZALCOATL_REGISTRY_DISCOVERY=local-acceptance`，才会向 registry 登记数据 UDP socket 的最多八个 IP 候选。默认不登记地址。daemon 监听该 socket 地址变化，并周期调用 `heartbeat`；未确认的名册、过期检查点或失败的回执不能启动新一轮协调。`rendezvous` 只对本机和名册共同授权、尚未直连的设备调用；签名候选只用于本轮拨号，不写入持久地址簿。双方按 `punch_at` 发起 TLS 握手，轮次 nonce 仅用于去重。路径未证实则停在 `waiting_direct`，按设备退避；地址或名册变化取消旧轮次。数据 actor 不使用未连接的候选。控制 socket 的 QAD 地址、relay 可达性、租约及候选回执都不能作为数据 socket 的公网映射证明。

尚无两个独立 NAT 的真实地址发现及跨运营商连通证据。数据 socket 只报告自身已知地址；当双方只有不可路由的私网候选时，不保证打洞成功。

统一验收还须用两台持独立本机 pin 的已配对设备，分别验证有租约和无租约成员同步、缺开关、名册回滚/吊销、断 UDP 后保留旧成功时间；同时观察 registry 元数据请求，并用已留存的旧 Hub 会话作为反例，确认旧 Hub 收到零租约和零 payload 请求。生产凭据、跨网实机、旧服务退役与部署均不在此次本地提交内。

**发布分层**：官网、安装器与仅发行 R2 路由可独立按既有签名和发布流程验收，不必开放账号或设备 API。发现、打洞、唤醒及对象同步均限受控启用；完整 gossip 保持禁用。生产开启前须验证 DO/D1、真实授权与删除、双 NAT 和仅 relay 的反例、陈旧纪元/伪签/重放不能触发对账、超过 64 MiB 的多页历史在断线重连后双端链头与 pack_id 一致，并验证在途块吊销与内存上界。极端重叠组、无新版对端或不满足授权条件时不得改走 Hub、R2、relay、内联包或 gossip。
