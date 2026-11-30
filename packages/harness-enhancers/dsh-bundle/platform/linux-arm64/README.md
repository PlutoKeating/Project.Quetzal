# @quetzalcoatl/dsh-bundle-linux-arm64

`@quetzalcoatl/dsh-bundle` 在 Linux arm64 上按需解析的平台子包。

正常安装时这里只有清单；发布流水线把同一版本的 `qz`（以及它携带的安装核心）
放进包根，作为 `files` 里的 `qz` 一起打包。载荷由发布产线生成，不从仓库提交。

不要脱离主包单独安装。
