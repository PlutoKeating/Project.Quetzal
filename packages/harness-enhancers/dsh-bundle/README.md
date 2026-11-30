# Quetzalcoatl 的 dsh 适配包

这是 Quetzalcoatl 接进 DeepSeek Harness（dsh）的标准 bundle。它只做宿主适配：把 dsh 的会话事件交给
Quetzalcoatl 的钩子命令，把查往事、记住、纠正等工具经 MCP 注册。对话与推理循环仍在 dsh 里。

## 两条安装路径

1. **dsh 内安装**：`dsh plugin --profile web add @quetzalcoatl/dsh-bundle`。首次启动时，适配包在后台
   拉取与它同版本的完整运行时（守护进程、沙箱包装器、Web 治理面），验签后落盘。dsh 不等待下载；
   未完成时状态显示“未安装运行时”，不影响 dsh 正常使用。
2. **安装器安装**：Windows 双击 `Setup.exe`，Linux 运行官方 `install.sh`。安装器装完整运行时并登记
   守护进程自启，最后用 `dsh plugin add` 把本包挂进 profile。两种入口产生相同的磁盘布局。

## 它做什么

- `agent/pre-step`：第一次见到会话时取核心，之后每次提交取相关往事，作为 dsh 的持久上下文。
- `tools/pre-execute`：拒绝在 shell 或 `terminal_send` 里调用宿主专用子命令；其余工具调用交给
  Quetzalcoatl 的钩子判断。守护进程不在时一律放行。
- `agent/turn-stopping`：把这一轮登记成相处记录。
- 子代理（`session.header.origin === "subagent"` 或有委派深度）不注入、不写回。
- 受管运行（`QUETZALCOATL_MANAGED_RUN`）不挂任何钩子。

## 类型来源

`src/dsh-types.ts` 是最小类型子集，按 dsh `0.2.2-rc.5` 的公开 `.d.ts` 对齐。`engines.dsh` 限制在
`>=0.2.0 <0.3.0`；dsh 升级到 0.3 后需要重新核对。

## 开发

```bash
npm install
npm run build
npm test
npm pack --dry-run
```

包内没有 `install`、`postinstall` 或 `prepare` 脚本；原生载荷放在平台子包
`@quetzalcoatl/dsh-bundle-<os>-<arch>` 里，安装时不需要执行任何代码。
