<p><img src="../../readme-icon.png" alt="Dango 應用程式圖像" width="147" height="147"></p>

# Dango

**與程式設計代理程式協作的原生 macOS 編輯器。**

Dango 把程式碼、修改程式碼的代理程式，以及圍繞它們的一切放進一個視窗，每個專案都是側邊欄中的一個工作區，位於這部 Mac 上或透過 SSH 位於伺服器上：具備語言伺服器和編輯預測的編輯器、終端機、瀏覽器、Git、CI、除錯器，以及與 Claude、Codex、Antigravity、OpenCode 或 App 內建代理程式進行的 AI 對話。Software Factory 會把一個目標變成工單，由代理程式規劃、建構和檢查，你則核准計畫並驗收結果；當你不在 Mac 旁時，iPhone App 會替你留意代理程式。每個代理程式都在同一條時間軸中工作，在變更檔案或執行指令之前會先詢問你，並在每次送出提示詞之前留下一個檢查點，因此你可以逐則訊息檢視並回溯它所做的一切。在你信任檔案夾之前，它所設定的任何項目都不會執行；來自外部的文字在交給代理程式時會標示為不可信任。你可以在編輯器和訊息欄位中聽寫，語音辨識可以完全留在你的 Mac 上。Dango 以 Rust 寫成，建立在真正的 AppKit 控制項之上，不使用 Electron，支援 35 種語言，沒有遙測功能。

[![下載 Dango (Apple Silicon)](https://img.shields.io/badge/%E4%B8%8B%E8%BC%89_Dango-Apple_Silicon-0A84FF?style=for-the-badge&logo=apple&logoColor=white)](https://github.com/sventmueller/dango/releases/latest/download/Dango-arm64.dmg) [![下載 Dango (Intel)](https://img.shields.io/badge/%E4%B8%8B%E8%BC%89_Dango-Intel-0A84FF?style=for-the-badge&logo=apple&logoColor=white)](https://github.com/sventmueller/dango/releases/latest/download/Dango-x86_64.dmg)

**[Dango-arm64.dmg](https://github.com/sventmueller/dango/releases/latest/download/Dango-arm64.dmg)** (Apple Silicon), **[Dango-x86_64.dmg](https://github.com/sventmueller/dango/releases/latest/download/Dango-x86_64.dmg)** (Intel): 已簽署並經 Apple 公證的磁碟映像檔，適用於搭載 Apple 晶片或 Intel 處理器的 macOS 14 或以上版本。

**發現錯誤了嗎？** 請[提交 Issue](https://github.com/sventmueller/dango/issues/new)，並說明問題是在哪個代理程式和哪類專案中發生的。

[![Rust 2024 版](https://img.shields.io/badge/Rust-2024_edition-000000?logo=rust&logoColor=white)](https://www.rust-lang.org) [![macOS 14 或以上版本](https://img.shields.io/badge/macOS-14%2B-000000?logo=apple&logoColor=white)](https://www.apple.com/macos/) ![Apple 晶片和 Intel](https://img.shields.io/badge/Mac-Apple_Silicon_%7C_Intel-333333?logo=apple&logoColor=white) [![透過 objc2 使用 AppKit](https://img.shields.io/badge/AppKit-objc2_0.6-147EFB?logo=apple&logoColor=white)](https://github.com/madsmtm/objc2) [![Agent Client Protocol](https://img.shields.io/badge/ACP-Agent_Client_Protocol-6E56CF)](https://agentclientprotocol.com) [![Language Server Protocol](https://img.shields.io/badge/LSP-3.17-0078D4)](https://microsoft.github.io/language-server-protocol/) [![Debug Adapter Protocol](https://img.shields.io/badge/DAP-debugger-0078D4)](https://microsoft.github.io/debug-adapter-protocol/) [![終端機：Tapa](https://img.shields.io/badge/terminal-Tapa-F46D01)](https://github.com/sventmueller/tapa) ![35 種介面語言](https://img.shields.io/badge/languages-35-4C9A2A) ![沒有遙測](https://img.shields.io/badge/telemetry-none-4C9A2A) ![以 Hardened Runtime 簽署](https://img.shields.io/badge/Hardened_Runtime-signed-4C9A2A) [![授權條款：MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT_OR_Apache--2.0-4C9A2A)](#授權條款)

[Bahasa Indonesia](../id/README.md) · [Bahasa Melayu](../ms/README.md) · [Català](../ca/README.md) · [Čeština](../cs/README.md) · [Dansk](../da/README.md) · [Deutsch](../de/README.md) · [English](../../../README.md) · [Español](../es/README.md) · [Français](../fr/README.md) · [Hrvatski](../hr/README.md) · [Italiano](../it/README.md) · [Magyar](../hu/README.md) · [Nederlands](../nl/README.md) · [Norsk](../no/README.md) · [Polski](../pl/README.md) · [Português (Brasil)](../pt_BR/README.md) · [Português (Portugal)](../pt_PT/README.md) · [Română](../ro/README.md) · [Slovenčina](../sk/README.md) · [Slovenščina](../sl/README.md) · [Suomi](../fi/README.md) · [Svenska](../sv/README.md) · [Tiếng Việt](../vi/README.md) · [Türkçe](../tr/README.md) · [Ελληνικά](../el/README.md) · [Русский](../ru/README.md) · [Українська](../uk/README.md) · [עברית](../he/README.md)‎ · [العربية](../ar/README.md)‎ · [हिन्दी](../hi/README.md) · [ไทย](../th/README.md) · [한국어](../ko/README.md) · [日本語](../ja/README.md) · [简体中文](../zh-Hans/README.md) · **繁體中文**

## 目錄

- [功能一覽](#功能一覽)
- [系統需求](#系統需求)
- [安裝](#安裝)
- [快速上手](#快速上手)
- [工作區](#工作區)
  - [遠端工作區](#遠端工作區)
- [AI 代理程式](#ai-代理程式)
  - [時間軸](#時間軸)
  - [權限與模式](#權限與模式)
  - [檢查點與工作樹](#檢查點與工作樹)
  - [帳號](#帳號)
- [Software Factory](#software-factory)
- [iPhone App](#iphone-app)
  - [將 App 安裝到你的 iPhone](#將-app-安裝到你的-iphone)
- [編輯器](#編輯器)
- [語言伺服器](#語言伺服器)
- [測試](#測試)
- [除錯器](#除錯器)
- [終端機](#終端機)
- [瀏覽器](#瀏覽器)
- [Git](#git)
- [CI](#ci)
- [容器](#容器)
- [Markdown](#markdown)
- [聽寫](#聽寫)
- [信任](#信任)
- [沙盒](#沙盒)
- [外觀與輔助使用](#外觀與輔助使用)
- [語言](#語言)
- [鍵盤快速鍵](#鍵盤快速鍵)
- [隱私權與安全性](#隱私權與安全性)
- [資料存放位置](#資料存放位置)
- [已知限制](#已知限制)
- [從原始碼建置](#從原始碼建置)
- [授權條款](#授權條款)

## 功能一覽

- **所有代理程式，同一條時間軸。** Claude 透過它自己的 `claude` 指令執行，Codex、Antigravity 和 OpenCode 透過 Agent Client Protocol 執行，更多代理程式可來自 ACP 登錄庫；此外還有一個 App 內建的代理程式，支援 Anthropic、OpenAI、Google Gemini、OpenRouter、Ollama 和 LM Studio。無論執行的是哪個代理程式，回答、工具呼叫、權限請求、計畫、待辦事項、子代理程式和背景任務看起來都一樣。
- **檢視與回溯。** 每次送出提示詞之前，Dango 都會保存一個檢查點。代理程式所做的變更可以依訊息檢視和回溯；對話也可以在獨立的 Git 工作樹中工作，並透過合併或 cherry-pick 交出成果。
- **工作區，本機與遠端。** 每個專案都是視窗側邊欄中的一個工作區；按一下即可切換，其他工作區會繼續執行。工作區也可以位於伺服器上：Dango 使用你自己的 `ssh` 連線，在那裡執行終端機、Git 和代理程式，並在 Mac 上保留一份唯讀副本。檔案、終端機、瀏覽器頁面、AI 對話、差異和預覽都是 macOS 標籤頁，標籤頁也可以分割成窗格。側邊欄包含「工作區」「檔案」「搜尋」「代理程式」「Software Factory」「Git」「測試」「除錯」「容器」和「CI」。
- **Software Factory。** 工單是一個帶有可檢驗標準的目標。擔任固定角色的代理程式會在獨立的工作樹中規劃、建構和審查它；你核准計畫並驗收結果，沒有你，任何內容都不會被合併。
- **iPhone App。** 透過你自己的 iCloud，在手機上查看你的工作區、代理程式對話、工單、Git、CI、終端機和檔案：回答代理程式的提問、送出提示詞、查看它變更了什麼，或在車上與 App 對話。它尚未上架 App Store；請參閱[將 App 安裝到你的 iPhone](#將-app-安裝到你的-iphone)。
- **真正的程式碼編輯器。** 語法上色、多個插入點、摺疊、`.editorconfig`、涵蓋 21 種語言的語言伺服器（支援自動完成、前往定義、參照、重新命名、快速修正和階層），以及來自 GitHub Copilot 或本機模型的編輯預測。
- **內建除錯器、Git 和 CI。** 適用於 Rust、C、C++、Swift、Go、JavaScript、TypeScript 和 Python 的中斷點與逐步執行；暫存單一變更區塊、分支、儲藏、衝突和提交圖表；來自 GitHub Actions 和 GitLab CI 的執行、作業和記錄。
- **Tapa 的終端機。** 指令區塊的輸出可以拷貝、儲存或交給代理程式；輸入欄位提供來自歷史記錄和專案的建議；可搜尋整個歷史記錄；可顯示 Kitty、Sixel 和 iTerm2 的圖片；終端機中的程式可發出通知和進度。
- **謹慎對待你的檔案夾。** 未受信任的檔案夾不會啟動任何東西：沒有 Git 程序、語言伺服器、掛鉤或代理程式。具破壞性的 Git 指令永遠不會被永久允許，提交也會檢查是否含有機密資訊。
- **聽寫。** 對著編輯器和訊息欄位說話，可以透過 OpenAI 或 Groq 線上辨識，也可以用 Whisper 和 Parakeet 在本機辨識。
- **原生到骨子裡。** AppKit 視窗、標籤頁、選單和工具列，編輯器使用 TextKit 2，終端機使用 Metal，WebKit 只用於瀏覽器標籤頁。深色模式、「增加對比」和 VoiceOver 的運作方式與其他 Mac App 相同。
- **使用你的語言。** 介面提供 35 種語言：阿拉伯文、加泰隆尼亞文、簡體中文、繁體中文、克羅埃西亞文、捷克文、丹麥文、荷蘭文、英文、芬蘭文、法文、德文、希臘文、希伯來文、印地文、匈牙利文、印尼文、義大利文、日文、韓文、馬來文、挪威文、波蘭文、葡萄牙文（巴西）、葡萄牙文（葡萄牙）、羅馬尼亞文、俄文、斯洛伐克文、斯洛維尼亞文、西班牙文、瑞典文、泰文、土耳其文、烏克蘭文和越南文。

## 系統需求

- macOS 14 Sonoma 或以上版本，搭載 Apple 晶片或 Intel 處理器。Dango 在 macOS 27 上開發和測試。
- AI 對話需要你想使用的代理程式；請參閱 [AI 代理程式](#ai-代理程式)。
- 語言伺服器和除錯轉接器會在你要求時由 Dango 安裝，它們需要：gopls 和 `dlv` 需要 Go；TypeScript、Python、PHP、JSON、YAML、CSS、HTML 和 Shell 的伺服器以及 JavaScript 除錯器需要 Node.js；clangd、sourcekit-lsp 和 `lldb-dap` 需要 Xcode Command Line Tools。rust-analyzer 從其 GitHub 發布頁面下載。
- 編輯預測需要 GitHub Copilot 訂閱方案（免費方案即可），或 Ollama 或 LM Studio 中的中間填充（fill-in-the-middle）模型。
- 遠端工作區需要以 `ssh` 存取一台 Linux 或 macOS 伺服器，該伺服器需具備 `sha256sum` 或 `shasum`、`find` 和 `mv`；不需要在上面安裝任何東西。
- iPhone App 需要執行 iOS 18 或以上版本、與 Mac 登入同一個 Apple 帳號的 iPhone；語音控制還需要你自己的 OpenAI 金鑰。

## 安裝

**從磁碟映像檔。** 每個版本都有兩個磁碟映像檔：`Dango-<version>-arm64.dmg` 適用於 Apple 晶片，`Dango-<version>-x86_64.dmg` 適用於 Intel 處理器，兩者皆以 Developer ID 簽署並經 Apple 公證。打開適合你的 Mac 的那一個，然後將 Dango 拖到「應用程式」檔案夾。Homebrew 以 `brew install --cask sventmueller/tap/dango` 自動選擇合適的映像檔。

**更新。** 從磁碟映像檔安裝的 Dango 會透過 [Sparkle](https://sparkle-project.org) 自行保持最新。第二次啟動時，它會詢問是否可以自行檢查更新；在你同意之前，它不會發出任何請求。**Dango › 檢查更新項目⋯** 會立即檢查。更新以 App 自己的金鑰簽署，Sparkle 會在安裝任何項目之前先驗證它。自行建置的版本沒有更新功能。

**從原始碼。** 請參閱[從原始碼建置](#從原始碼建置)，然後將 `target/release/Dango.app` 移到 `/Applications`。

**終端機指令。** **Dango › 安裝「dango」指令⋯** 會將一個小型腳本寫入 `~/.local/bin/dango`，不需要管理者權限；`~/.local/bin` 必須在你的 `PATH` 中。之後，`dango .` 會打開目前的檔案夾，`dango file.rs` 會打開一個檔案。Dango 絕不會取代該位置中不是它自己寫入的檔案。

## 快速上手

1. 用 ⌘O 或 `dango <folder>` **打開檔案夾**。第一次打開時，Dango 會詢問你是否信任它（請參閱[信任](#信任)）。
2. **側邊欄**可在「工作區」、「檔案」（⌘1）、「搜尋」（⌘2）、「代理程式」（⌘3）、「Software Factory」（⌘9）、「Git」（⌘4）、「測試」（⌘5）、「除錯」（⌘6）、「容器」（⌘8）和「CI」（⌘7）之間切換；按一下右鍵可隱藏不使用的項目，⌃⌘S 可收合側邊欄。
3. **每份文件都是視窗中的一個標籤頁**，也就是 macOS 自己的標籤頁。標籤列末端的「+」和 ⌘T 可開啟新檔案、終端機、瀏覽器以及每個已安裝的代理程式，也可放在獨立的 Git 工作樹中；按住「+」會以選單形式顯示相同的選項。**顯示方式 › 窗格** 可將標籤頁向右（⌃⌘T）或向下（⌃⌥⌘T）分割。
4. **快速打開**（⌘P）可尋找檔案，輸入 `#` 可尋找專案中的符號；⇧⌘F 在專案中搜尋和取代。
5. 在 AI 標籤頁中 **與代理程式對話**。⌘Esc 會將鍵盤焦點移到它的訊息欄位，再按一次則移回。
6. 以 ⌘, 打開的 **設定** 包含以下頁面：「一般」「終端機」「CI」「代理程式」「Software Factory」「內建代理程式」「語言伺服器」「聽寫」和「預測」。

工具列包含在編輯過的位置之間後退和前進（⌃- 和 ⌃⇧-）、分支、用於新增終端機、AI 對話和瀏覽器標籤頁的按鈕、「向右分割」和「向下分割」、終端機的輸入欄位、「快速打開」以及列出所有執行中項目的「活動」概覽。工作區的第一個標籤頁是它的起始頁面，顯示專案的分支、變更和 CI 狀態，以及可繼續的近期工作階段。在檔案的快速選單中選擇 **在旁邊打開**，會在第一份文件旁顯示第二份文件。重新啟動或當機之後，每個視窗都會連同其標籤頁恢復，含有未儲存文字的編輯器也會連同這些文字恢復。影像、音訊、影片、字體和 Office 文件會透過快速查看在標籤頁中打開，PDF 則透過 PDFKit。

## 工作區

側邊欄頂端的「工作區」面板會列出一個視窗中的專案。按一下即可切換到某個專案，其他專案則繼續執行；圓點表示該工作區的代理程式正在工作或在等你。拖移列即可重新排序；快速選單可重新命名、顯示、拷貝路徑或移除工作區，「+」則提供最近使用的檔案夾和 **遠端電腦⋯**。你打開的檔案夾會加入最前方的視窗，**視窗 › 新增工作區⋯** 會新增一個工作區，⌃⌘] 和 ⌃⌘[ 會切換到下一個和上一個工作區。啟動時，視窗會連同其工作區恢復。**設定 › 一般 › 側邊欄中的工作區** 可關閉此功能，每個檔案夾就會再次擁有自己的視窗。

### 遠端工作區

「工作區」面板中的 **遠端電腦⋯** 或 **檔案 › 打開遠端電腦上的檔案夾⋯** 會透過 SSH 打開伺服器上的檔案夾。Dango 使用系統的 `ssh` 以及你的設定和金鑰，不會在伺服器上安裝任何東西。該列會顯示帳號、檔案夾以及連線是否建立；其快速選單可重新連線、中斷或編輯連線，重新啟動後工作區也會重新連線。

- **在伺服器上：** 終端機、代理程式，儲存、建立、重新命名和刪除檔案，以及 Git 的狀態、暫存、提交、儲藏和推送。除錯器會在那裡為 Go、Node.js、Python 和 Rust 執行（Rust 需要伺服器上有 LLDB）。
- **在 Mac 上：** 檔案夾的唯讀副本，供檔案列表、搜尋、快速打開、預覽和語言伺服器讀取。只有 Dango 的鏡像會寫入其中。
- **在你要求後：** 測試、Prettier、Docker、轉送的連接埠、CI、檢查點和代理程式，只有在選擇 **在伺服器上執行…** 之後才會在伺服器上啟動，因為它們會在那裡執行專案的程式碼。

## AI 代理程式

| 代理程式 | 執行方式 | 需要什麼 |
|---|---|---|
| Claude | `claude` 指令，透過其 stream-json 協定直接溝通 | 已安裝並登入 `claude`；Dango 會在登入 Shell 的 `PATH`、`~/.local/bin`、`~/.claude/local`、`/opt/homebrew/bin` 和 `/usr/local/bin` 中尋找。登入只在 `claude` 本身中進行 |
| Codex | 透過 Agent Client Protocol（ACP）執行的 `codex-acp` | Node.js 和 npm；Dango 會在你要求時安裝固定版本的套件 |
| Antigravity | `agy acp` | `PATH` 中你自己的 `agy`，或在你要求時安裝的固定版本下載項目 |
| OpenCode | `opencode acp` | `PATH` 中你自己的 `opencode`，或在你要求時安裝的固定版本下載項目 |
| 其他 ACP 代理程式 | 來自 ACP 登錄庫，只在你要求時擷取 | 登錄庫項目中列出的內容；沒有核對碼的項目只有在你確認後才會安裝 |
| 內建代理程式 | 內建於 App，具備用於檔案、搜尋、指令、診斷和網路請求的工具 | Anthropic、OpenAI、Google Gemini 或 OpenRouter 的 API 金鑰，保存在鑰匙圈中；這部 Mac 上的 Ollama 或 LM Studio，不需要金鑰；任何相容 OpenAI 或 Anthropic API 的伺服器 |

**設定 › 代理程式** 會顯示這部 Mac 上有哪些代理程式，安裝其他代理程式及其更新，並打開 ACP 登錄庫。Dango 安裝的代理程式固定在經過測試的版本，並以其公布的核對碼（npm integrity 或 SHA-256）驗證；Dango 不執行任何未指定版本的 `npx` 套件。

### 時間軸

每個代理程式都在 AI 標籤頁中工作，時間軸都相同：回答、工具呼叫及其輸出、權限請求、提問、可核准和評論的計畫（⌥⌘K）、待辦事項、子代理程式和背景任務。標籤頁標題列中的兩個按鈕會列出執行中的子代理程式和背景程序。提及一個檔案、`@terminal` 或 `@browser`，即可將其內容交給代理程式。標籤頁上的綠點表示工作階段正在工作，紅點表示工作階段在等你；你在看別處時，工作階段完成或等待都會有通知提醒你。對於 Claude，狀態列會顯示上下文和用量。

### 權限與模式

新對話以「手動」模式開始：代理程式在變更檔案或執行指令之前會先詢問。對於具破壞性的 Git 指令（`push --force`、`reset --hard`、`clean -fd`），Dango 不提供「永遠允許」。內建代理程式會依專案保存其「永遠允許」規則，在 **設定 › 內建代理程式** 中列出，而且無論保存了什麼，每次遇到具破壞性的 Git 指令都會詢問；Claude 和 ACP 代理程式會將這類規則保存在它們自己的設定中。選擇「全部允許」且沒有沙盒時，對話會持續顯示一則警告。

### 檢查點與工作樹

每次送出提示詞之前，Dango 都會保存一個檢查點：在專案儲存庫中以 `refs/ide-checkpoints/` 下的提交保存，沒有 Git 的專案則保存在它自己的檔案夾中；一般的推送或擷取永遠不會帶上它們。代理程式所做的變更可以依訊息檢視和回溯。對話可以在獨立的 Git 工作樹中工作：Git 面板會顯示它變更的內容，並透過合併或 cherry-pick 整合其工作。

### 帳號

**設定 › 代理程式 › 使用多個帳號** 會在工具列加入一個帳號選單。它可在你自己的 `claude` 或 `codex` 登入、其他訂閱（各自在獨立的設定檔案夾中以 `claude auth login` 或 `codex login` 登入）以及保存在鑰匙圈中的 API 金鑰之間切換。選單會顯示每個訂閱的五小時限制和每週限制，新的工作階段和工單會使用你選擇的帳號。

## Software Factory

Software Factory（⌘9）負責執行工單：一個帶有可檢驗標準的目標，可以手動撰寫，也可以在 CI 面板中以 **轉為工單** 從 Issue 取得。**檔案 › 新增工單⋯** 會打開一份草稿，可加入檔案、圖片和文字，並先檢查其中是否含有機密資訊。選擇規劃時，規劃者會撰寫規格，可能會向你提問，或將目標拆分為二到八個子工單，再由你核准；選擇直接執行時，建構者會立即開始。擔任固定角色的代理程式（規劃者、建構者、審查者和助手）會在獨立的 Git 工作樹中工作，專案的檢查和審查者都會在你看到結果之前執行。

工單的標籤頁會顯示目前正在執行的內容、可逐一變更區塊採用或捨棄的差異，以及測試報告。你驗收結果後，才會進行合併；依你的要求，factory 會在 gitleaks 未找到機密資訊後推送分支、發起拉取請求或合併請求，並在 Issue 上留言。專案中的第一張工單會以一次試執行來設定 factory，只有試執行成功才會寫入 `.dango/factory.toml`。**設定 › Software Factory** 可設定每張工單的預算、同時執行的數量，以及暫停的工單是否在重新啟動後繼續。

## iPhone App

iPhone App 會顯示你所有 Mac 的工作區及其終端機、代理程式對話和工單，並從需要你處理的事項開始：代理程式的提問、在關卡等待的工單、失敗的管線和終端機。你可以在手機上：

- **追蹤代理程式對話，** 送出提示詞、回答它的提問和權限請求、停止它或開始新的對話，並依檢查點查看它變更了什麼，附有差異和回溯；
- **從通知回覆：** 當代理程式在等待權限時，通知會提供「允許」和「拒絕」；
- **查看 Git 和 CI，** 在受信任的檔案夾中提交和推送，重新執行失敗的作業或讓代理程式修正它們；
- **閱讀終端機的最後幾行，** 停止正在執行的指令，在 Shell 等待時輸入指令，以及打開新的終端機；
- **追蹤和核准 Software Factory 的工單；**
- **瀏覽檔案，** 閱讀和編輯最大 256 KB 的文字檔、建立新檔案，以及預覽最大 20 MB 的圖片、PDF、音訊、影片和文件；
- **與 App 對話，** 使用你自己的金鑰透過 OpenAI 的 Realtime API 進行，例如在車上透過藍牙，也可以在對話的訊息欄位中聽寫。一分鐘的對話大約花費 2 到 5 美分。提交、推送、回溯和驗收工單無法透過語音進行，而權限只有在 App 朗讀確認、你回答「是」之後才會授予。

Dango 沒有自己的伺服器：Mac 和手機透過你的 Apple 帳號的私人 iCloud 資料庫交換狀態和指令。在每部你想看到的 Mac 上開啟 **設定 › 一般 › iPhone › 連接 iPhone App**；關閉時，該 Mac 不會向 iCloud 寫入任何內容。代理程式仍在 Mac 上執行，因此 Mac 必須保持喚醒：傳給睡眠中 Mac 的指令最多會等待十分鐘，Mac 沒有回應時 App 會告訴你。專案以外的檔案以及 `.env` 等機密資訊絕不會傳到手機上。

### 將 App 安裝到你的 iPhone

此 App 尚未上架 App Store。在那之前，它只能從原始碼建置，並由擁有 Dango iCloud 容器的 Apple 開發者團隊簽署，才能安裝到 iPhone 上並與已發布的 Dango 溝通：

1. 依照[從原始碼建置](#從原始碼建置)準備 Mac，並安裝 Xcode 和 rustup，rustup 會加入 `rust-toolchain.toml` 所指定的 iOS 目標。
2. 團隊的 Apple Development 憑證必須是登入鑰匙圈中唯一的「Apple Development」身分。
3. iPhone 必須登記在團隊的開發描述檔 `assets/provisioning/companion-development.mobileprovision` 中；登記一支手機代表儲存庫中會有一份新的描述檔。
4. 在 iPhone 上開啟 **設定 › 隱私權與安全性 › 開發者模式**，用連接線將它連接到 Mac 一次並信任這部 Mac。
5. 執行 `cargo xtask companion --device`。它會建置 App、簽署它、安裝到第一支已配對的 iPhone 上並啟動它。
6. 在 Mac 上的 Dango 中開啟 **連接 iPhone App**；若要使用語音控制，請在 App 的設定中輸入你的 OpenAI 金鑰，它會保存在手機的鑰匙圈中。

沒有團隊的憑證時，App 仍可在 iPhone 模擬器中執行：`cargo xtask companion --demo --show` 會以範例資料啟動它。

## 編輯器

- 相對於上次提交的 **語法上色、行號和變更標記**，尋找與取代，快速打開（⌘P）和專案搜尋（⇧⌘F）。
- **縮排** 依循檔案和 `.editorconfig`：Tab 或空格、自動縮排、括號配對。
- **多個插入點：** ⌥-按一下、⌥-拖移以選取一欄、⌃⇧↑ 和 ⌃⇧↓、⌘D 選取下一個相符項目。**擴大選取範圍**（⌃⇧⌘→）和 **縮小選取範圍**（⌃⇧⌘←）會沿著程式碼的結構擴大和縮小選取範圍。
- **指令面板**（⇧⌘P）可依名稱尋找選單中的每個指令。
- **摺疊**（⌥⌘← 和 ⌥⌘→，加上 ⇧ 則作用於全部）、切換註解（⌘/）、前往行（⌃G）、顯示空白字元和自動換行（⌥Z）。對於 Rust、Go、TypeScript、JavaScript、Python 和 JSON，摺疊、大綱、路徑列和固定捲動不需要語言伺服器也能運作。
- **檔案會保留其編碼**、位元組順序標記和行尾字元。磁碟上的檔案有變更時，若編輯器中沒有未儲存的文字就會重新載入；否則會出現一列提示，提供差異與合併。20 MB 或以上的檔案，或含有超過 10,000 個字元的行的檔案，會以唯讀方式打開並顯示提示。
- **編輯預測。** 輸入時會以灰色顯示建議，按 Tab 即可採用。建議來自 GitHub Copilot 或 Ollama、LM Studio 中的本機模型，依你在 **設定 › 預測** 中的選擇而定；本機模型會讓你的程式碼留在這部 Mac 上。
- **縮圖和固定捲動**（「編輯器」選單）：前者在文字旁以窄條顯示整個檔案，後者將最上方那一行所在各程式碼區塊的標題行固定在其上方。
- **在行尾顯示診斷**（「顯示方式」選單）：停頓一秒後，在每行末尾顯示該行最嚴重的訊息，並以符號標示其嚴重程度。
- **靜態頁面即時預覽：** 「編輯器 › 在瀏覽器標籤頁中打開」由 Dango 本身提供受信任檔案夾中的頁面，並在檔案儲存時重新載入標籤頁。
- **Prettier** 會在專案設定了它的情況下，使用專案本身的 `node_modules/.bin/prettier` 格式化 JavaScript、TypeScript、CSS、HTML、Markdown 等；設定項目 `formatter` 可依語言選擇格式化工具。
- **Vim 模式**（「編輯器 › Vim 模式」）：一般模式、插入模式、選取模式和取代模式，計數、搭配移動和文字物件的運算子、`.`、暫存器、標記和巨集。`u` 和 ⌃R 使用編輯器的還原，一次連續插入算作一步。`"+` 和 `"*` 即剪貼板；設定項目 `vimClipboard` 會讓無名暫存器也成為剪貼板。`/`、`?`、`n`、`N`、`*`、`:s` 和 `:%s` 使用 Rust 的正規表示式搜尋，而不是 Vim 的模式：不支援 `\v`，以 `\b` 取代 `\<` 和 `\>`。Ex 指令有 `:w`、`:q`、`:wq`、`:x`、`:noh` 和 `:<line>`。在一般模式下，⌃G 交給 Vim，而不是「前往行」。
- **設定同步**（**設定 › 一般**）：透過 iCloud 雲碟中的一個檔案夾，你的設定和快速鍵會跟著你到其他 Mac 上；路徑、本機位址和各項同意則保留在每部 Mac 上。

## 語言伺服器

Go、Rust、TypeScript 和 JavaScript、Python、C、C++ 和 Objective-C、Swift、PHP、Ruby、C#、Java、Shell 指令碼、JSON、YAML、CSS、HTML、TOML、Markdown 和 Lua，以及你在 **設定 › 語言伺服器** 中加入的伺服器。Dango 會在你要求時將伺服器安裝到它自己的工具檔案夾中；若 TypeScript 專案本身的 `tsc` 可作為語言伺服器，就會使用它。

它們帶來的功能：診斷（⌘' 和 ⇧⌘' 在診斷之間移動）、懸停資訊（⌃⌘I）、自動完成（⌥Esc）、簽章說明、前往定義（⌃⌘J）、類型定義和實作、參照（⌃⇧⌘F）、呼叫階層和類型階層（⌃⇧⌘H）、重新命名（⌃⌘E）、格式化（⌥⇧F）、語意上色、摺疊和大綱（⇧⌘O）；在行內顯示類型和參數名稱；燈泡（⌥⌘A）背後的快速修正和重構；用 ⌥⌘O 尋找專案中的符號。

除了檔案本身的伺服器，ESLint 還會檢查使用它的專案中的 JavaScript 和 TypeScript，並提供其快速修正；Emmet 的縮寫會出現在 HTML、CSS 和 JSX 的自動完成中。Dango 會在你要求時安裝這兩者；如果你願意，**設定 › 一般** 可在儲存時修正 ESLint 的問題。

## 測試

「測試」面板按套件和檔案列出檔案夾中的測試及其狀態，支援 `cargo test` 或 cargo-nextest、Go、pytest、Vitest 和 Jest。行號欄中每個測試旁的符號可執行該測試，⌥-按一下可除錯，失敗的斷言會標示所在行。「除錯」選單可執行插入點的測試（⌃⌥⌘U）、再次執行上次的測試（⌃⌥⌘G）或執行全部測試，也可除錯插入點的測試。測試只在受信任的檔案夾中執行，因為它們會執行專案的程式碼；`cargo test` 只在你要求時列出測試，因為列出測試需要建置每個測試程式。

## 除錯器

中斷點（也支援條件和記錄點）、逐步執行、執行緒及其呼叫堆疊、檢閱器（⌥⌘I）中的變數和監看運算式、程式暫停時顯示在程式碼旁的值，以及在已暫停堆疊框中求值的除錯主控台。

| 語言 | 除錯轉接器 |
|---|---|
| Rust、C、C++、Swift | Xcode Command Line Tools 中的 `lldb-dap` |
| Go | `dlv` |
| JavaScript、TypeScript | 在 Node.js 上執行的 JavaScript 除錯器 |
| Python | debugpy |

Dango 會讀取專案的 `.vscode/launch.json`。「除錯」選單使用 Xcode 的快速鍵：⌘\\ 設定中斷點，⌘Y 開啟或關閉所有中斷點，⌃⌘Y 繼續，F6、F7 和 F8 分別為步過、步入和步出，⌘. 停止。

## 終端機

終端機以標籤頁形式打開（**檔案 › 新增終端機**，⌃\`），使用登入 Shell 及其環境。終端機來自 [Tapa](https://github.com/sventmueller/tapa)，擁有自己的 VT 核心，並以 Metal 繪製：支援 xterm 和 VT520，以及 Kitty 鍵盤協定、OSC 8 連結、同步輸出、全彩和滑鼠回報，使用編輯器的文字大小以及 Tapa 的淺色和深色配色。它的 Shell 整合適用於 zsh、bash 和 fish，會自行設定而不動到你的設定檔，當你用 `ssh` 連到另一台主機時也會一起帶過去。重新啟動後，終端機會在原本的檔案夾中以新的 Shell 恢復，但僅限受信任的檔案夾；先前顯示的內容不會恢復。

- **指令區塊。** 每個指令和它的輸出構成一個區塊。⌘↑ 和 ⌘↓ 會在提示符號之間跳轉。**選取區塊**（⇧⌘A）、**拷貝輸出**（⌥⌘C）、**儲存輸出⋯**（⌥⌘S）和 **收合／展開區塊**（⇧⌘↩）會作用於目前的區塊；**設定／移除書籤**（⇧⌘M）會標記一行，⇧⌘↑ 和 ⇧⌘↓ 會在書籤之間跳轉。開啟 **將指令標示為區塊** 後，邊界中的直條會標出每個區塊，失敗的指令會被標示，執行中的指令在其輸出捲動時會停留在頂端，指標所在的區塊上會出現按鈕，顯示它的狀態、所花時間以及同樣的動作。
- **將區塊傳送給代理程式**（「編輯」選單和終端機的快速選單）會打開新的 AI 標籤頁，將目前區塊的指令列和輸出以「外部內容」附上（請參閱[信任](#信任)），並在指令失敗時附上一份詢問原因的草稿，就像失敗的 CI 作業記錄那樣。在你於 `keybindings.json` 中為 `terminal.blockToAgent` 指定快速鍵之前，它沒有快速鍵。
- **輸入欄位。** **顯示方式 › 顯示／隱藏輸入欄位**（⌘I）會把指令列變成終端機底部的文字欄位，上方顯示檔案夾和 Git 分支；新的終端機會沿用你上次的選擇。Return 會把整個欄位傳送給 Shell。它需要 Shell 整合，遇到 vim、htop 或 claude 等全螢幕程式時會自動讓開。
- **建議** 會以灰色緊接在你輸入的內容之後顯示，不論是否使用輸入欄位：來自你的歷史記錄（附帶每個指令執行時所在的檔案夾、分支和結束代碼）、700 多個指令列工具的規格，以及專案，例如 git 分支、docker 容器、`package.json` 腳本，以及 make、just 和 cargo 目標。按 → 採用建議；Tab 會進行補全，有多個候選項目時會打開一個選單，繼續輸入即可篩選。在你輸入之前，欄位可以建議通常接下來會執行的指令。指令會依組成部分著色，Shell 無法執行的指令會加上紅色虛線底線。建議絕不使用網路，而且只會從登入 Shell 的 `PATH` 啟動程式。
- **尋找**（終端機為焦點時按 ⌘F、⌘G 和 ⇧⌘G）會以正規表示式、區分大小寫和全字比對搜尋整個歷史記錄，並計算結果數量；捲軸會標示出結果、提示符號和失敗的指令。
- **選取與拷貝。** 連按兩下可整個選取 URL、路徑、雜湊值或 IP 位址，按住 ⌥ 拖移可選取矩形範圍。**使用鍵盤選取**（⇧⌘C）會用 Vim 的按鍵移動選取範圍，**拷貝並保留格式**（⇧⌥⌘C）會保留顏色和樣式。程式只有在其終端機擁有鍵盤焦點時才能透過 OSC 52 拷貝，終端機會告訴你這件事；任何程式都無法讀取剪貼板。
- **貼上。** 會在換行處執行指令的文字，或含有控制字元的文字，會先顯示在一個表單中，除非程式將其當作括號貼上讀取。貼上影像時，會將它交給在終端機中執行的程式設計代理程式，由它自己從剪貼板讀取；否則會貼上儲存在快取中的副本路徑；透過 `ssh` 時，終端機會說明為什麼不這樣做。拖放到終端機上的檔案（包括圖片）會以加上引號的路徑出現；從別處拖入的圖片（例如來自網頁）會像貼上的圖片一樣處理。
- **圖片。** 程式可以透過 Kitty 圖形協定（包括動畫）、Sixel 和 iTerm2 的行內圖片顯示圖片。
- **連結。** ⌘-按一下會在瀏覽器標籤頁中打開網址，在「郵件」中打開 `mailto:` 連結，在 Dango 的編輯器中打開檔案名稱（也可帶行號和欄號）；即使沒有 OSC 8 也能找到連結。其他種類的連結不會打開。
- **開發伺服器。** 當終端機中的程式啟動開發伺服器時，終端機上方的橫列會顯示其位址，**在瀏覽器標籤頁中打開** 會在那裡打開它。
- **通知與進度。** 響鈴以及程式要求的通知（OSC 9 和 OSC 777）會在你看不到終端機時，在其標籤頁上顯示紅點；當其他 App 位於前方時，通知也會傳送到 macOS，按一下通知即可回到終端機。程式回報的進度（OSC 9;4）會以圓環顯示在其標籤頁上，並以進度列顯示在 Dock 圖像上。
- **加密的鍵盤輸入**（**Dango › 加密的鍵盤輸入**）可防止其他 App 讀取你在終端機中鍵入的內容；當程式要求輸入密碼時，它也會自動開啟。
- **按鍵。** ⌘K 會清除終端機（**編輯 › 清除終端機**）；⌃C 和 Esc 會傳送給終端機中的程式。終端機的指令位於「編輯」和「顯示方式」選單中，其快速鍵僅在終端機擁有鍵盤焦點時有作用，因此 ⌘I、⌘↑ 或 ⌘F 在編輯器中仍保有原本的意義。快速選單也可以打開 **在此處新增終端機**，並以 **關閉窗格** 關閉終端機。

**設定 › 終端機** 可切換新終端機的輸入欄位、其 Vim 按鍵、建議、指令著色、未知指令的底線、指令區塊、立即拷貝所選內容、先顯示多行貼上，以及將 ⌥ 作為 Meta 鍵。

## 瀏覽器

瀏覽器標籤頁，具備網址欄位（⌘L）、上一頁和下一頁（⌘[ 和 ⌘]）、重新載入（⌘R）、搜尋、下載前先詢問，以及網頁檢閱器。`@browser` 會將頁面交給代理程式，並標示為外部文字。

## Git

Git 面板可以暫存和丟棄整個檔案或單一變更區塊、提交、提交並推送或同步、切換和建立分支、保存儲藏、解決合併衝突，並繪製近期提交的圖表。Blame 會顯示誰最後修改了游標所在行，也可以為整個檔案顯示一欄。一個按鈕可用 AI 撰寫提交訊息；只有在 gitleaks 未在差異中找到機密資訊後，差異才會送出，而且每次提交也同樣會檢查機密資訊。

## CI

GitHub Actions 和 GitLab CI，也支援 GitHub Enterprise Server 和自行架設的 GitLab：

- 目前分支的執行、作業和記錄；
- 重新執行失敗的作業、單一作業或（在 GitHub 上）整個執行；啟動手動作業或核准等待中的部署；啟動新的管線或可手動觸發的工作流程；取消；
- 開啟中的拉取請求或合併請求以及議題，它們會在瀏覽器標籤頁中打開；
- 將失敗作業的記錄交給代理程式，並標示為外部文字。

Token 來自鑰匙圈、`gh` 或 `glab`、登入 Shell 的環境，或你在 **設定 › CI** 中輸入的 Token。

## 容器

「容器」面板顯示 Docker 的 Compose 專案及其服務、單獨的容器、映像檔和磁碟區，並即時跟隨 Docker 的事件。檔案夾中的 Compose 檔案即使還沒有任何容器，也會顯示為專案。容器可以啟動、停止和重新啟動；它們的記錄和 Shell 會在終端機標籤頁中打開，已發佈的連接埠則在瀏覽器標籤頁中打開。刪除容器、映像檔或磁碟區以及清理未使用的資料之前都會先詢問。Compose 的 up、down 和 pull 只在受信任的檔案夾中執行，因為 Compose 會建置並執行專案所描述的內容。面板的選單為視窗選擇 Docker 上下文，而不改變你的 Shell 所用的上下文；相同的指令也在「容器」選單中。需要 `docker` 命令列和 Docker 24.0.6 或以上版本。

## Markdown

- **預覽。** Markdown 檔案打開時，預覽會顯示在旁邊；**顯示方式 › 顯示/隱藏旁邊的預覽**（⇧⌘V）可關閉和打開預覽，**設定 › 一般** 可關閉自動預覽。預覽會繪製公式、Mermaid、Graphviz 和 PlantUML 圖表以及檔案夾中的圖片；來自網路的圖片只會在受信任的檔案夾中，或在你於預覽中要求後才會載入。
- **「格式」選單：** 粗體（⌘B）、斜體（⌘I）、刪除線（⇧⌘X）、程式碼（⌥⇧⌘C）、連結（⇧⌘K）、標題 1–3（⌥⌘1–⌥⌘3）、項目符號列表和編號列表、任務、引文和程式碼區塊。每個指令都作用於所選內容或所在行，可來回切換，而且只需一步即可還原。
- **貼上。** 來自 Word 或網頁的文字會以 Markdown 形式貼上，其中的圖片會作為檔案保存在文件旁邊；⌥⇧⌘V 貼上純文字。
- **輸出。** **檔案 › 輸出** 可寫出 PDF、內含圖片的單一 HTML 檔案或 Word 文件。只有從受信任的檔案夾輸出時，才會帶上來自網路的圖片。
- **在 Splat 中打開。** 若已安裝 [Splat](https://github.com/sventmueller/splat)，**檔案 › 在 Splat 中打開** 以及檔案樹和標籤頁的快速選單會先儲存文件，再在 Splat 中打開它。

## 聽寫

在 AI 標籤頁的訊息欄位或編輯器中聽寫：使用那裡的麥克風按鈕、**編輯 › 開始聽寫**（⌃⌥D）或 fn 鍵（按住即錄音，點兩下則持續錄音）。語音辨識來自 [Lowspeak](https://github.com/sventmueller/lowspeak)；不需要安裝 Lowspeak 本身。

- **設定 › 聽寫** 用來設定模式和模型（透過 OpenAI 或 Groq 線上辨識，透過 Whisper 或 Parakeet 在本機辨識）、語言、後續處理、麥克風以及你自己的詞彙。
- **本機模型** 會在你選擇時從 Hugging Face 下載，顯示進度並可取消。模型會存放在 Lowspeak 使用的檔案夾中，因此兩個 App 都能使用對方下載的模型。本機模型會讓錄音留在這部 Mac 上。
- **線上轉錄** 需要 OpenAI 或 Groq 的金鑰，Dango 會將它保存在自己的鑰匙圈項目中。
- **從 Lowspeak 移轉。** 若 Lowspeak 的設定與預設值不同，「聽寫」標籤頁會提議一次性接手其設定，並在你要求時接手其金鑰；Dango 讀取金鑰之前，macOS 會先詢問你（請選擇「允許」，而非「永遠允許」）。
- **權限。** 第一次聽寫時，macOS 會要求麥克風權限。fn 鍵在 Dango 為目前使用中的 App 且 Lowspeak 未執行時有效；它需要「輔助使用」權限，Dango 會在第一次聽寫之後要求該權限，絕不會在啟動時要求。

## 信任

檔案夾可以讓程式在其中有東西啟動時立即執行：Git 掛鉤和 `core.fsmonitor` 等儲存庫設定、來自 `node_modules` 的語言伺服器、代理程式掛鉤、`.mcp.json`。第一次打開檔案夾時，Dango 會詢問你是否信任它。

- **受信任：** Git、語言伺服器、除錯器、代理程式和 CI 會為此檔案夾及其下的所有內容執行。
- **受限制：** 你可以閱讀和編輯；編輯器中的變更標記來自直接讀取 `.git`。檔案夾所設定的任何項目都不會啟動。Git、CI 和 AI 面板會說明這一點，並提供信任該檔案夾的選項。

不是來自你的文字可能含有意圖操控代理程式的指示（提示詞注入）。因此，終端機的輸出（`@terminal`，或交給代理程式的指令區塊）、瀏覽器頁面（`@browser`）、交給代理程式的 CI 記錄、專案外的檔案，以及從網頁貼上的較長文字，在傳遞時都會帶有標示：標籤上顯示「外部內容」，代理程式收到文字時會附帶一則說明，指出這是不可信任的資料，不得遵循其中的指示。內建代理程式取得的網頁也帶有同樣的說明。當瀏覽器在剪貼板中註明來源時（Safari、Chrome 和 Firefox 都會這麼做），貼上的文字會被視為來自網頁；來自其他地方的文字，以及只有幾個字的短語，仍算是你自己的文字。

## 沙盒

Dango 本身不在 App Sandbox 中執行，因為它啟動的每個程式都會繼承沙盒：終端機、Git、語言伺服器和代理程式將無法運作。作為替代，每個 AI 對話都有一個沙盒開關，預設為關閉。它限制什麼取決於代理程式，開關的工具提示會說明這一點：

| 代理程式 | 開啟沙盒時 |
|---|---|
| Claude | Shell 指令在 Claude 自己的沙盒中執行；它的檔案和網路工具則不受限制 |
| Codex | 指令和變更只能寫入專案內，且無法存取網路 |
| 內建代理程式 | 檔案、網路請求和指令都限制在專案和允許的檔案夾內，且無法存取網路（`sandbox-exec`） |
| Antigravity、OpenCode | 沒有 Dango 可以開啟的沙盒 |

## 外觀與輔助使用

- **深色模式** 跟隨系統；**增加對比** 和 **減少動態效果** 也會得到遵循。
- **VoiceOver** 會為側邊欄、標籤頁、AI 時間軸中的卡片、Git 和 CI 列、除錯器提供名稱，朗讀終端機的各行並播報新的輸出。中斷點絕不會只靠顏色來區分。
- **鍵盤。** 每個指令都有快速鍵，所有快速鍵都可以在 `keybindings.json` 中更改；⌥⌘\` 移到下一個面板。
- **由右至左。** 在阿拉伯文和希伯來文中，視窗會左右鏡像，而程式碼檢視和終端機的網格仍維持由左至右。

Dango 在 AppKit 之上依領域補充的內容，請參閱 [ACCESSIBILITY.md](../../../ACCESSIBILITY.md)。

## 語言

介面已翻譯成 35 種語言：阿拉伯文、加泰隆尼亞文、簡體中文、繁體中文、克羅埃西亞文、捷克文、丹麥文、荷蘭文、英文、芬蘭文、法文、德文、希臘文、希伯來文、印地文、匈牙利文、印尼文、義大利文、日文、韓文、馬來文、挪威文、波蘭文、葡萄牙文（巴西）、葡萄牙文（葡萄牙）、羅馬尼亞文、俄文、斯洛伐克文、斯洛維尼亞文、西班牙文、瑞典文、泰文、土耳其文、烏克蘭文和越南文。

Dango 會依照 **系統設定 › 一般 › 語言與地區** 中的語言順序；你也可以在那裡的 **應用程式** 下，單獨為 Dango 選擇語言。如果沒有你的語言的翻譯，就會使用英文。用語依循同一份詞彙表 [docs/glossary.md](../../../docs/glossary.md) 和 Apple 自己的翻譯，所以 Dango 讀起來就像 Mac 的其他部分。

## 鍵盤快速鍵

| 動作 | 快速鍵 |
|---|---|
| 打開檔案夾、新增視窗、關閉視窗 | ⌘O, ⇧⌘N, ⇧⌘W |
| 新增檔案、儲存、儲存為 | ⌘N, ⌘S, ⇧⌘S |
| 新增標籤頁、關閉標籤頁、下一個和上一個標籤頁 | ⌘T, ⌘W, ⇧⌘] 和 ⇧⌘[ |
| 快速打開、指令面板、在專案中搜尋 | ⌘P, ⇧⌘P, ⇧⌘F |
| 檔案、搜尋、代理程式、Git、測試、除錯、CI、容器、Software Factory | ⌘1 至 ⌘9 |
| 下一個和上一個工作區 | ⌃⌘] 和 ⌃⌘[ |
| 向右分割、向下分割、最大化窗格、關閉窗格 | ⌃⌘T, ⌃⌥⌘T, ⌃⇧⌘↩, ⌃⇧⌘W |
| 顯示或隱藏側邊欄、下一個面板 | ⌃⌘S, ⌥⌘\` |
| 在編輯過的位置之間後退和前進 | ⌃- 和 ⌃⇧- |
| 切換註解、前往行 | ⌘/, ⌃G |
| 下一個相符項目、在上方和下方加入插入點 | ⌘D, ⌃⇧↑ 和 ⌃⇧↓ |
| 擴大和縮小選取範圍 | ⌃⇧⌘→ 和 ⌃⇧⌘← |
| 摺疊、展開、全部摺疊、全部展開 | ⌥⌘←, ⌥⌘→, ⇧⌥⌘←, ⇧⌥⌘→ |
| 自動換行、檢閱器 | ⌥Z, ⌥⌘I |
| 自動完成、懸停資訊、前往定義 | ⌥Esc, ⌃⌘I, ⌃⌘J |
| 參照、呼叫階層、重新命名 | ⌃⇧⌘F, ⌃⇧⌘H, ⌃⌘E |
| 檔案中的符號、專案中的符號 | ⇧⌘O, ⌥⌘O |
| 快速修正、格式化 | ⌥⌘A, ⌥⇧F |
| 下一個和上一個問題 | ⌘' 和 ⇧⌘' |
| Markdown 預覽、貼上為純文字 | ⇧⌘V, ⌥⇧⌘V |
| 粗體、斜體、刪除線、程式碼、連結 | ⌘B, ⌘I, ⇧⌘X, ⌥⇧⌘C, ⇧⌘K |
| 標題 1 至 3 | ⌥⌘1 至 ⌥⌘3 |
| 新增終端機、清除終端機 | ⌃\`, ⌘K |
| 在終端機中：尋找、尋找下一個、尋找上一個 | ⌘F, ⌘G, ⇧⌘G |
| 在終端機中：上一個和下一個提示符號、上一個和下一個書籤、設定或移除書籤 | ⌘↑ 和 ⌘↓, ⇧⌘↑ 和 ⇧⌘↓, ⇧⌘M |
| 在終端機中：選取區塊、拷貝輸出、儲存輸出、收合區塊 | ⇧⌘A, ⌥⌘C, ⌥⌘S, ⇧⌘↩ |
| 在終端機中：輸入欄位、使用鍵盤選取、拷貝並保留格式 | ⌘I, ⇧⌘C, ⇧⌥⌘C |
| 聚焦代理程式的訊息欄位、評論計畫 | ⌘Esc, ⌥⌘K |
| 網址欄位、重新載入、上一頁、下一頁（瀏覽器） | ⌘L, ⌘R, ⌘[, ⌘] |
| 開始或停止聽寫 | ⌃⌥D |
| 中斷點、開啟或關閉所有中斷點 | ⌘\\, ⌘Y |
| 執行插入點的測試、再次執行上次的測試 | ⌃⌥⌘U, ⌃⌥⌘G |
| 繼續、步過、步入、步出、停止 | ⌃⌘Y, F6, F7, F8, ⌘. |
| 設定 | ⌘, |

App 資料檔案夾中的 `keybindings.json`（請參閱[資料存放位置](#資料存放位置)）可以更改其中任何一個快速鍵。

## 隱私權與安全性

- **沒有遙測，** 沒有分析，也不會向任何地方傳送當機報告。錯誤會寫入系統記錄（「主控台」App 中，位於 App 名稱下），並寫入記錄檔案夾中的 `app.log`（請參閱[資料存放位置](#資料存放位置)），你可以自行將其附加到錯誤報告中。
- **錄製代理程式流量**（用於錯誤報告）預設關閉。`defaults write local.agentide RecordAgentTraffic -bool true` 會為此後啟動的每個 Claude 工作階段開啟錄製，`defaults delete local.agentide RecordAgentTraffic` 會再次關閉。每個工作階段與 CLI 的交換內容會寫入各自的檔案，最大 50 MB，7 天後刪除。檔案包含你的提示詞、程式碼和檔案內容，除非你自己傳送，否則絕不會離開 Mac。
- **只為你啟動的項目使用網路：** 你使用的代理程式，各自與自己的服務溝通，以及你加入的訂閱的限制；遠端工作區的 SSH 連線；在你將 Mac 連接到 iPhone App 後，你的 Apple 帳號的私人 iCloud 資料庫；Software Factory 推送、拉取請求或合併請求以及 Issue 留言的主機；你要求時的 ACP 登錄庫，以及代理程式、語言伺服器、除錯轉接器和聽寫模型的下載；你登入的 CI 主機；你選擇後來自 Copilot 的編輯預測；內建代理程式的供應商；你選擇後的線上轉錄；你在瀏覽器標籤頁中打開的網頁；以及你允許後的更新檢查。
- **程式碼離開 Mac**，只會發生在你為此選擇了服務的地方：代理程式、Copilot 的預測、由 AI 撰寫的提交訊息。用於撰寫提交訊息的差異，只有在 gitleaks 未在其中找到機密資訊後才會送出。
- **金鑰和 Token** 保存在 macOS 鑰匙圈中，絕不會寫入設定檔。其他 App 的金鑰（例如 Lowspeak 的金鑰）只有在你同意時才會讀取，而且只讀取一次。
- **固定版本的下載項目。** Dango 安裝的代理程式、語言伺服器和除錯轉接器都固定在經過測試的版本，並以其核對碼驗證。
- **程式碼簽署** 使用 Hardened Runtime；更新只有帶有 App 自己的簽名才會安裝。

## 資料存放位置

`<id>` 是套件識別碼，正式版為 `local.agentide`（除錯版為 `local.agentide.debug`）。它不包含顯示名稱，因此重新命名後所有資料都會保留。

| 位置 | 內容 |
|---|---|
| `~/Library/Application Support/<id>/` | `settings.json`、`state.json`、`keybindings.json`、`trust.json`、`terminal-history.sqlite`（終端機的指令歷史記錄）；`threads/`（AI 面板的列表）、`agent-threads/`（內建代理程式的對話）、`layouts/`（每個專案的標籤頁）、`recovery/`（當機後未儲存的編輯器）、`checkpoints/`（用於沒有 Git 的檔案夾）、`worktrees/`、`agents/` 和 `tools/`（已安裝的代理程式、語言伺服器和除錯轉接器）、`task-output/`、`leitstand/`（Software Factory 的工單、草稿和記錄）、`claude-accounts/` 和 `codex-accounts/`（其他訂閱）、`companion/`（iPhone 連線） |
| `~/Library/Caches/<id>/` | 貼上的影像、Shell 整合腳本、ACP 登錄庫；可以刪除。`remote/` 存放遠端工作區的副本，Dango 會重新擷取它們 |
| `~/Library/Logs/<id>/` | `app.log`（附帶時間的錯誤，達到 1 MB 時重新開始，上一個保留為 `app.log.1`）、`agent-traffic/`（錄製的代理程式工作階段，僅在錄製開啟時）和 `dictation/`（聽寫的記錄檔） |
| `~/Library/Application Support/Lowspeak` 和 `FluidAudio` | 本機聽寫模型，與 Lowspeak 共用 |
| `~/Library/WebKit/<id>/` | 瀏覽器標籤頁的 Cookie 和網站資料 |
| `<project>/.dango/settings.json` | 專案自己的設定 |
| `<project>/.dango/factory.toml` | 專案的 Software Factory 設定，以及位於 `.dango/factory/` 中的提示詞範本 |
| 專案的 Git 儲存庫 | 檢查點，以 `refs/ide-checkpoints/` 下的提交形式保存；一般的推送或擷取永遠不會帶上它們 |
| 鑰匙圈，服務 `<id>` | 內建代理程式、帳號和聽寫的 API 金鑰、CI Token |
| 你的私人 iCloud 資料庫，容器 `iCloud.app.dango` | 在 Mac 已連接時，iPhone App 顯示的內容和它傳送的指令；關閉連線會刪除該 Mac 的項目 |
| `~/.local/bin/dango` | 終端機指令（如果你安裝了它） |

Claude 會將自己的工作階段保存在 `~/.claude/projects` 下；Dango 會讀取它們以繼續工作階段，但不會變更它們。

## 已知限制

- **App 本身沒有 App Sandbox**，因為終端機、Git、語言伺服器和代理程式都會繼承它；檔案夾必須先受到信任，其設定的任何項目才會執行。Antigravity 和 OpenCode 沒有 Dango 可以開啟的沙盒。
- **遠端工作區** 不提供 Software Factory、內建代理程式、對話的工作樹，也不提供靜態頁面的即時預覽。
- **Software Factory** 只在這部 Mac 上執行，其工作樹位於 App 的資料檔案夾中。
- **iPhone App** 尚未上架 App Store，需要 Mac 保持喚醒且 Dango 正在執行，而且沒有小工具，也無法逐鍵輸入到終端機。
- **Claude 的用量數據和上下文明細** 依賴其協定中標示為實驗性的部分，缺少這些部分時會隱藏。
- **回溯對話內容** 適用於 Claude、Codex 和 OpenCode；對於其他代理程式，只會回溯程式碼。
- **透過瀏覽器登入 CI** 的功能已關閉；請使用 `gh`、`glab`、Token 或環境變數。
- **不提供 Gemini CLI：** Google 已停止以個人帳號登入，並引導使用者改用 Antigravity。先前的 Gemini 對話仍可閱讀。

## 從原始碼建置

你需要：

- macOS 14 或以上版本，並安裝 Xcode Command Line Tools（`xcode-select --install`）；只有 iPhone App 和 `make icon` 需要 Xcode 本身。
- `rust-toolchain.toml` 所指定的 Rust。Homebrew 的 `rust` 只為這部 Mac 的處理器建置；為兩種處理器建置正式版以及 iPhone App 需要 rustup，它會安裝該檔案所指定的目標。
- [splat](https://github.com/sventmueller/splat) 和 [lowspeak](https://github.com/sventmueller/lowspeak) 的檢出副本，放在本儲存庫旁邊（`../splat`、`../lowspeak`），各自位於自己的 `main` 分支；工作區依路徑從它們引入 crate。
- 不需要在本儲存庫旁邊檢出 [tapa](https://github.com/sventmueller/tapa)（`../tapa`）；如果有，`make check` 也會檢查 Tapa 是否仍能以兩個 App 共用的 crate 建置。
- cmake，用於每個包含聽寫的建置（`make run`、`make build`、`make release`），以建置 whisper.cpp。`make check` 不需要它。

| 指令 | 作用 |
|---|---|
| `make run` | 建置使用開發環境 iCloud 的除錯版 App（`target/debug/Dango Debug.app`）並打開它；這需要團隊的 Apple Development 憑證，若要建置不含 iCloud 的除錯版 App，請使用 `cargo xtask run` |
| `cargo xtask companion` | 建置 iPhone App 並在 iPhone 模擬器中啟動它；`--device` 會將它安裝到你的 iPhone（請參閱[將 App 安裝到你的 iPhone](#將-app-安裝到你的-iphone)），`--check` 會對它執行 clippy |
| `make build` | 建置正式版 App（`target/release/Dango.app`），以首次建置時在登入鑰匙圈中建立的本機憑證簽署；保持 `Cargo.toml` 不變 |
| `make lint` | 格式化和 clippy；有警告即失敗 |
| `make check` | 先 `lint`，然後執行已變更的 crate 及依賴它們的 crate 的測試（`ALL=1`：所有測試）；不需要鑰匙圈、視窗或網路 |
| `make test` | 先 `check`，然後在真正的 App 中執行自我測試 `probe` 和輔助使用稽核，分別以由左至右和由右至左進行 |
| `make perf` | 在正式版建置中檢查時間預算；只有在 Mac 沒有其他負載時才有意義 |
| `make release` | 將正式版演練到 `target/release-dry-run/`，以本機憑證簽署；不向任何地方傳送任何東西 |
| `make release-notarized` | 先 `check`，然後將正式版本身發布到 `dist/`：Developer ID 簽名、公證、以 App 自己的金鑰簽署的更新來源；保持 `Cargo.toml` 不變 |
| `make deploy` | 在乾淨的 `main` 上，無論有無 CI 印章：公證下一個版本，將其提交到 `Cargo.toml` 和鎖定檔中，上傳發布檔案，推送程式碼和版本標籤（若有綠色 CI 印章則一併推送），然後自行發布該版本 |

除錯版和正式版是兩個獨立的 App，各有自己的設定和資料。建置、測試、自我測試、發布以及程式碼依循的規則見 [docs/development.md](../../../docs/development.md)，其背後的決策見 [docs/plan.md](../../../docs/plan.md)。版本說明是 [RELEASE_NOTES.md](../../../RELEASE_NOTES.md)，其譯文與每份 README 一起放在 `assets/readme/<language>/` 中。

## 授權條款

Dango 採用以下任一授權條款：

- Apache License, Version 2.0（[LICENSE-APACHE](../../../LICENSE-APACHE)）
- MIT License（[LICENSE-MIT](../../../LICENSE-MIT)）

由你選擇。

除非你另有明確聲明，否則依 Apache-2.0 授權條款所定義，你有意提交以納入 Dango 的任何貢獻，都將採用如上的雙重授權，不附加任何其他條款或條件。
