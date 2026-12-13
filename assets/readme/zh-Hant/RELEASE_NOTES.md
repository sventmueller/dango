## Mac
- 遠端工作區現在提供 Software Factory：其工作指令在主機上的 Dango Server 中執行。面板會說明缺少什麼，例如那裡的伺服器、「在伺服器上執行」的許可，或用專案資料夾代替整個主資料夾。
- 更新後，Dango 也會重新啟動遠端工作區 Linux 主機上的伺服器。如果其中仍有終端機、代理程式或工作指令在執行，Dango 會先詢問。裝有舊版 Dango 的 Mac 不會再把那裡較新的伺服器換回舊版。
- 當遠端工作區的 Linux 伺服器無法寫入 iCloud 時，它也會重新出現在 iPhone 上：由 Mac 代為顯示。
- Linux 伺服器不再嘗試寫入 iCloud，因為 Apple 在設計上就拒絕它這麼做。iPhone 透過 tailnet 直接連線伺服器，要求開啟 iCloud 網頁存取的通知也已移除。
