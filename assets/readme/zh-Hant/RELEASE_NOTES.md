## 終端機
- 程式可以顯示影像：支援動畫和 Unicode 預留位置的 kitty 圖形協定、Sixel 以及 iTerm2 內嵌影像。`kitten icat`、`timg`、`chafa` 和 `img2sixel` 等工具無需設定即可使用。影像檔案在隔離的解碼器中解碼。
- 程式可以透過 Glyph Protocol 註冊自己的圖示，並透過 Ratty Graphics Protocol 在終端機中放置 3D 模型（OBJ、STL、glTF）。
- 程式像 `kitten notify` 那樣透過 OSC 99 傳送的通知可以含有按鈕，也可以靜音送達。按一下、所選按鈕和關閉都會回報給程式，因此 `kitten notify -w` 會結束。
- 多色輸出明顯更快，較長的歷史記錄會保留所有顏色，繪製減少重複作業，大量輸出時會優先處理輸入。

## AI 標籤頁
- 從 ACP 登錄庫安裝代理程式時，AI 標籤頁在下載期間不再變慢：進度現在每秒更新五次，而不是每讀取一塊就更新一次。
