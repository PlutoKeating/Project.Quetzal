# Quetzalcoatl 的 dsh 适配包

`quetzalcoatl-dsh-bundle` 是标准 dsh bundle，把 DeepSeek Harness 接到本机的 Quetzalcoatl 守护进程。
对话与推理仍在 dsh 里；适配包负责带入核心与往事、注册工具，并把回合信号交给守护进程。

## 安装

```sh
dsh plugin --profile web add quetzalcoatl-dsh-bundle
```

桌面版把 `web` 换成 `desktop`。也可以安装 GitHub Release 里同版本的 `.tgz`。

只装适配包时，首次启动会在后台下载同版本的完整运行时，验签并解包，然后登记并启动守护进程。
失败只写 `install/bootstrap.json` 的状态，dsh 照常工作。Windows 与 Linux 使用同一套流程。

安装期没有 `install`、`postinstall` 或 `prepare` 脚本，不需要批准构建脚本。

## 它做什么

- `agent/created`：取回核心，注册为会话上下文。
- `agent/pre-step`：提交前取回相关往事，并识别用户亲口说的记住、纠正、别再提、抹除。
- `tools/pre-execute`：拒绝在 shell 或 `terminal_send` 里调用宿主专用入口。
- `agent/turn-stopping`：登记这一轮的相处记录。
- 直接注册九个 dsh 工具，通过一次性 stdio JSON-RPC 调用 `qz mcp`。

工具通道不依赖 `mcpManager`，也不使用带额外版本限制的 `dsh-mcp-client`。
因此本机 dsh 0.2.1 与后续 0.2.x 都能激活适配层。`engines.dsh` 为 `>=0.2.0 <0.3.0`，
`engines.node` 为 `>=24.9.0`。

子代理（`session.header.origin === "subagent"` 或有委派深度）与受管运行不挂适配层。
钩子失败、超时或答复畸形都按没有结果处理，不阻塞宿主。

## `qz` 从哪来

按顺序查找：显式 `QUETZALCOATL_QZ`、安装回执里的 `qz_bin`、平台子包、PATH。
回执在 `<QUETZALCOATL_HOME>/install/receipt.json`；家目录默认是 `~/.quetzalcoatl`，
Windows 上是 `%LOCALAPPDATA%\Quetzalcoatl`。

## 卸载

`dsh plugin remove` 只移除适配层，不停止守护进程，不删除海。卸载 Quetzalcoatl 本体走安装器的卸载流程。

## 本地开发

```sh
npm install
npm run build
npm test
npm pack --dry-run
```

类型来源：`src/dsh-types.ts` 按 dsh 0.2.2-rc.5 的公开声明手写，并在 0.2.1 上做了真实启动验证。
工具定义使用 dsh 自带的 `@deepseek-ai/dsh-tools`。许可证：Apache-2.0。
