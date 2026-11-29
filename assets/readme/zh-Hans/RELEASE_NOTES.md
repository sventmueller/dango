## 终端
- 程序可以显示图像：支持动画和 Unicode 占位符的 kitty 图形协议、Sixel 以及 iTerm2 内联图像。`kitten icat`、`timg`、`chafa` 和 `img2sixel` 等工具无需设置即可使用。图像文件在隔离的解码器中解码。
- 程序可以通过 Glyph Protocol 注册自己的图标，并通过 Ratty Graphics Protocol 在终端中放置 3D 模型（OBJ、STL、glTF）。
- 程序像 `kitten notify` 那样通过 OSC 99 发送的通知可以带按钮，也可以静默送达。点按、所选按钮和关闭都会回报给程序，因此 `kitten notify -w` 会结束。
- 多色输出明显更快，较长的历史记录会保留全部颜色，渲染减少了重复工作，大量输出时优先处理输入。

## AI 标签页
- 从 ACP 注册表安装智能体时，AI 标签页在下载期间不再变慢：进度现在每秒更新五次，而不是每读取一块就更新一次。
