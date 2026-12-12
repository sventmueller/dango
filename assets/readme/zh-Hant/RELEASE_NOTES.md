## Linux 伺服器
- Linux 伺服器現在可以為 iPhone 提供 Mac 所能提供的一切，即使你的 Mac 已關機也可以：Git 狀態、差異、提交和推送，瀏覽、預覽、建立和儲存檔案，CI 執行及其記錄、重新執行和修正，主機上安裝的每個代理程式（而不再是固定的三個），以及 Software Factory。
- 當 Linux 伺服器上的代理程式完成工作、有工單在等你或管線失敗時，iPhone 會通知你，並在那裡向你要求代理程式的權限。
- Linux 伺服器上的 Git、CI 和 Software Factory 使用主機本身的憑證（gh、glab 或環境變數）；不會從你的 Mac 取用任何內容。
- Linux 伺服器上的 Software Factory 會在 bubblewrap 沙盒中執行其檢查項目和代理程式的指令。如果沒有可正常運作的 bubblewrap，它會保持關閉，iPhone 會說明原因。
- 在 Linux 6.12 及更新版本上，沙盒也會阻擋與抽象通訊端的連線以及傳送給沙盒外程序的訊號，並隱藏啟動後才建立的憑證檔案。

## iPhone
- 當你的 Mac 開啟 Linux 伺服器的工作區時，這些工作區不再重複顯示。
