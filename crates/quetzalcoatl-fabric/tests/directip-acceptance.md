# ADR-020 数据端点验收（待执行）

控制与数据使用同一设备身份、不同 UDP socket 和 ALPN。`candidates/1` 只返回本机数据 socket 的有限 IP 候选集，不解析 RPC。`data/2` 使用 `presets::Minimal`、`RelayMode::Disabled`，不提供动态开启 relay 的端点句柄。所有 fabric RPC（包括 Ping、能力、pack、租约移交、远程任务及响应）都走数据端点。已有 IP 候选、控制端点的 QAD 结果和在线租约均不能授权数据流。

**本地验收开关**：以下涉及数据传输的 Cargo 命令均加 `--features quetzalcoatl-fabric/direct-objects`，运行进程前 `export QUETZALCOATL_DIRECT_OBJECTS=local-acceptance`。两者缺一，数据端点不注册 `scoped-pack/1`，pack 操作拒绝且不回退到内联。`fabric.direct_objects_enabled` 只说明是否允许尝试，不表示连接或同步成功。

启用时 RPC 只列 `{hash,bytes,epoch}` pack 引用；只向该 RPC 的 TLS 对端和已选中的数据 socket 拨号。Bao GET 只允许读取当前纪元、指定收件设备的临时授权，拒绝 Push/GetMany/Observe/集合。对象内容为键控域前缀和原始 v2 密封包的紧凑编码；接收方校验 Bao、域前缀、v2 密文 pack_id，随后脊柱照常验 AEAD 和事件签名。存量 pack_id 没有改名。当前内存批次限 64 MiB、256 个引用；脊柱仍限制单包解压后 16 MiB，**不支持或宣称 1 GiB 单包**。达到限额时失败，不写成功时间。大历史的分页仍待实现。

在统一验收环境执行：

1. `cargo test -p quetzalcoatl-fabric --test peer_only_sync`：两份隔离的本地脊柱，显式 IP，同步后接收端须能解密合成标记。
2. `cargo test -p quetzalcoatl-fabric --test real_iroh_go_hub_interop available_bootstrap_relay_cannot_carry_data_rpc`：本地临时 Go Hub、真实 relay、获授权的对端关闭全部 IP transport。四种 RPC 均须拒绝；控制握手计数须为四，relay 上协商数据 ALPN 次数须为零。反向通过 relay 也不能与节点协商数据 ALPN。
3. `cargo test -p quetzalcoatl-daemon --test fabric_integration`：只有一个设备时，租约可以成功，但 `qz status --json` 应返回 `fabric.data_sync=waiting_direct`、`last_direct_sync_ms=null`。已有成功记录时，后续等待保留旧时间。
4. 分别在独立 NAT 后运行设备。记录控制和数据 socket 各自的选路；控制端口的 QAD 映射不能充当数据端口。阻断设备间 UDP、保留 bootstrap，再恢复直连；核对两端数据、等待状态、旧时间戳、relay 计数以及无云 pack 请求。不得以同机测试代替此项。

软件双 NAT 验收入口：在仓库根执行 `bash crates/quetzalcoatl-fabric/tests/direct_only_netns.sh`。需要 Linux 非特权 user/net/mount/PID namespace、iproute2、nftables、conntrack、Rust、Go 和已缓存的 Go Hub 依赖。脚本在新 namespace 中建立两条独立 SNAT 路径，固定外部端口作为本轮模拟候选；每轮清空隔离 NAT 的连接表，产生临时身份，两边按同一时刻发起真实 Pack RPC。输出 20 轮成功数和各侧往返时延，另有全阻断轮与仅允许 relay 的独立 Go fixture。脚本不修改宿主路由，不请求生产协调接口。固定端口候选不代表公网映射能被发现；真实设备移动、候选签名与跨运营商 NAT 仍须另验。

本分支不迁移、删除或排空 Hub。新心跳不执行云端 pack、MLS 群数据、sealed keys 或恢复包交换；未实现直连替代的交换留待后续。历史 Hub 客户端、显式历史流程与测试不构成新路径的回退。混合版本不能协商数据 ALPN。生产启用、旧服务排空及退役均需单独验收和授权。

**Gossip NO-GO**：`--features notice-contract` 仅编译按纪元密钥派生的 iroh-gossip topic 和 72 字节通知（8 字节链头序号、64 字节设备签名），不打开 `net`，也不注册 gossip ALPN。`iroh-gossip 0.103.0/src/proto/plumtree.rs::on_gossip` 的 Swarm 路径在应用验签前缓存并转发。即使本机只调用 `broadcast_neighbors`，已配对但发出畸形消息的对端仍可使用 Swarm 帧。不能用订阅者过滤冒充转发门禁。需要可在转发前验证签名/固定长度/纪元的接口，或经独立验收的隔离实现，才能连接 daemon 的唤醒逻辑。暂时保留原轮询，不宣称已实现通知驱动。

## Registry 集成交接（本地，未验收）

`registry` 保留独立的名册/租约线程。直连节点只在本地验收双开关均开启且 registry 客户端已配置时创建；它不读取历史 Hub 会话，不注册 Hub 群同步、租约移交或后台上传。`legacy-hub` 仍需单独显式选择。即使已有 witness 或 R2 发行物可下载，也不能据此写入用户 payload。

数据授权取本机设备环与最近一次通过签名链、根 pin 和检查点验证的名册交集；两侧纪元、设备 ID、签名公钥、X-Wing 公钥摘要都须匹配。只读名册视图自读取开始最多有效 20 秒；名册验证错误即撤掉授权。租约竞争失败不妨碍已验成员直连。`qz status --json` 的 `fabric.data_sync` 只有在完成对象交换且仍有已授权 DirectIp 路径时才可显示 `synced`；等待时保留上一次实际成功时间。

候选协调尚未接入。当前使用数据端点的 mDNS 发现；后续协调器只可将验签、有时限且绑定接收者的数据 socket 地址交给 `FabricNode::register_peer_addr`，不能增补成员，不能承载对象、密钥、任务或群消息。两个独立 NAT 的真实候选发现及跨运营商连通性均无运行证据。

统一验收还须用两台持独立本机 pin 的已配对设备，分别验证有租约和无租约成员同步、缺开关、名册回滚/吊销、断 UDP 后保留旧成功时间；同时观察 registry 元数据请求，并用已留存的旧 Hub 会话作为反例，确认旧 Hub 收到零租约和零 payload 请求。生产凭据、跨网实机、旧服务退役与部署均不在此次本地提交内。
