<p align="center"><img src="assets/icon.svg" width="96" height="96" alt="GitGT logo"></p>
<h1 align="center">GitGT</h1>
<p align="center"><strong>让每个仓库，优雅地各就其位！</strong><br>GitGT · Git Turbo 在一个窗口中管理 Git 的一切</p>
<p align="center"><strong>简体中文</strong> · <a href="README.en.md">English</a></p>
<p align="center"><a href="https://github.com/biugle/gitgt/releases/latest">下载</a> · <a href="https://github.com/biugle/gitgt/releases/latest/download/CHANGELOG.zh.md">更新日志</a> · <a href="https://github.com/biugle/gitgt/issues">问题反馈</a></p>

GitGT 是适用于 macOS 和 Windows 的轻量 Git 图形客户端。在清晰的工作区里管理仓库、分支、提交、差异与工作树，完成日常 Git 操作。

## 为什么选择 GitGT

- **轻量架构**：使用系统 WebView 与已安装的 Git；Git 页面按需加载，布局更新按帧合并，长列表虚拟滚动，非活动项目回收历史、差异和图片。图片直接对比，省去额外的文本差异读取。读取可取消且有界，Git 写操作保留校验和锁保护。
- **多仓库与多窗口**：双层分组和项目标签支持拖动、固定和排序；在一个窗口切换项目，也能独立打开项目或整组仓库。macOS 可选菜单栏图标，十款单色图标可随时更换，直接打开项目、终端和文件夹。
- **清晰的 Git 工作流**：暂存、提交、Fetch、Pull、Push、分支、标签、储藏、合并、变基、挑拣、回退、子模块和子树。本地分支改名后，可在 Push 弹窗直接选择新名称，或关闭再开启 Track 来推送并跟踪同名远端分支。普通新建提交默认运行项目 hooks，改写或整合已提交历史时单次绕过；确认阻断型 hook 失败后提供对应操作的一次性恢复。
- **历史与差异**：提交图保留 Git 日期顺序和真实父提交关系，以稳定车道绘制对齐的直线组，净空充分且均匀的过渡采用短曲线。支持三种密度、可锁定的筛选条件、分支定位、作者与提交者溯源和跟随重命名的文件历史。选中历史行后按 ⌘C（macOS）或 Ctrl+C（Windows）复制提交信息。文件与同名目录互换时，树视图保留两边的变更。统一差异及并排差异支持 Hunk 与块内选行暂存，Blame 高亮本次改动。支持文本、图片与 SVG 对比。文本冲突预览显示当前文件剩余的冲突块数，可跳到上一处或下一处，逐块处理或一次处理剩余冲突。
- **文件类型图标**：常见代码、配置、文档、图片与归档类型各有对应图标，未知类型有清晰兜底；变动状态独立展示。
- **并行工作树**：建议分支名称和目录，关闭标签保留工作树，随时重新打开；另有 Git-flow、可选 Git LFS 和 macOS 快速查看。
- **本地 AI Agent**：可在设置中开启，连接本机 Codex、Claude Code、OpenCode、Gemini CLI、GitHub Copilot、Cursor Agent，使用已有账户或自定义模型供应商。各工作树独立对话，可在不同窗口并行使用。同一路径共享历史，每个工作树一次运行一个任务，应用最多并行三个任务。提问优先于自动生成提交说明，对话结束后恢复草稿检查。AI 功能包括提交说明建议、变更总结与风险检查、冲突协助、分支对比、错误分析和 Actions 脚本草稿。
- **精美界面与体验**：紧凑对齐、圆角控件、流畅分支定位和项目切换，兼容两种系统与浅深色主题。
- **随心外观与语言**：浅色、深色与 21 套本地配色，独立界面和差异字体；通用界面与 Git 操作区可分别选择语言。
- **一键配置迁移**：导出、导入软件偏好，可包含安全的通用 Git 配置；包含 Git 姓名和邮箱、常用文本、分组结构与同系统脚本；项目路径、SSH、凭据和签名密钥不随配置迁移。
- **自动更新**：默认在启动时检查并自动下载验签；安装前仍由你确认，可在设置中关闭自动下载。

## 看看界面

### 浅色

![GitGT 浅色提交历史](site/public/screenshots/history-light.webp)

### 提交说明建议

![GitGT 自动生成提交说明，按 Tab 或双击接受](site/public/screenshots/commit-light.webp)

### 深色

![GitGT 深色 AI Agent 提交前风险检查](site/public/screenshots/ai-dark.webp)

截图来自虚构的演示仓库，AI 回复由本地模拟 Agent 提供。

在「设置 → AI 功能 → 任务模型配置」为提交说明选择轻量模型，为风险检查选择高能力模型。十类任务默认继承全局配置。单独开启「AI 操作助手」后，在对话标题栏切换模式，输入「全部暂存，检查提交风险，再生成提交说明」。每次写入都需确认，风险高或目标变化时停止。提交和推送由你在原有界面完成。

## 开始使用

从 Releases 下载 macOS Universal DMG、Windows x64 EXE。**需要另外安装 Git**；GitGT 使用系统 Git，已经安装可用的 Git 时无需重复安装。Git LFS 仅在需要时自行安装与开启。

打开现有仓库、克隆仓库或新建仓库，然后在欢迎页和分组标签中管理项目。Git 凭据与 SSH 解锁由系统 Git、凭据管理器和代理管理。

连接测试只验证所选模型。自定义供应商的模型目录来自该供应商。部分暂存时，AI 提交说明以暂存差异为准。重试沿用原任务的配置来源，排队消息各自携带附件。

AI 功能默认关闭。开启后自动检测本地 Agent，选择已安装的 Agent、模型和推理强度后可点击「测试」检查连接，再从 Git 工作区底部打开项目对话。小美（[Powered by AoraBot](https://github.com/sam70361/aora-bot)）默认开启，可在 AI 功能下方单独关闭。即使关闭 AI，小美也会反馈 Git 操作和软件更新进度。当前项目的 AI 任务运行时，小美持续显示思考气泡，直到任务结束。前台空闲时每 40 秒随机问候并做一个动作。AI 可用时，单击小美打开或收起对话。无论 AI 是否开启，双击小美都会换表情，在项目工作区还会先刷新再 Fetch。引用回复可在输入框上方展开或移除，生成期间可将引用和附件一起排队发送。自动提交说明可按 Tab 或双击接受。AI 总结解释变更目的和影响，AI 检查结合操作记录核对选中范围的问题和遗漏。分支对比聚焦两端的已提交差异，内容相同时直接给出本地结论。提交前风险检查按暂存改动的实际影响决定复核深度。纯格式等无行为变化的改动只给出简短结论和等级，实质风险需说明触发条件和影响。AI 处理冲突时直接合并独立改动，重点复核相互影响的部分。只分析摘要、材料被截断或脱敏时，建议须由你确认。上下文默认保留 3 天，可在设置中调整。会话复用未变化的项目上下文，支持查看 Token 用量、压缩及失效恢复。Actions 脚本支持在对话中连续修改并回填草稿，提交说明接受、脚本回填、冲突及补丁处理的实际结果会成为后续项目对话的上下文。

## 更多信息

[功能与行为规范](docs/spec.md) · [AI Agent](docs/ai.md) · [Git 操作及 hooks](docs/git.md) · [提交图绘制规范](docs/git-graph.md) · [开发与构建](docs/development.md) · [发布流程](docs/releases.md) · [官网部署](docs/website.md) · [实机与源码验证记录](docs/verification.md) · [架构](docs/architecture.md)

GitGT 使用 [MIT](LICENSE) 许可。第三方来源及必要版权记录见 [NOTICE.md](NOTICE.md)。

<p align="center"><sub>向 VS Code、SourceTree、GitKraken 看齐并超越～</sub></p>
