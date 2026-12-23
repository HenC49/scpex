# scpex

scp 的图形化替代：双栏文件管理器，一侧本地、一侧远程，勾选后一键上传或下载，不用再敲 scp 命令和路径。

- Tauri 2 + React + TypeScript。目录浏览和传输都直接调用系统的 `ssh` / `scp`。
- 认证完全交给系统 ssh：自动沿用 `~/.ssh/config`、ssh-agent 和 known_hosts，应用不保存任何密钥。
- 连接列表（名称、主机、端口、用户名）保存在应用配置目录下的 `connections.json`。

## 开发与打包

```sh
pnpm install
pnpm tauri dev      # 开发模式
pnpm tauri build    # 打包，产物在 src-tauri/target/release/bundle/
```

## 使用

1. 点「管理连接」添加主机。主机一栏也可以填 `~/.ssh/config` 里的别名，别名对应的端口和 IdentityFile 会自动生效。
2. 选中连接，点「连接」。
3. 两侧各自浏览：双击进入目录，路径栏输入后回车跳转，`⌫` 回上级目录。勾选文件或目录后点「上传到远程」或「下载到本地」；双击文件会直接传到另一侧的当前目录。目标位置有同名项时会先确认。

## 限制

- 只支持密钥登录（ssh 以 BatchMode 运行，不会弹密码框）。需要密码或验证码的主机，以及首次连接的主机指纹确认，请先在终端执行一次 `ssh user@host`。
- 只在 macOS 上验证过。代码按 Unix 写，Linux 理论可用，Windows 不支持。

## 测试

```sh
cargo test --manifest-path src-tauri/Cargo.toml                 # 单元测试
scripts/e2e-sshd.sh start                                       # 启动仅监听 127.0.0.1:2233 的临时 sshd
cargo test --manifest-path src-tauri/Cargo.toml -- --ignored    # 端到端：真实 ssh/scp 上传、下载、进度、失败路径
scripts/e2e-sshd.sh stop
```

端到端测试默认跳过，只有临时 sshd 在运行时才能通过。它使用临时生成的密钥和配置，不会读写你的 `~/.ssh`。

## 许可

本项目采用 [MIT + NO CLAUDE License (MITNC-1.0)](LICENSE)：对所有人按 MIT 条款授予使用、修改、分发和销售的权利，唯独排除 Anthropic, PBC 及其关联方（含 Claude 等模型、产品、爬虫以及训练和评测流程），对它们不授予任何权利，并声明保留文本与数据挖掘权利。条款全文见 [LICENSE](LICENSE)。
