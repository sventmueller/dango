## Mac
- 远程工作区现在提供 Software Factory：其工作指令在主机上的 Dango Server 中运行。面板会说明缺少什么，例如那里的服务器、“在服务器上运行”的许可，或用项目文件夹代替整个主文件夹。
- 更新后，Dango 也会重新启动远程工作区 Linux 主机上的服务器。如果其中仍有终端、智能体或工作指令在运行，Dango 会先询问。装有旧版 Dango 的 Mac 不会再把那里较新的服务器换回旧版。
- 当远程工作区的 Linux 服务器无法写入 iCloud 时，它也会重新出现在 iPhone 上：由 Mac 代为显示。
- Linux 服务器不再尝试写入 iCloud，因为 Apple 从设计上就拒绝它这样做。iPhone 通过 tailnet 直接连接服务器，要求开启 iCloud 网页访问的通知也已移除。
