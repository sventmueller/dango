## Linux 服务器
- Linux 服务器现在可以为 iPhone 提供 Mac 所能提供的一切，即使你的 Mac 处于关机状态也可以：Git 状态、差异、提交和推送，浏览、预览、创建和保存文件，CI 运行及其日志、重新运行和修复，主机上安装的每个智能体（而不再是固定的三个），以及 Software Factory。
- 当 Linux 服务器上的智能体完成工作、有工单在等你或流水线失败时，iPhone 会通知你，并在那里向你请求智能体的权限。
- Linux 服务器上的 Git、CI 和 Software Factory 使用主机自己的凭据（gh、glab 或环境变量）；不会从你的 Mac 获取任何内容。
- Linux 服务器上的 Software Factory 在 bubblewrap 沙盒中运行其检查项和智能体的命令。如果没有可正常工作的 bubblewrap，它将保持关闭，iPhone 会说明原因。
- 在 Linux 6.12 及更高版本上，沙盒还会阻止与抽象套接字的连接以及向沙盒外进程发送的信号，并隐藏启动后才创建的凭据文件。

## iPhone
- 当你的 Mac 打开 Linux 服务器的工作区时，这些工作区不再重复显示。
