//! Self-contained loopback HTML setup page opened inside the target browser profile.

use std::path::Path;

use crate::model::Browser;

use super::{percent_encode, ProfileBridgeProbe, ProfileExtensionState};

/// Data rendered into the loopback setup helper page served inside the target browser.
#[derive(Debug, Clone)]
pub struct SetupPageModel<'a> {
    pub account_id: &'a str,
    pub account_label: &'a str,
    pub browser: Browser,
    pub extension_dir: &'a Path,
    pub setup_token: &'a str,
    pub lang: &'a str,
    pub connected: bool,
    pub outdated: bool,
    pub probe: ProfileBridgeProbe,
}

fn escape_html(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

struct SetupCopy {
    page_title: &'static str,
    waiting_title: &'static str,
    waiting_sub: &'static str,
    connected_title: &'static str,
    connected_sub: &'static str,
    disabled_hint: &'static str,
    step1_title: &'static str,
    step1_dev_done: &'static str,
    step1_dev_chrome: &'static str,
    step1_dev_edge: &'static str,
    copy_ext_url: &'static str,
    copied_url_hint: &'static str,
    step2_title: &'static str,
    step2_chrome: &'static str,
    step2_edge: &'static str,
    open_folder: &'static str,
    copy_path: &'static str,
    copied: &'static str,
    opened: &'static str,
    auto_note: &'static str,
    outdated_title: &'static str,
    outdated_sub: &'static str,
    outdated_step: &'static str,
}

fn setup_copy(lang: &str) -> SetupCopy {
    let is_mac = cfg!(target_os = "macos");
    match lang {
        "en" => SetupCopy {
            page_title: "MarkBay · Connect Live Sync",
            waiting_title: "Almost ready — 2 quick steps in this profile",
            waiting_sub: "MarkBay already opened the right browser profile and highlighted the plugin folder for you.",
            connected_title: "Live sync connected!",
            connected_sub: "You can close this tab and return to MarkBay. Future updates reload automatically.",
            disabled_hint: "The plugin is already installed in this profile, just turned off. Open the extensions page and toggle MarkBay ON.",
            step1_title: "Open Extensions & turn on Developer mode",
            step1_dev_done: "Developer mode is already ON in this profile — just open the extensions page.",
            step1_dev_chrome: "Open the extensions page and switch on “Developer mode” at the top-right (first time only).",
            step1_dev_edge: "Open the extensions page and switch on “Developer mode” at the bottom-left (first time only).",
            copy_ext_url: "Copy extensions URL",
            copied_url_hint: if is_mac { "Copied! Press ⌘L → ⌘V → Enter" } else { "Copied! Press Ctrl+L → Ctrl+V → Enter" },
            step2_title: "Load the MarkBay-Bridge folder",
            step2_chrome: if is_mac {
                "Drag the highlighted MarkBay-Bridge folder from Finder onto the extensions page (or click Load unpacked → ⌘⇧G → ⌘V → Enter)."
            } else {
                "Drag the highlighted MarkBay-Bridge folder onto the extensions page (or click Load unpacked and paste the copied path)."
            },
            step2_edge: if is_mac {
                "Click “Load unpacked”, press ⌘⇧G → ⌘V → Enter to jump straight to MarkBay-Bridge, then click Select."
            } else {
                "Click “Load unpacked”, paste the copied folder path, press Enter, and select MarkBay-Bridge."
            },
            open_folder: "Show plugin folder",
            copy_path: "Copy folder path",
            copied: "Copied!",
            opened: "Folder shown",
            auto_note: "This page updates automatically as soon as the plugin connects.",
            outdated_title: "Sync plugin needs a reload",
            outdated_sub: "The browser is still running an older MarkBay sync extension. Reload it once to restore automatic updates.",
            outdated_step: "Copy the extensions URL below and open it, find MarkBay, then click its Reload button (↻). You can also restart the browser.",
        },
        "fr" => SetupCopy {
            page_title: "MarkBay · Connexion directe",
            waiting_title: "Presque prêt — 2 étapes simples dans ce profil",
            waiting_sub: "MarkBay a ouvert le bon profil et sélectionné le dossier de l'extension.",
            connected_title: "Synchronisation en direct connectée !",
            connected_sub: "Vous pouvez fermer cet onglet et revenir dans MarkBay.",
            disabled_hint: "L'extension est déjà installée mais désactivée. Ouvrez la page des extensions et réactivez MarkBay.",
            step1_title: "Ouvrir les extensions et activer le mode développeur",
            step1_dev_done: "Le mode développeur est déjà activé — ouvrez simplement la page des extensions.",
            step1_dev_chrome: "Ouvrez la page des extensions puis activez « Mode développeur » en haut à droite.",
            step1_dev_edge: "Ouvrez la page des extensions puis activez « Mode développeur » en bas à gauche.",
            copy_ext_url: "Copier l'adresse des extensions",
            copied_url_hint: if is_mac { "Copié ! Appuyez sur ⌘L → ⌘V → Entrée" } else { "Copié ! Appuyez sur Ctrl+L → Ctrl+V → Entrée" },
            step2_title: "Charger le dossier MarkBay-Bridge",
            step2_chrome: "Glissez le dossier MarkBay-Bridge sur la page des extensions (ou cliquez sur Charger l'extension non empaquetée).",
            step2_edge: "Cliquez sur « Charger l'extension décompressée » puis collez le chemin copié.",
            open_folder: "Afficher le dossier",
            copy_path: "Copier le chemin",
            copied: "Copié !",
            opened: "Dossier ouvert",
            auto_note: "Cette page se met à jour automatiquement dès la connexion.",
            outdated_title: "Le plugin de synchro doit être rechargé",
            outdated_sub: "Le navigateur exécute encore une ancienne version de l’extension MarkBay. Rechargez-la une fois pour réactiver les mises à jour automatiques.",
            outdated_step: "Copiez l’adresse des extensions ci-dessous et ouvrez-la, trouvez MarkBay puis cliquez sur Recharger (↻). Vous pouvez aussi redémarrer le navigateur.",
        },
        "ru" => SetupCopy {
            page_title: "MarkBay · Подключение синхронизации",
            waiting_title: "Почти готово — 2 простых шага в этом профиле",
            waiting_sub: "MarkBay уже открыл нужный профиль браузера и показал папку расширения.",
            connected_title: "Живая синхронизация подключена!",
            connected_sub: "Можно закрыть эту вкладку и вернуться в MarkBay.",
            disabled_hint: "Расширение уже установлено, но выключено. Откройте страницу расширений и включите MarkBay.",
            step1_title: "Откройте расширения и включите режим разработчика",
            step1_dev_done: "Режим разработчика уже включён — просто откройте страницу расширений.",
            step1_dev_chrome: "Откройте страницу расширений и включите «Режим разработчика» справа сверху.",
            step1_dev_edge: "Откройте страницу расширений и включите «Режим разработчика» слева снизу.",
            copy_ext_url: "Копировать адрес расширений",
            copied_url_hint: if is_mac { "Скопировано! Нажмите ⌘L → ⌘V → Enter" } else { "Скопировано! Нажмите Ctrl+L → Ctrl+V → Enter" },
            step2_title: "Загрузите папку MarkBay-Bridge",
            step2_chrome: "Перетащите папку MarkBay-Bridge на страницу расширений (или нажмите «Загрузить распакованное расширение»).",
            step2_edge: "Нажмите «Загрузить распакованное расширение» и вставьте скопированный путь.",
            open_folder: "Показать папку",
            copy_path: "Копировать путь",
            copied: "Скопировано!",
            opened: "Папка открыта",
            auto_note: "Страница обновится автоматически сразу после подключения.",
            outdated_title: "Расширение синхронизации нужно перезагрузить",
            outdated_sub: "В браузере всё ещё работает старая версия расширения MarkBay. Перезагрузите его один раз, чтобы вернуть автообновление.",
            outdated_step: "Скопируйте адрес страницы расширений ниже и откройте его, найдите MarkBay и нажмите кнопку «Обновить» (↻). Также можно перезапустить браузер.",
        },
        "ja" => SetupCopy {
            page_title: "MarkBay · リアルタイム同期セットアップ",
            waiting_title: "あと2ステップで完了します（このプロファイル用）",
            waiting_sub: "対象プロファイルとプラグインフォルダを自動で開きました。",
            connected_title: "接続が完了しました！",
            connected_sub: "このタブを閉じて MarkBay に戻れます。今後の更新は自動で反映されます。",
            disabled_hint: "拡張機能は既にインストールされていますがオフになっています。拡張機能ページでオンにしてください。",
            step1_title: "拡張機能ページを開き、デベロッパーモードをオン",
            step1_dev_done: "デベロッパーモードは既にオンです。拡張機能ページを開くだけでOKです。",
            step1_dev_chrome: "拡張機能ページを開き、右上の「デベロッパーモード」をオンにします（初回のみ）。",
            step1_dev_edge: "拡張機能ページを開き、左下の「開発者モード」をオンにします（初回のみ）。",
            copy_ext_url: "拡張機能URLをコピー",
            copied_url_hint: if is_mac { "コピー完了！ ⌘L → ⌘V → Enter で開きます" } else { "コピー完了！ Ctrl+L → Ctrl+V → Enter で開きます" },
            step2_title: "MarkBay-Bridge フォルダを読み込む",
            step2_chrome: "表示された MarkBay-Bridge フォルダを拡張機能ページへドラッグ＆ドロップ（または「パッケージ化されていない拡張機能を読み込む」から選択）。",
            step2_edge: "「展開して読み込み」を押し、コピー済みのパスを貼り付けて MarkBay-Bridge を選択します。",
            open_folder: "フォルダを表示",
            copy_path: "パスをコピー",
            copied: "コピーしました",
            opened: "表示しました",
            auto_note: "接続されるとこの画面が自動で切り替わります。",
            outdated_title: "同期プラグインの再読み込みが必要です",
            outdated_sub: "ブラウザで古い MarkBay 同期拡張が動作しています。一度再読み込みすると自動更新が再開します。",
            outdated_step: "下のボタンで拡張機能ページの URL をコピーして開き、MarkBay のカードにある更新ボタン（↻）を押してください。ブラウザの再起動でも構いません。",
        },
        _ => SetupCopy {
            page_title: "MarkBay · 一键安装同步插件",
            waiting_title: "只需 2 步即可完成安装",
            waiting_sub: "MarkBay 已为您自动定位到当前浏览器账号，并准备好了插件文件夹。",
            connected_title: "插件已自动连接成功！",
            connected_sub: "现在可以关闭此页面，回到 MarkBay 使用实时同步。以后升级也会自动刷新，无需再次安装。",
            disabled_hint: "该账号已经安装过插件，只是被暂时关闭了。打开扩展页把 MarkBay 开关打开即可自动连接。",
            step1_title: "打开扩展页并开启开发者模式",
            step1_dev_done: "已检测到本账号开启了开发者模式，直接打开扩展页即可。",
            step1_dev_chrome: "点下方按钮复制地址后在地址栏粘贴回车，打开右上角「开发者模式」开关（仅首次需要）。",
            step1_dev_edge: "点下方按钮复制地址后在地址栏粘贴回车，打开左下角「开发人员模式」开关（仅首次需要）。",
            copy_ext_url: "一键复制扩展页地址",
            copied_url_hint: if is_mac { "已复制！按 ⌘L → ⌘V → 回车 即可打开" } else { "已复制！按 Ctrl+L → Ctrl+V → 回车 即可打开" },
            step2_title: "拖入或选择 MarkBay-Bridge 文件夹",
            step2_chrome: if is_mac {
                "把弹出的 MarkBay-Bridge 文件夹直接拖进扩展页即可完成（或点「加载已解压的扩展程序」后按 ⌘⇧G → ⌘V → 回车）。"
            } else {
                "把弹出的 MarkBay-Bridge 文件夹直接拖进扩展页即可完成（或点「加载已解压的扩展程序」后粘贴路径）。"
            },
            step2_edge: if is_mac {
                "点「加载解压缩的扩展」，按 ⌘⇧G → ⌘V → 回车 即可直达 MarkBay-Bridge 文件夹并点「选择」。"
            } else {
                "点「加载解压缩的扩展」，粘贴已复制的路径并回车，选择 MarkBay-Bridge 文件夹即可。"
            },
            open_folder: "打开插件文件夹",
            copy_path: "复制文件夹路径",
            copied: "已复制",
            opened: "已弹出文件夹",
            auto_note: "安装完成后此页面和 MarkBay 会自动识别并亮绿灯。",
            outdated_title: "同步插件版本过旧",
            outdated_sub: "检测到浏览器里仍在运行旧版 MarkBay 同步扩展。重载一次后即可恢复自动升级。",
            outdated_step: "点击下方按钮复制扩展页地址并在地址栏打开，在扩展页中找到 MarkBay，点击卡片右下角的刷新按钮（↻）重载插件；也可直接重启浏览器。",
        },
    }
}

/// Render the self-contained HTML setup assistant opened inside the target browser profile.
pub fn render_setup_page(model: &SetupPageModel<'_>) -> String {
    let copy = setup_copy(model.lang);
    let ext_url = match model.browser {
        Browser::Chrome => "chrome://extensions",
        Browser::Edge => "edge://extensions",
    };
    let dev_desc = if model.probe.developer_mode {
        copy.step1_dev_done
    } else if model.browser == Browser::Chrome {
        copy.step1_dev_chrome
    } else {
        copy.step1_dev_edge
    };
    let step2_desc = match model.browser {
        Browser::Chrome => copy.step2_chrome,
        Browser::Edge => copy.step2_edge,
    };
    let path_str = model.extension_dir.display().to_string();
    let status_url = format!(
        "/setup/status?t={}&a={}",
        percent_encode(model.setup_token),
        percent_encode(model.account_id),
    );
    let reveal_url = format!("/setup/reveal?t={}", percent_encode(model.setup_token));

    let cfg_json = serde_json::json!({
        "statusUrl": status_url,
        "revealUrl": reveal_url,
        "extUrl": ext_url,
        "extPath": path_str,
        "connectedTitle": copy.connected_title,
        "connectedSub": copy.connected_sub,
        "waitingTitle": copy.waiting_title,
        "waitingSub": copy.waiting_sub,
        "disabledHint": copy.disabled_hint,
        "devDone": copy.step1_dev_done,
        "copiedUrlHint": copy.copied_url_hint,
        "copied": copy.copied,
        "opened": copy.opened,
        "outdatedTitle": copy.outdated_title,
        "outdatedSub": copy.outdated_sub,
        "initialConnected": model.connected,
        "initialOutdated": model.outdated,
        "initialDisabled": model.probe.extension == ProfileExtensionState::Disabled,
        "initialDevMode": model.probe.developer_mode,
    })
    .to_string()
    .replace('<', "\\u003c");

    format!(
        r#"<!doctype html>
<html lang="{lang}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>{page_title}</title>
<style>
:root{{--bg:#f4f7f8;--card:#ffffff;--ink:#0f172a;--muted:#475569;--border:#dbe4e8;--accent:#0d9488;--accent-bg:#ecfdf5;--accent-bd:#99f6e4;--ok:#059669;--ok-bg:#ecfdf5;--ok-bd:#a7f3d0;--warn:#b45309;--warn-bg:#fffbeb;--warn-bd:#fde68a;}}
@media(prefers-color-scheme:dark){{:root{{--bg:#0b1116;--card:#121b22;--ink:#f1f5f9;--muted:#94a3b8;--border:#22303c;--accent:#2dd4bf;--accent-bg:#0d2c2a;--accent-bd:#115e59;--ok:#34d399;--ok-bg:#0a2a20;--ok-bd:#065f46;--warn:#fbbf24;--warn-bg:#2a1f0a;--warn-bd:#78350f;}}}}
*{{box-sizing:border-box}}body{{margin:0;min-height:100vh;display:grid;place-items:center;padding:24px;background:var(--bg);color:var(--ink);font:14px/1.6 -apple-system,BlinkMacSystemFont,"Segoe UI",Roboto,sans-serif}}
.wrap{{width:100%;max-width:600px;background:var(--card);border:1px solid var(--border);border-radius:18px;padding:26px 28px;box-shadow:0 16px 40px rgba(15,23,42,.08)}}
.top{{display:flex;align-items:center;gap:12px;margin-bottom:18px}}
.mark{{width:38px;height:38px;border-radius:11px;background:linear-gradient(135deg,#14b8a6,#0f766e);color:#fff;font-weight:800;font-size:18px;display:grid;place-items:center;flex:0 0 auto}}
.acct{{font-size:12px;font-weight:600;color:var(--accent);background:var(--accent-bg);border:1px solid var(--accent-bd);padding:3px 10px;border-radius:999px;margin-left:auto}}
h1{{margin:0 0 6px;font-size:20px;line-height:1.3}}.sub{{margin:0 0 18px;color:var(--muted);font-size:13.5px}}
.banner{{display:flex;align-items:center;gap:10px;padding:12px 14px;border-radius:12px;border:1px solid var(--accent-bd);background:var(--accent-bg);margin-bottom:18px;font-weight:600;font-size:13.5px}}
.banner.ok{{border-color:var(--ok-bd);background:var(--ok-bg);color:var(--ok)}}
.banner.warn{{border-color:var(--warn-bd);background:var(--warn-bg);color:var(--warn)}}
.dot{{width:10px;height:10px;border-radius:50%;background:var(--accent);flex:0 0 auto;animation:pulse 1.4s infinite}}
.banner.ok .dot{{background:var(--ok);animation:none}}
@keyframes pulse{{0%,100%{{opacity:1;transform:scale(1)}}50%{{opacity:.35;transform:scale(.85)}}}}
.steps{{display:flex;flex-direction:column;gap:12px}}.step{{padding:14px 16px;border-radius:13px;border:1px solid var(--border)}}
.step.done{{border-color:var(--ok-bd);background:var(--ok-bg)}}
.step-head{{display:flex;align-items:center;gap:9px;font-weight:700;font-size:14.5px;margin-bottom:6px}}
.num{{width:22px;height:22px;border-radius:50%;background:var(--accent);color:#fff;font-size:12px;display:grid;place-items:center;flex:0 0 auto}}
.step.done .num{{background:var(--ok)}}
.step p{{margin:0 0 10px;color:var(--muted);font-size:13px}}
.outdated{{padding:14px 16px;border-radius:13px;border:1px solid var(--warn-bd);background:var(--warn-bg)}}
.outdated p{{margin:0 0 10px;color:var(--warn);font-size:13px}}
.actions{{display:flex;flex-wrap:wrap;gap:8px;align-items:center}}
button{{cursor:pointer;border-radius:9px;padding:8px 14px;font:600 13px/1.2 inherit;border:1px solid var(--border);background:var(--card);color:var(--ink);transition:transform .08s,opacity .12s}}
button:active{{transform:scale(.98)}}button.primary{{background:var(--accent);border-color:var(--accent);color:#fff}}
.hint{{font-size:12.5px;font-weight:600;color:var(--ok)}}.code{{display:inline-block;padding:2px 7px;border-radius:6px;background:var(--bg);border:1px solid var(--border);font:600 12px ui-monospace,SFMono-Regular,Menlo,monospace}}
.foot{{margin-top:16px;font-size:12px;color:var(--muted);text-align:center}}.hidden{{display:none}}
</style>
</head>
<body>
<main class="wrap">
  <div class="top">
    <div class="mark">M</div>
    <strong>MarkBay</strong>
    <span class="acct">{browser_label} · {account_label}</span>
  </div>
  <h1 id="headline">{waiting_title}</h1>
  <p class="sub" id="subline">{waiting_sub}</p>
  <div class="banner" id="banner"><span class="dot"></span><span id="banner-text">{auto_note}</span></div>
  <div class="steps" id="steps">
    <section class="step" id="step1">
      <div class="step-head"><span class="num" id="num1">1</span><span>{step1_title}</span></div>
      <p id="step1-desc">{dev_desc}</p>
      <div class="actions">
        <button class="primary" id="btn-url" type="button">{copy_ext_url} (<span class="code">{ext_url}</span>)</button>
        <span class="hint" id="url-hint"></span>
      </div>
    </section>
    <section class="step" id="step2">
      <div class="step-head"><span class="num">2</span><span>{step2_title}</span></div>
      <p>{step2_desc}</p>
      <div class="actions">
        <button class="primary" id="btn-folder" type="button">{open_folder}</button>
        <button id="btn-path" type="button">{copy_path}</button>
        <span class="hint" id="path-hint"></span>
      </div>
    </section>
  </div>
  <section class="outdated hidden" id="outdated-panel">
    <p id="outdated-desc">{outdated_step}</p>
    <div class="actions">
      <button class="primary" id="btn-url-reload" type="button">{copy_ext_url} (<span class="code">{ext_url}</span>)</button>
      <span class="hint" id="url-hint-reload"></span>
    </div>
  </section>
  <div class="foot" id="foot">{auto_note}</div>
</main>
<script>
const C={cfg_json};
async function copyText(text){{try{{await navigator.clipboard.writeText(text);return true;}}catch{{const a=document.createElement('textarea');a.value=text;a.style.position='fixed';a.style.opacity='0';document.body.appendChild(a);a.select();const ok=document.execCommand('copy');a.remove();return ok;}}}}
document.getElementById('btn-url').onclick=async()=>{{if(await copyText(C.extUrl))document.getElementById('url-hint').textContent=C.copiedUrlHint;}};
document.getElementById('btn-url-reload').onclick=async()=>{{if(await copyText(C.extUrl))document.getElementById('url-hint-reload').textContent=C.copiedUrlHint;}};
document.getElementById('btn-path').onclick=async()=>{{if(await copyText(C.extPath))document.getElementById('path-hint').textContent=C.copied;}};
document.getElementById('btn-folder').onclick=async()=>{{try{{const r=await fetch(C.revealUrl,{{method:'POST'}});if(r.ok)document.getElementById('path-hint').textContent=C.opened;}}catch{{}}}};
let pollTimer=null;
let pollingStopped=false;
function stopPolling(){{pollingStopped=true;if(pollTimer!==null){{clearTimeout(pollTimer);pollTimer=null;}}}}
function schedulePoll(){{
  if(pollingStopped||document.hidden||pollTimer!==null)return;
  pollTimer=setTimeout(pollStatus,900);
}}
async function pollStatus(){{
  pollTimer=null;
  if(pollingStopped||document.hidden)return;
  try{{const r=await fetch(C.statusUrl,{{cache:'no-store'}});if(r.ok)applyState(await r.json());}}catch{{}}
  schedulePoll();
}}
function applyState(st){{
  const banner=document.getElementById('banner');
  const bText=document.getElementById('banner-text');
  const steps=document.getElementById('steps');
  const outdated=document.getElementById('outdated-panel');
  const step1=document.getElementById('step1');
  const step2=document.getElementById('step2');
  if(st.connected){{
    document.getElementById('headline').textContent=C.connectedTitle;
    document.getElementById('subline').textContent=C.connectedSub;
    banner.className='banner ok';
    bText.textContent=C.connectedTitle;
    steps.classList.add('hidden');
    outdated.classList.add('hidden');
    stopPolling();
    return;
  }}
  if(st.outdated){{
    document.getElementById('headline').textContent=C.outdatedTitle;
    document.getElementById('subline').textContent=C.outdatedSub;
    banner.className='banner warn';
    bText.textContent=C.outdatedTitle;
    steps.classList.add('hidden');
    outdated.classList.remove('hidden');
    return;
  }}
  outdated.classList.add('hidden');
  steps.classList.remove('hidden');
  if(st.installed==='disabled'){{
    banner.className='banner warn';
    bText.textContent=C.disabledHint;
    step2.classList.add('hidden');
  }}else{{
    banner.className='banner';
    step2.classList.remove('hidden');
  }}
  if(st.developerMode){{
    step1.classList.add('done');
    document.getElementById('num1').textContent='✓';
    document.getElementById('step1-desc').textContent=C.devDone;
  }}
}}
applyState({{connected:C.initialConnected,outdated:C.initialOutdated,installed:C.initialDisabled?'disabled':'not_installed',developerMode:C.initialDevMode}});
document.addEventListener('visibilitychange',()=>{{if(!document.hidden)schedulePoll();}});
schedulePoll();
</script>
</body>
</html>"#,
        lang = escape_html(model.lang),
        page_title = escape_html(copy.page_title),
        browser_label = escape_html(model.browser.label()),
        account_label = escape_html(model.account_label),
        waiting_title = escape_html(copy.waiting_title),
        waiting_sub = escape_html(copy.waiting_sub),
        auto_note = escape_html(copy.auto_note),
        outdated_step = escape_html(copy.outdated_step),
        step1_title = escape_html(copy.step1_title),
        dev_desc = escape_html(dev_desc),
        copy_ext_url = escape_html(copy.copy_ext_url),
        ext_url = escape_html(ext_url),
        step2_title = escape_html(copy.step2_title),
        step2_desc = escape_html(step2_desc),
        open_folder = escape_html(copy.open_folder),
        copy_path = escape_html(copy.copy_path),
        cfg_json = cfg_json,
    )
}
