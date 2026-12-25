//! Lightweight compile-time localization for MarkBay (zh / en / fr / ru / ja).
//!
//! No external i18n crates are used. Every `Lang` variant is matched
//! exhaustively so missing translations are caught at compile time.

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Lang {
    #[default]
    Zh,
    En,
    Fr,
    Ru,
    Ja,
}

impl Lang {
    pub const ALL: [Lang; 5] = [Lang::Zh, Lang::En, Lang::Fr, Lang::Ru, Lang::Ja];

    pub fn from_code(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "zh" | "zh-cn" | "zh-hans" => Some(Lang::Zh),
            "en" => Some(Lang::En),
            "fr" => Some(Lang::Fr),
            "ru" => Some(Lang::Ru),
            "ja" | "jp" => Some(Lang::Ja),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Lang::Zh => "zh",
            Lang::En => "en",
            Lang::Fr => "fr",
            Lang::Ru => "ru",
            Lang::Ja => "ja",
        }
    }

    /// Compact pill code displayed in the top bar.
    pub fn short_label(self) -> &'static str {
        match self {
            Lang::Zh => "中",
            Lang::En => "EN",
            Lang::Fr => "FR",
            Lang::Ru => "RU",
            Lang::Ja => "日",
        }
    }

    /// Native display name shown in the language picker menu.
    pub fn native_name(self) -> &'static str {
        match self {
            Lang::Zh => "中文",
            Lang::En => "English",
            Lang::Fr => "Français",
            Lang::Ru => "Русский",
            Lang::Ja => "日本語",
        }
    }

    pub fn doc_title(self) -> &'static str {
        match self {
            Lang::Zh => "收藏夹工作台",
            Lang::En => "Bookmark Workbench",
            Lang::Fr => "Atelier de favoris",
            Lang::Ru => "Рабочий стол закладок",
            Lang::Ja => "ブックマークワークベンチ",
        }
    }

    pub fn save_btn_label(self, changed: usize, dirty: usize) -> String {
        if dirty == 0 {
            return tr(self).saved.to_string();
        }
        match self {
            Lang::Zh if changed > 1 => format!("保存 {changed} · {dirty}"),
            Lang::Zh => format!("保存 {dirty}"),
            Lang::En if changed > 1 => format!("Save {changed} · {dirty}"),
            Lang::En => format!("Save {dirty}"),
            Lang::Fr if changed > 1 => format!("Enreg. {changed} · {dirty}"),
            Lang::Fr => format!("Enreg. {dirty}"),
            Lang::Ru if changed > 1 => format!("Сохр. {changed} · {dirty}"),
            Lang::Ru => format!("Сохр. {dirty}"),
            Lang::Ja if changed > 1 => format!("保存 {changed} · {dirty}"),
            Lang::Ja => format!("保存 {dirty}"),
        }
    }

    pub fn save_btn_title(self, changed: usize, dirty: usize) -> String {
        if dirty == 0 {
            return tr(self).all_synced_hint.to_string();
        }
        match self {
            Lang::Zh => format!("预览更改并安全写回（涉及 {changed} 个账号，Ctrl+S）"),
            Lang::En => format!("Preview and safely write back ({changed} account(s), Ctrl+S)"),
            Lang::Fr => format!("Aperçu et écriture sécurisée ({changed} compte(s), Ctrl+S)"),
            Lang::Ru => format!("Просмотр и безопасная запись ({changed} акк., Ctrl+S)"),
            Lang::Ja => format!("変更を確認して安全に書き戻し（{changed} アカウント、Ctrl+S）"),
        }
    }

    pub fn undo_title(self, steps: usize) -> String {
        if steps == 0 {
            return format!("{} (Ctrl+Z)", tr(self).undo);
        }
        match self {
            Lang::Zh => format!("撤销 (Ctrl+Z) · {steps} 步"),
            Lang::En => format!("Undo (Ctrl+Z) · {steps}"),
            Lang::Fr => format!("Annuler (Ctrl+Z) · {steps}"),
            Lang::Ru => format!("Отменить (Ctrl+Z) · {steps}"),
            Lang::Ja => format!("元に戻す (Ctrl+Z) · {steps}"),
        }
    }

    pub fn redo_title(self, steps: usize) -> String {
        if steps == 0 {
            return format!("{} (Ctrl+Shift+Z)", tr(self).redo);
        }
        match self {
            Lang::Zh => format!("重做 (Ctrl+Shift+Z) · {steps} 步"),
            Lang::En => format!("Redo (Ctrl+Shift+Z) · {steps}"),
            Lang::Fr => format!("Rétablir (Ctrl+Shift+Z) · {steps}"),
            Lang::Ru => format!("Повторить (Ctrl+Shift+Z) · {steps}"),
            Lang::Ja => format!("やり直す (Ctrl+Shift+Z) · {steps}"),
        }
    }

    pub fn guard_pill_label(self, chrome: bool, edge: bool) -> &'static str {
        match (self, chrome, edge) {
            (Lang::Zh, true, true) => "Chrome / Edge 运行中",
            (Lang::Zh, true, false) => "Chrome 运行中",
            (Lang::Zh, false, true) => "Edge 运行中",
            (Lang::Zh, false, false) => "就绪",
            (Lang::En, true, true) => "Chrome / Edge on",
            (Lang::En, true, false) => "Chrome running",
            (Lang::En, false, true) => "Edge running",
            (Lang::En, false, false) => "Ready",
            (Lang::Fr, true, true) => "Chrome / Edge actifs",
            (Lang::Fr, true, false) => "Chrome actif",
            (Lang::Fr, false, true) => "Edge actif",
            (Lang::Fr, false, false) => "Prêt",
            (Lang::Ru, true, true) => "Chrome / Edge",
            (Lang::Ru, true, false) => "Chrome запущен",
            (Lang::Ru, false, true) => "Edge запущен",
            (Lang::Ru, false, false) => "Готов",
            (Lang::Ja, true, true) => "Chrome / Edge 起動中",
            (Lang::Ja, true, false) => "Chrome 起動中",
            (Lang::Ja, false, true) => "Edge 起動中",
            (Lang::Ja, false, false) => "準備完了",
        }
    }

    pub fn count_bookmarks(self, n: usize) -> String {
        match self {
            Lang::Zh => format!("{n} 条书签"),
            Lang::En => format!("{n} bookmarks"),
            Lang::Fr => format!("{n} favoris"),
            Lang::Ru => format!("{n} закладок"),
            Lang::Ja => format!("{n} 件のブックマーク"),
        }
    }

    pub fn count_folders(self, n: usize) -> String {
        match self {
            Lang::Zh => format!("{n} 个文件夹"),
            Lang::En => format!("{n} folders"),
            Lang::Fr => format!("{n} dossiers"),
            Lang::Ru => format!("{n} папок"),
            Lang::Ja => format!("{n} フォルダ"),
        }
    }

    pub fn count_items(self, n: usize) -> String {
        match self {
            Lang::Zh => format!("{n} 项"),
            Lang::En => format!("{n} items"),
            Lang::Fr => format!("{n} élém."),
            Lang::Ru => format!("{n} шт."),
            Lang::Ja => format!("{n} 件"),
        }
    }

    pub fn count_results(self, n: usize) -> String {
        match self {
            Lang::Zh => format!("{n} 条结果"),
            Lang::En => format!("{n} results"),
            Lang::Fr => format!("{n} résultats"),
            Lang::Ru => format!("{n} результ."),
            Lang::Ja => format!("{n} 件"),
        }
    }

    pub fn count_groups(self, n: usize) -> String {
        match self {
            Lang::Zh => format!("{n} 组"),
            Lang::En => format!("{n} groups"),
            Lang::Fr => format!("{n} groupes"),
            Lang::Ru => format!("{n} групп"),
            Lang::Ja => format!("{n} グループ"),
        }
    }

    pub fn count_copies(self, n: usize) -> String {
        match self {
            Lang::Zh => format!("{n} 份"),
            Lang::En => format!("{n} copies"),
            Lang::Fr => format!("{n} copies"),
            Lang::Ru => format!("{n} копий"),
            Lang::Ja => format!("{n} 件"),
        }
    }

    pub fn count_dirty(self, n: usize) -> String {
        match self {
            Lang::Zh => format!("本账号 {n} 项未保存"),
            Lang::En => format!("{n} unsaved here"),
            Lang::Fr => format!("{n} non enregistré(s)"),
            Lang::Ru => format!("Не сохранено: {n}"),
            Lang::Ja => format!("未保存 {n} 件"),
        }
    }

    pub fn selected_count(self, n: usize) -> String {
        match self {
            Lang::Zh => format!("已选 {n} 项"),
            Lang::En => format!("{n} selected"),
            Lang::Fr => format!("{n} sélectionné(s)"),
            Lang::Ru => format!("Выбрано: {n}"),
            Lang::Ja => format!("{n} 件選択"),
        }
    }

    pub fn selected_of_total(self, sel: usize, total: usize) -> String {
        match self {
            Lang::Zh => format!("已选中 {sel} / {total} 项"),
            Lang::En => format!("{sel} / {total} selected"),
            Lang::Fr => format!("{sel} / {total} sélectionné(s)"),
            Lang::Ru => format!("Выбрано {sel} из {total}"),
            Lang::Ja => format!("{sel} / {total} 件選択中"),
        }
    }

    pub fn search_title(self, q: &str) -> String {
        match self {
            Lang::Zh => format!("搜索 “{q}”"),
            Lang::En => format!("Search “{q}”"),
            Lang::Fr => format!("Recherche « {q} »"),
            Lang::Ru => format!("Поиск «{q}»"),
            Lang::Ja => format!("検索 “{q}”"),
        }
    }

    pub fn no_search_hit(self, q: &str) -> String {
        match self {
            Lang::Zh => format!("没有找到 “{q}”"),
            Lang::En => format!("No matches for “{q}”"),
            Lang::Fr => format!("Aucun résultat pour « {q} »"),
            Lang::Ru => format!("Ничего не найдено для «{q}»"),
            Lang::Ja => format!("“{q}” に一致する項目がありません"),
        }
    }

    pub fn select_dup_extras_btn(self, n: usize, all_sel: bool) -> String {
        match (self, all_sel) {
            (Lang::Zh, true) => format!("已勾选 {n} 条多余项"),
            (Lang::Zh, false) => format!("一键勾选 {n} 条多余项"),
            (Lang::En, true) => format!("{n} extras selected"),
            (Lang::En, false) => format!("Select {n} extras"),
            (Lang::Fr, true) => format!("{n} doublons cochés"),
            (Lang::Fr, false) => format!("Cocher {n} doublons"),
            (Lang::Ru, true) => format!("Выбрано лишних: {n}"),
            (Lang::Ru, false) => format!("Выбрать лишние ({n})"),
            (Lang::Ja, true) => format!("重複 {n} 件を選択済み"),
            (Lang::Ja, false) => format!("重複 {n} 件を一括選択"),
        }
    }

    pub fn copy_btn_label(self, checked: usize, added: usize) -> String {
        if checked == 0 {
            return tr(self).copy_pick_target.to_string();
        }
        match self {
            Lang::Zh => format!("复制到 {checked} 个账号 (+{added})"),
            Lang::En => format!("Copy to {checked} accounts (+{added})"),
            Lang::Fr => format!("Copier vers {checked} comptes (+{added})"),
            Lang::Ru => format!("Копировать в {checked} акк. (+{added})"),
            Lang::Ja => format!("{checked} アカウントにコピー (+{added})"),
        }
    }

    pub fn folder_sub(self, links: usize, child_count: usize) -> String {
        if child_count == 0 {
            return tr(self).empty_folder.to_string();
        }
        match self {
            Lang::Zh => format!("文件夹 · {links} 条书签"),
            Lang::En => format!("Folder · {links} bookmarks"),
            Lang::Fr => format!("Dossier · {links} favoris"),
            Lang::Ru => format!("Папка · {links} закладок"),
            Lang::Ja => format!("フォルダ · {links} 件"),
        }
    }

    pub fn delete_n_label(self, n: usize) -> String {
        if n <= 1 {
            return tr(self).delete.to_string();
        }
        match self {
            Lang::Zh => format!("删除 {n} 项"),
            Lang::En => format!("Delete {n}"),
            Lang::Fr => format!("Supprimer ({n})"),
            Lang::Ru => format!("Удалить ({n})"),
            Lang::Ja => format!("{n} 件削除"),
        }
    }

    pub fn quit_browser_btn(self, browser: &str) -> String {
        match self {
            Lang::Zh => format!("退出 {browser}"),
            Lang::En => format!("Quit {browser}"),
            Lang::Fr => format!("Quitter {browser}"),
            Lang::Ru => format!("Закрыть {browser}"),
            Lang::Ja => format!("{browser} を終了"),
        }
    }

    pub fn need_quit_browser(self, browser: &str) -> String {
        match self {
            Lang::Zh => format!("需先退出 {browser}"),
            Lang::En => format!("Quit {browser} first"),
            Lang::Fr => format!("Quitter {browser}"),
            Lang::Ru => format!("Закройте {browser}"),
            Lang::Ja => format!("{browser} の終了が必要"),
        }
    }

    pub fn saved_summary_title(self, ok: usize, fail: usize, all_ok: bool) -> String {
        if all_ok {
            match self {
                Lang::Zh => format!("已安全保存到 {ok} 个账号"),
                Lang::En => format!("Safely saved to {ok} account(s)"),
                Lang::Fr => format!("Enregistré dans {ok} compte(s)"),
                Lang::Ru => format!("Сохранено в {ok} акк."),
                Lang::Ja => format!("{ok} 件のアカウントに安全に保存しました"),
            }
        } else if ok == 0 {
            match self {
                Lang::Zh => "保存失败，未写入任何账号".to_string(),
                Lang::En => "Save failed; nothing written".to_string(),
                Lang::Fr => "Échec ; aucune écriture effectuée".to_string(),
                Lang::Ru => "Ошибка сохранения; ничего не записано".to_string(),
                Lang::Ja => "保存に失敗しました（書き込みなし）".to_string(),
            }
        } else {
            match self {
                Lang::Zh => format!("{ok} 个账号已保存，{fail} 个失败"),
                Lang::En => format!("{ok} saved, {fail} failed"),
                Lang::Fr => format!("{ok} réussi(s), {fail} échoué(s)"),
                Lang::Ru => format!("Сохранено: {ok}, ошибок: {fail}"),
                Lang::Ja => format!("{ok} 件保存、{fail} 件失敗"),
            }
        }
    }

    pub fn saved_summary_sub(self, total_items: usize, ok: usize, all_ok: bool) -> String {
        if all_ok {
            match self {
                Lang::Zh => format!("共 {total_items} 项更改已校验写回，现在可以重新打开浏览器了。"),
                Lang::En => format!("{total_items} change(s) verified and written. You may reopen your browser."),
                Lang::Fr => format!("{total_items} modification(s) vérifiée(s). Vous pouvez rouvrir le navigateur."),
                Lang::Ru => format!("Проверено и записано изменений: {total_items}. Можно открыть браузер."),
                Lang::Ja => format!("{total_items} 件の変更を検証し書き戻しました。ブラウザを再起動できます。"),
            }
        } else if ok == 0 {
            match self {
                Lang::Zh => "未写入任何账号；你的未保存更改仍然完好保留，请查看下方原因后重试。".to_string(),
                Lang::En => "Nothing was written; your draft changes are preserved. Check details below.".to_string(),
                Lang::Fr => "Rien n'a été écrit ; vos brouillons sont conservés. Voir les détails ci-dessous.".to_string(),
                Lang::Ru => "Ничего не записано; черновик сохранён. Проверьте причины ниже.".to_string(),
                Lang::Ja => "書き込みは行われていません。未保存の変更は保持されています。".to_string(),
            }
        } else {
            match self {
                Lang::Zh => "成功账号已写入；失败账号的未保存更改仍保留，处理后可再次保存。".to_string(),
                Lang::En => "Succeeded accounts are written; failed ones keep their drafts and undo history.".to_string(),
                Lang::Fr => "Les comptes réussis sont écrits ; les autres conservent leurs brouillons.".to_string(),
                Lang::Ru => "Успешные аккаунты записаны; неудачные сохранили черновики и историю.".to_string(),
                Lang::Ja => "成功したアカウントは保存済みです。失敗分は未保存のまま保持されています。".to_string(),
            }
        }
    }

    pub fn account_subtitle_local(self, browser: &str) -> String {
        match self {
            Lang::Zh => format!("{browser} · 本地账号"),
            Lang::En => format!("{browser} · Local"),
            Lang::Fr => format!("{browser} · Local"),
            Lang::Ru => format!("{browser} · Локальный"),
            Lang::Ja => format!("{browser} · ローカル"),
        }
    }

    pub fn switcher_placeholder(self, total: usize) -> String {
        match self {
            Lang::Zh => format!("按账号名、邮箱或浏览器筛选（共 {total} 个）…"),
            Lang::En => format!("Filter by name, email, or browser ({total})…"),
            Lang::Fr => format!("Filtrer par nom, e-mail ou navigateur ({total})…"),
            Lang::Ru => format!("Фильтр по имени, почте или браузеру ({total})…"),
            Lang::Ja => format!("名前・メール・ブラウザで絞り込み（{total} 件）…"),
        }
    }

    pub fn copy_targets_label(self, total: usize) -> String {
        match self {
            Lang::Zh => format!("目标账号（{total} 个可用）"),
            Lang::En => format!("Target accounts ({total} available)"),
            Lang::Fr => format!("Comptes cibles ({total} disponibles)"),
            Lang::Ru => format!("Целевые аккаунты ({total})"),
            Lang::Ja => format!("コピー先アカウント（{total} 件）"),
        }
    }

    pub fn added_on(self, date: &str) -> String {
        match self {
            Lang::Zh => format!("添加于 {date}"),
            Lang::En => format!("Added {date}"),
            Lang::Fr => format!("Ajouté le {date}"),
            Lang::Ru => format!("Добавлено {date}"),
            Lang::Ja => format!("追加日 {date}"),
        }
    }

    pub fn diff_add(self, n: usize) -> String {
        match self {
            Lang::Zh => format!("+{n} 新增"),
            Lang::En => format!("+{n} new"),
            Lang::Fr => format!("+{n} ajouté(s)"),
            Lang::Ru => format!("+{n} новых"),
            Lang::Ja => format!("+{n} 追加"),
        }
    }

    pub fn diff_skip(self, n: usize) -> String {
        match self {
            Lang::Zh => format!("跳过 {n} 重复"),
            Lang::En => format!("skip {n} dup"),
            Lang::Fr => format!("{n} doublon(s) ignoré(s)"),
            Lang::Ru => format!("пропущено {n}"),
            Lang::Ja => format!("重複 {n} スキップ"),
        }
    }

    pub fn browser_running_later(self, browser: &str) -> String {
        match self {
            Lang::Zh => format!("{browser} 运行中 · 稍后保存"),
            Lang::En => format!("{browser} running · save later"),
            Lang::Fr => format!("{browser} actif · enregistrer plus tard"),
            Lang::Ru => format!("{browser} запущен · сохранить позже"),
            Lang::Ja => format!("{browser} 起動中 · 後で保存"),
        }
    }

    pub fn resize_left_title(self) -> &'static str {
        match self {
            Lang::Zh => "拖动调整左栏宽度（双击恢复默认）",
            Lang::En => "Drag to resize left rail (double-click to reset)",
            Lang::Fr => "Glisser pour redimensionner la barre gauche (double-clic : défaut)",
            Lang::Ru => "Потяните для ширины левой панели (двойной клик — сброс)",
            Lang::Ja => "ドラッグで左欄の幅を調整（ダブルクリックでリセット）",
        }
    }

    pub fn resize_mid_title(self) -> &'static str {
        match self {
            Lang::Zh => "拖动调整中栏宽度（双击恢复默认）",
            Lang::En => "Drag to resize sidebar (double-click to reset)",
            Lang::Fr => "Glisser pour redimensionner la barre latérale (double-clic : défaut)",
            Lang::Ru => "Потяните для ширины средней панели (двойной клик — сброс)",
            Lang::Ja => "ドラッグで中欄の幅を調整（ダブルクリックでリセット）",
        }
    }

    pub fn and_word(self) -> &'static str {
        match self {
            Lang::Zh => " 和 ",
            Lang::En => " and ",
            Lang::Fr => " et ",
            Lang::Ru => " и ",
            Lang::Ja => "・",
        }
    }
}

pub struct UiText {
    pub saved: &'static str,
    pub all_synced_hint: &'static str,
    pub search_placeholder: &'static str,
    pub search_aria: &'static str,
    pub clear_search: &'static str,
    pub undo: &'static str,
    pub redo: &'static str,
    pub theme_to_dark: &'static str,
    pub theme_to_light: &'static str,
    pub density_compact: &'static str,
    pub density_comfort: &'static str,
    pub density_to_compact: &'static str,
    pub density_to_comfort: &'static str,
    pub help_shortcuts: &'static str,
    pub language: &'static str,
    pub more_menu: &'static str,
    pub guard_tooltip: &'static str,
    pub all: &'static str,
    pub views: &'static str,
    pub all_bookmarks: &'static str,
    pub duplicates: &'static str,
    pub empty_folders: &'static str,
    pub bookmarks: &'static str,
    pub new_item: &'static str,
    pub new_bookmark: &'static str,
    pub new_folder: &'static str,
    pub readonly: &'static str,
    pub restore_short: &'static str,
    pub backups_restore: &'static str,
    pub select_all_empty: &'static str,
    pub select_all: &'static str,
    pub unselect_all: &'static str,
    pub folder_col: &'static str,
    pub empty_folder: &'static str,
    pub keep_tag: &'static str,
    pub copy_url: &'static str,
    pub open_link: &'static str,
    pub edit_bookmark: &'static str,
    pub rename: &'static str,
    pub move_to: &'static str,
    pub copy_to_others: &'static str,
    pub delete: &'static str,
    pub close: &'static str,
    pub cancel: &'static str,
    pub done: &'static str,
    pub refresh_list: &'static str,
    pub rescan_accounts: &'static str,
    pub load_draft: &'static str,
    pub backup_and_save: &'static str,
    pub save_changes: &'static str,
    pub save_results: &'static str,
    pub save_ok_badge: &'static str,
    pub save_fail_badge: &'static str,
    pub ready: &'static str,
    pub quit: &'static str,
    pub recheck: &'static str,
    pub browser_status: &'static str,
    pub browser_running_hint: &'static str,
    pub browser_stopped_hint: &'static str,
    pub guard_footer: &'static str,
    pub switch_account: &'static str,
    pub current_tag: &'static str,
    pub no_match_accounts: &'static str,
    pub hide_empty: &'static str,
    pub show_empty: &'static str,
    pub empty_ws_title: &'static str,
    pub empty_ws_body: &'static str,
    pub empty_ws_hint: &'static str,
    pub hint_folder_edit: &'static str,
    pub hint_folder_ro: &'static str,
    pub hint_all: &'static str,
    pub hint_dups: &'static str,
    pub hint_empty: &'static str,
    pub hint_search: &'static str,
    pub empty_folder_title: &'static str,
    pub empty_folder_text: &'static str,
    pub empty_dups_title: &'static str,
    pub empty_dups_text: &'static str,
    pub empty_dirs_title: &'static str,
    pub empty_dirs_text: &'static str,
    pub empty_all_title: &'static str,
    pub empty_all_text: &'static str,
    pub empty_search_text: &'static str,
    pub ro_banner: &'static str,
    pub dup_select_extras: &'static str,
    pub dup_unselect_extras: &'static str,
    pub copy_modal_sub: &'static str,
    pub copy_pick_target: &'static str,
    pub copy_filter_placeholder: &'static str,
    pub copy_note: &'static str,
    pub copy_noop: &'static str,
    pub copy_unchecked_hint: &'static str,
    pub copy_invalid_folder: &'static str,
    pub clear_short: &'static str,
    pub move_modal_title: &'static str,
    pub move_modal_sub: &'static str,
    pub move_confirm: &'static str,
    pub move_note: &'static str,
    pub target_folder: &'static str,
    pub new_bm_sub: &'static str,
    pub new_bm_submit: &'static str,
    pub edit_bm_sub: &'static str,
    pub edit_bm_submit: &'static str,
    pub title_label: &'static str,
    pub url_label: &'static str,
    pub folder_label: &'static str,
    pub url_hint: &'static str,
    pub save_modal_sub: &'static str,
    pub save_sync_note: &'static str,
    pub save_foot_hint: &'static str,
    pub save_all_ready: &'static str,
    pub save_all_ready_sub: &'static str,
    pub saved_rebased_note: &'static str,
    pub saved_fail_callout_title: &'static str,
    pub saved_fail_callout_body: &'static str,
    pub saved_foot_hint: &'static str,
    pub backups_sub: &'static str,
    pub backups_empty_title: &'static str,
    pub backups_empty_note: &'static str,
    pub backups_note: &'static str,
    pub quitting_label: &'static str,
    pub got_it: &'static str,
    pub help_sub: &'static str,
    pub help_lead: &'static str,
    pub help_nav: &'static str,
    pub help_org: &'static str,
    pub open_folder: &'static str,
    pub open_in_browser: &'static str,
    pub edit_title_url: &'static str,
    pub inline_rename: &'static str,
    pub new_bm_here: &'static str,
    pub new_subfolder: &'static str,
    pub delete_folder: &'static str,
    pub rail_no_match: &'static str,
    pub side_empty_tree: &'static str,
    pub switcher_keep_hint: &'static str,
    pub switcher_select: &'static str,
    pub switcher_enter: &'static str,
}

static ZH: UiText = UiText {
    saved: "已保存",
    all_synced_hint: "所有更改均已同步至本地书签文件",
    search_placeholder: "搜索标题、网址或文件夹…",
    search_aria: "搜索当前账号的收藏夹",
    clear_search: "清除搜索",
    undo: "撤销",
    redo: "重做",
    theme_to_dark: "切换到深色主题",
    theme_to_light: "切换到浅色主题",
    density_compact: "紧凑",
    density_comfort: "舒适",
    density_to_compact: "切换到紧凑视图",
    density_to_comfort: "切换到舒适视图",
    help_shortcuts: "快捷键与使用说明",
    language: "界面语言",
    more_menu: "更多操作",
    guard_tooltip: "查看浏览器运行状态，或在保存前退出浏览器",
    all: "全部",
    views: "视图",
    all_bookmarks: "全部书签",
    duplicates: "重复书签",
    empty_folders: "空文件夹",
    bookmarks: "收藏夹",
    new_item: "新建",
    new_bookmark: "新建书签",
    new_folder: "新建文件夹",
    readonly: "只读",
    restore_short: "还原",
    backups_restore: "备份与恢复",
    select_all_empty: "全选空文件夹",
    select_all: "全选",
    unselect_all: "取消全选",
    folder_col: "所在文件夹",
    empty_folder: "空文件夹",
    keep_tag: "保留项",
    copy_url: "复制网址",
    open_link: "打开链接",
    edit_bookmark: "编辑书签",
    rename: "重命名",
    move_to: "移动到",
    copy_to_others: "复制到其他账号",
    delete: "删除",
    close: "关闭",
    cancel: "取消",
    done: "完成",
    refresh_list: "刷新列表",
    rescan_accounts: "重新扫描账号",
    load_draft: "载入草稿",
    backup_and_save: "备份并保存",
    save_changes: "保存更改",
    save_results: "保存结果",
    save_ok_badge: "已保存",
    save_fail_badge: "失败",
    ready: "就绪",
    quit: "退出",
    recheck: "重新检测",
    browser_status: "浏览器运行状态",
    browser_running_hint: "正在运行 · 保存前需退出",
    browser_stopped_hint: "未运行 · 可随时保存",
    guard_footer: "随时可浏览整理；仅写入文件时需目标浏览器退出。",
    switch_account: "快速切换账号",
    current_tag: "当前",
    no_match_accounts: "没有匹配的浏览器账号。",
    hide_empty: "隐藏 0 书签账号",
    show_empty: "显示 0 书签账号",
    empty_ws_title: "还没有可整理的账号",
    empty_ws_body: "MarkBay 自动读取本机 Chrome / Edge 中已加载的浏览器账号与收藏夹。请确认浏览器已安装并至少打开过一次；在浏览器登录账号或添加收藏后，回来重新扫描即可。",
    empty_ws_hint: "演示或开发模式可设置 MARKBAY_CHROME_USER_DATA 与 MARKBAY_EDGE_USER_DATA 环境变量后启动。",
    hint_folder_edit: "双击打开 · 拖拽可调整顺序或移入文件夹 · Alt+↑↓ 微调",
    hint_folder_ro: "双击打开书签或进入子文件夹",
    hint_all: "双击打开 · 点击右侧路径可直达所在文件夹",
    hint_dups: "同网址按组归类，不会自动删除；勾选多余项后可一键清理",
    hint_empty: "仅列出无子项的普通文件夹，根文件夹不在其中",
    hint_search: "匹配当前账号的标题、网址和路径 · ↑↓ 浏览 · Enter 打开",
    empty_folder_title: "这个文件夹还是空的",
    empty_folder_text: "把书签或文件夹拖进来，或点击右上角「新建」立即添加。",
    empty_dups_title: "干干净净，没有重复书签",
    empty_dups_text: "当前账号中没有发现指向相同网址的重复书签。",
    empty_dirs_title: "没有空文件夹",
    empty_dirs_text: "当前账号下所有普通文件夹都包含内容；根文件夹不计入空文件夹。",
    empty_all_title: "当前账号还没有书签",
    empty_all_text: "可以直接新建书签，或在浏览器添加收藏后点击左侧刷新。",
    empty_search_text: "试试更短的关键词；搜索仅匹配当前账号的标题、网址和文件夹路径。",
    ro_banner: "此账号为只读：可浏览、搜索和复制到其他账号，但不会写回修改。",
    dup_select_extras: "勾选多余项",
    dup_unselect_extras: "取消勾选多余项",
    copy_modal_sub: "一次性复制到多个 Chrome / Edge 账号；仅新增，不覆盖或同步已有内容。",
    copy_pick_target: "请选择目标账号",
    copy_filter_placeholder: "筛选目标账号…",
    copy_note: "目标文件夹及子目录内已有相同网址会自动跳过；复制先进入草稿，可 Ctrl+Z 一步撤销。",
    copy_noop: "无需新增（已全部存在）",
    copy_unchecked_hint: "勾选后预览预计新增与跳过重复数量",
    copy_invalid_folder: "目标文件夹无效，请重新选择",
    clear_short: "清空",
    move_modal_title: "移动到文件夹",
    move_modal_sub: "在当前账号内移动所选书签或文件夹；根文件夹不能移动。",
    move_confirm: "移动到此处",
    move_note: "跨账号复用请使用“复制到其他账号…”。本操作可随时撤销。",
    target_folder: "目标文件夹",
    new_bm_sub: "添加到当前账号的指定文件夹；先进入未保存更改。",
    new_bm_submit: "添加书签",
    edit_bm_sub: "修改标题或网址；保存前仅保留在当前账号草稿中。",
    edit_bm_submit: "保存修改",
    title_label: "标题",
    url_label: "网址",
    folder_label: "存放文件夹",
    url_hint: "仅支持 http / https 网址；省略协议时会自动补全 https://。",
    save_modal_sub: "仅写入下方列出的有改动账号，不会触碰其他账号或无关浏览器。",
    save_sync_note: "若浏览器开启了云同步，写回的变更随后可能被同步到其他设备；若外部修改了书签内容，本次保存将中止并保留你的未保存更改。",
    save_foot_hint: "保存前自动生成本地快照",
    save_all_ready: "所有目标浏览器已退出，可以安全写回。",
    save_all_ready_sub: " 写入前自动备份原始文件，原子替换并回读校验。",
    saved_rebased_note: "已保留浏览器关闭时的元数据更新并安全重放本次更改。",
    saved_fail_callout_title: "失败账号的更改已保留。",
    saved_fail_callout_body: " 若外部修改了书签文件，请重新扫描账号载入最新文件。",
    saved_foot_hint: "随时可在“备份与恢复”载入保存前快照",
    backups_sub: "每次保存前自动保存原始文件快照；载入后可先检查再决定是否写回。",
    backups_empty_title: "还没有备份快照",
    backups_empty_note: "每次保存前都会自动备份原始 Bookmarks 文件，之后可随时在此恢复。",
    backups_note: "“载入草稿”不会立即覆盖磁盘文件；确认无误后点右上角保存才会写回，且恢复前会再次备份当前文件。",
    quitting_label: "正在退出…",
    got_it: "知道了",
    help_sub: "账号优先的本地 Chrome / Edge 收藏夹工作台 · 离线运行、备份先行。",
    help_lead: "MarkBay 完全在本地运行，不联网、不读密码或 Cookie。所有整理先保存在内存草稿中，仅在点击“保存”且目标浏览器已退出时，才自动备份并安全写回。",
    help_nav: "导航与选择",
    help_org: "整理与保存",
    open_folder: "打开文件夹",
    open_in_browser: "在浏览器打开",
    edit_title_url: "编辑标题与网址…",
    inline_rename: "行内重命名",
    new_bm_here: "在此新建书签…",
    new_subfolder: "新建子文件夹",
    delete_folder: "删除文件夹",
    rail_no_match: "无匹配账号",
    side_empty_tree: "这个账号还没有可显示的文件夹。",
    switcher_keep_hint: "切换后保留各账号未保存更改",
    switcher_select: "选择",
    switcher_enter: "切换账号",
};

static EN: UiText = UiText {
    saved: "Saved",
    all_synced_hint: "All changes synced to local bookmark files",
    search_placeholder: "Search titles, URLs, or folders…",
    search_aria: "Search current account bookmarks",
    clear_search: "Clear search",
    undo: "Undo",
    redo: "Redo",
    theme_to_dark: "Switch to dark theme",
    theme_to_light: "Switch to light theme",
    density_compact: "Compact",
    density_comfort: "Comfort",
    density_to_compact: "Switch to compact density",
    density_to_comfort: "Switch to comfortable density",
    help_shortcuts: "Shortcuts & Help",
    language: "Language",
    more_menu: "More actions",
    guard_tooltip: "Check browser status or quit before saving",
    all: "All",
    views: "Views",
    all_bookmarks: "All bookmarks",
    duplicates: "Duplicates",
    empty_folders: "Empty folders",
    bookmarks: "Folders",
    new_item: "New",
    new_bookmark: "New bookmark",
    new_folder: "New folder",
    readonly: "Read-only",
    restore_short: "Discard",
    backups_restore: "Backups & Restore",
    select_all_empty: "Select all empty",
    select_all: "Select all",
    unselect_all: "Clear selection",
    folder_col: "Folder",
    empty_folder: "Empty folder",
    keep_tag: "Keep",
    copy_url: "Copy URL",
    open_link: "Open link",
    edit_bookmark: "Edit bookmark",
    rename: "Rename",
    move_to: "Move to",
    copy_to_others: "Copy to accounts",
    delete: "Delete",
    close: "Close",
    cancel: "Cancel",
    done: "Done",
    refresh_list: "Refresh",
    rescan_accounts: "Rescan accounts",
    load_draft: "Load draft",
    backup_and_save: "Backup & Save",
    save_changes: "Save changes",
    save_results: "Save results",
    save_ok_badge: "Saved",
    save_fail_badge: "Failed",
    ready: "Ready",
    quit: "Quit",
    recheck: "Recheck",
    browser_status: "Browser status",
    browser_running_hint: "Running · quit before saving",
    browser_stopped_hint: "Closed · safe to save",
    guard_footer: "Browse anytime; target browser must exit only when writing files.",
    switch_account: "Switch account",
    current_tag: "Current",
    no_match_accounts: "No matching browser accounts.",
    hide_empty: "Hide empty accounts",
    show_empty: "Show empty accounts",
    empty_ws_title: "No browser accounts found yet",
    empty_ws_body: "MarkBay discovers loaded Chrome / Edge accounts and bookmarks locally. Make sure a browser is installed and opened at least once, then rescan.",
    empty_ws_hint: "For dev/testing, set MARKBAY_CHROME_USER_DATA and MARKBAY_EDGE_USER_DATA before launching.",
    hint_folder_edit: "Double-click to open · Drag to reorder or move · Alt+↑↓ nudge",
    hint_folder_ro: "Double-click to open bookmark or folder",
    hint_all: "Double-click to open · Click path on the right to jump to folder",
    hint_dups: "Grouped by URL; never auto-deleted. Select extras to clean up.",
    hint_empty: "Lists non-root folders with no children",
    hint_search: "Matches title, URL, and path in this account · ↑↓ navigate · Enter open",
    empty_folder_title: "This folder is empty",
    empty_folder_text: "Drag bookmarks or folders here, or click New at top right.",
    empty_dups_title: "No duplicate bookmarks",
    empty_dups_text: "No bookmarks share the same URL in this account.",
    empty_dirs_title: "No empty folders",
    empty_dirs_text: "All non-root folders contain items.",
    empty_all_title: "No bookmarks in this account",
    empty_all_text: "Create a bookmark directly, or add one in the browser and refresh.",
    empty_search_text: "Try a shorter query; search is scoped to this account.",
    ro_banner: "Read-only account: browse, search, and copy out, but edits cannot be saved.",
    dup_select_extras: "Select extras",
    dup_unselect_extras: "Unselect extras",
    copy_modal_sub: "Copy once to multiple Chrome / Edge accounts; adds only, never syncs or overwrites.",
    copy_pick_target: "Select target accounts",
    copy_filter_placeholder: "Filter target accounts…",
    copy_note: "Matching URLs in the target folder subtree are skipped. Drafted in one undo step (Ctrl+Z).",
    copy_noop: "Nothing to add (all exist)",
    copy_unchecked_hint: "Check to preview added / skipped counts",
    copy_invalid_folder: "Invalid target folder; choose another",
    clear_short: "Clear",
    move_modal_title: "Move to folder",
    move_modal_sub: "Move selection within the current account; root folders cannot be moved.",
    move_confirm: "Move here",
    move_note: "Use \"Copy to accounts…\" to copy across accounts. Fully undoable.",
    target_folder: "Target folder",
    new_bm_sub: "Added to the selected folder as an unsaved draft change.",
    new_bm_submit: "Add bookmark",
    edit_bm_sub: "Edit title or URL in your draft before saving.",
    edit_bm_submit: "Save edit",
    title_label: "Title",
    url_label: "URL",
    folder_label: "Folder",
    url_hint: "Only http / https URLs; https:// is added when omitted.",
    save_modal_sub: "Only changed accounts listed below will be written.",
    save_sync_note: "If browser cloud sync is enabled, changes may sync to other devices. External content edits fail closed.",
    save_foot_hint: "Automatic snapshot taken before saving",
    save_all_ready: "All target browsers are closed and safe to write.",
    save_all_ready_sub: " Backed up, atomically replaced, and read back.",
    saved_rebased_note: "Preserved browser close-time metadata updates and replayed your edits.",
    saved_fail_callout_title: "Failed account drafts are preserved.",
    saved_fail_callout_body: " Rescan accounts if files were modified externally.",
    saved_foot_hint: "Restore pre-save snapshots anytime from Backups & Restore",
    backups_sub: "Exact pre-save snapshots. Load into draft to inspect before writing back.",
    backups_empty_title: "No backup snapshots yet",
    backups_empty_note: "An original snapshot is created automatically before every save.",
    backups_note: "\"Load draft\" never overwrites disk immediately; click Save when ready.",
    quitting_label: "Quitting…",
    got_it: "Got it",
    help_sub: "Account-first local Chrome / Edge bookmark workbench · offline & backup-first.",
    help_lead: "MarkBay runs 100% locally with no network, passwords, or cookie reads. Changes stay in memory until you save with the target browser closed.",
    help_nav: "Navigation & Selection",
    help_org: "Organize & Save",
    open_folder: "Open folder",
    open_in_browser: "Open in browser",
    edit_title_url: "Edit title & URL…",
    inline_rename: "Rename inline",
    new_bm_here: "New bookmark here…",
    new_subfolder: "New subfolder",
    delete_folder: "Delete folder",
    rail_no_match: "No match",
    side_empty_tree: "No folders to display in this account.",
    switcher_keep_hint: "Unsaved changes are kept per account",
    switcher_select: "select",
    switcher_enter: "switch",
};

static FR: UiText = UiText {
    saved: "Enregistré",
    all_synced_hint: "Toutes les modifications sont enregistrées localement",
    search_placeholder: "Rechercher titres, URL ou dossiers…",
    search_aria: "Rechercher dans les favoris du compte",
    clear_search: "Effacer",
    undo: "Annuler",
    redo: "Rétablir",
    theme_to_dark: "Passer au thème sombre",
    theme_to_light: "Passer au thème clair",
    density_compact: "Compact",
    density_comfort: "Confort",
    density_to_compact: "Passer en vue compacte",
    density_to_comfort: "Passer en vue confortable",
    help_shortcuts: "Raccourcis et aide",
    language: "Langue",
    more_menu: "Plus d'actions",
    guard_tooltip: "Vérifier l'état des navigateurs ou les quitter",
    all: "Tous",
    views: "Vues",
    all_bookmarks: "Tous les favoris",
    duplicates: "Doublons",
    empty_folders: "Dossiers vides",
    bookmarks: "Dossiers",
    new_item: "Nouveau",
    new_bookmark: "Nouveau favori",
    new_folder: "Nouveau dossier",
    readonly: "Lecture seule",
    restore_short: "Rétablir",
    backups_restore: "Sauvegardes et restauration",
    select_all_empty: "Tout sélectionner",
    select_all: "Tout sélectionner",
    unselect_all: "Tout désélectionner",
    folder_col: "Dossier",
    empty_folder: "Dossier vide",
    keep_tag: "Conserver",
    copy_url: "Copier l'URL",
    open_link: "Ouvrir le lien",
    edit_bookmark: "Modifier le favori",
    rename: "Renommer",
    move_to: "Déplacer vers",
    copy_to_others: "Copier vers d'autres comptes",
    delete: "Supprimer",
    close: "Fermer",
    cancel: "Annuler",
    done: "Terminé",
    refresh_list: "Actualiser",
    rescan_accounts: "Re-scanner les comptes",
    load_draft: "Charger en brouillon",
    backup_and_save: "Sauvegarder et écrire",
    save_changes: "Enregistrer",
    save_results: "Résultats",
    save_ok_badge: "OK",
    save_fail_badge: "Échec",
    ready: "Prêt",
    quit: "Quitter",
    recheck: "Revérifier",
    browser_status: "État des navigateurs",
    browser_running_hint: "Actif · quitter avant d'enregistrer",
    browser_stopped_hint: "Fermé · prêt à enregistrer",
    guard_footer: "Consultez librement ; le navigateur doit être fermé uniquement lors de l'écriture.",
    switch_account: "Changer de compte",
    current_tag: "Actuel",
    no_match_accounts: "Aucun compte correspondant.",
    hide_empty: "Masquer les comptes vides",
    show_empty: "Afficher les comptes vides",
    empty_ws_title: "Aucun compte détecté",
    empty_ws_body: "MarkBay détecte localement vos comptes Chrome / Edge. Ouvrez d'abord un navigateur au moins une fois puis relancez l'analyse.",
    empty_ws_hint: "Pour les tests, définissez MARKBAY_CHROME_USER_DATA et MARKBAY_EDGE_USER_DATA.",
    hint_folder_edit: "Double-clic ouvrir · Glisser pour réordonner ou déplacer · Alt+↑↓",
    hint_folder_ro: "Double-clic pour ouvrir",
    hint_all: "Double-clic ouvrir · Cliquez sur le chemin à droite pour atteindre le dossier",
    hint_dups: "Groupés par URL ; jamais supprimés automatiquement.",
    hint_empty: "Dossiers non racines sans contenu",
    hint_search: "Recherche dans ce compte · ↑↓ parcourir · Entrée ouvrir",
    empty_folder_title: "Ce dossier est vide",
    empty_folder_text: "Glissez des éléments ici ou cliquez sur Nouveau.",
    empty_dups_title: "Aucun doublon",
    empty_dups_text: "Aucune URL en double dans ce compte.",
    empty_dirs_title: "Aucun dossier vide",
    empty_dirs_text: "Tous les dossiers contiennent des éléments.",
    empty_all_title: "Aucun favori dans ce compte",
    empty_all_text: "Créez un favori ou ajoutez-en dans le navigateur puis actualisez.",
    empty_search_text: "Essayez un mot-clé plus court.",
    ro_banner: "Compte en lecture seule : consultation et copie possibles, écriture désactivée.",
    dup_select_extras: "Cocher les doublons",
    dup_unselect_extras: "Décocher les doublons",
    copy_modal_sub: "Copie unique vers plusieurs comptes Chrome / Edge sans écraser l'existant.",
    copy_pick_target: "Choisir les comptes cibles",
    copy_filter_placeholder: "Filtrer les comptes cibles…",
    copy_note: "Les URL déjà présentes dans le dossier cible sont ignorées. Annulable en un Ctrl+Z.",
    copy_noop: "Rien à ajouter (tout existe déjà)",
    copy_unchecked_hint: "Cocher pour prévisualiser",
    copy_invalid_folder: "Dossier cible invalide",
    clear_short: "Vider",
    move_modal_title: "Déplacer vers un dossier",
    move_modal_sub: "Déplace la sélection dans le compte actuel.",
    move_confirm: "Déplacer ici",
    move_note: "Utilisez « Copier vers d'autres comptes… » pour copier entre comptes.",
    target_folder: "Dossier cible",
    new_bm_sub: "Ajouté au brouillon du dossier sélectionné.",
    new_bm_submit: "Ajouter",
    edit_bm_sub: "Modifiez le titre ou l'URL avant d'enregistrer.",
    edit_bm_submit: "Valider",
    title_label: "Titre",
    url_label: "URL",
    folder_label: "Dossier",
    url_hint: "URL http / https uniquement ; https:// ajouté si absent.",
    save_modal_sub: "Seuls les comptes modifiés ci-dessous seront écrits.",
    save_sync_note: "Avec la synchronisation cloud, les changements peuvent se propager.",
    save_foot_hint: "Instantané automatique avant écriture",
    save_all_ready: "Tous les navigateurs cibles sont fermés.",
    save_all_ready_sub: " Sauvegarde, remplacement atomique et relecture vérifiée.",
    saved_rebased_note: "Métadonnées navigateur préservées et modifications rejouées.",
    saved_fail_callout_title: "Les brouillons des comptes échoués sont conservés.",
    saved_fail_callout_body: " Re-scannez si les fichiers ont été modifiés en externe.",
    saved_foot_hint: "Restaurez un instantané depuis Sauvegardes",
    backups_sub: "Instantannés exacts avant chaque écriture. Chargés en brouillon pour vérification.",
    backups_empty_title: "Aucune sauvegarde",
    backups_empty_note: "Une sauvegarde est créée automatiquement avant chaque enregistrement.",
    backups_note: "Le chargement ne modifie pas le disque immédiatement.",
    quitting_label: "Fermeture…",
    got_it: "Compris",
    help_sub: "Atelier local Chrome / Edge axé sur les comptes · hors ligne.",
    help_lead: "MarkBay fonctionne 100 % hors ligne, sans lire mots de passe ni cookies.",
    help_nav: "Navigation et sélection",
    help_org: "Organisation et sauvegarde",
    open_folder: "Ouvrir le dossier",
    open_in_browser: "Ouvrir dans le navigateur",
    edit_title_url: "Modifier titre & URL…",
    inline_rename: "Renommer",
    new_bm_here: "Nouveau favori ici…",
    new_subfolder: "Nouveau sous-dossier",
    delete_folder: "Supprimer le dossier",
    rail_no_match: "Aucun",
    side_empty_tree: "Aucun dossier à afficher.",
    switcher_keep_hint: "Modifications conservées par compte",
    switcher_select: "choisir",
    switcher_enter: "ouvrir",
};

static RU: UiText = UiText {
    saved: "Сохранено",
    all_synced_hint: "Все изменения сохранены в локальные файлы закладок",
    search_placeholder: "Поиск по названию, URL или папке…",
    search_aria: "Поиск по закладкам текущего аккаунта",
    clear_search: "Очистить",
    undo: "Отменить",
    redo: "Повторить",
    theme_to_dark: "Тёмная тема",
    theme_to_light: "Светлая тема",
    density_compact: "Компактно",
    density_comfort: "Обычно",
    density_to_compact: "Компактный список",
    density_to_comfort: "Обычный список",
    help_shortcuts: "Горячие клавиши и справка",
    language: "Язык",
    more_menu: "Ещё",
    guard_tooltip: "Статус браузеров и закрытие перед сохранением",
    all: "Все",
    views: "Виды",
    all_bookmarks: "Все закладки",
    duplicates: "Дубликаты",
    empty_folders: "Пустые папки",
    bookmarks: "Папки",
    new_item: "Создать",
    new_bookmark: "Новая закладка",
    new_folder: "Новая папка",
    readonly: "Только чтение",
    restore_short: "Сбросить",
    backups_restore: "Резервные копии",
    select_all_empty: "Выбрать все пустые",
    select_all: "Выбрать все",
    unselect_all: "Снять выделение",
    folder_col: "Папка",
    empty_folder: "Пустая папка",
    keep_tag: "Оставить",
    copy_url: "Копировать URL",
    open_link: "Открыть ссылку",
    edit_bookmark: "Редактировать",
    rename: "Переименовать",
    move_to: "Переместить",
    copy_to_others: "Копировать в другие акк.",
    delete: "Удалить",
    close: "Закрыть",
    cancel: "Отмена",
    done: "Готово",
    refresh_list: "Обновить",
    rescan_accounts: "Пересканировать",
    load_draft: "В черновик",
    backup_and_save: "Сохранить",
    save_changes: "Сохранить изменения",
    save_results: "Итоги сохранения",
    save_ok_badge: "Готово",
    save_fail_badge: "Ошибка",
    ready: "Готов",
    quit: "Закрыть",
    recheck: "Проверить",
    browser_status: "Статус браузеров",
    browser_running_hint: "Запущен · закройте перед записью",
    browser_stopped_hint: "Закрыт · можно сохранять",
    guard_footer: "Организация доступна всегда; закрыть браузер нужно только при записи.",
    switch_account: "Сменить аккаунт",
    current_tag: "Текущий",
    no_match_accounts: "Подходящие аккаунты не найдены.",
    hide_empty: "Скрыть пустые аккаунты",
    show_empty: "Показать пустые аккаунты",
    empty_ws_title: "Аккаунты не найдены",
    empty_ws_body: "MarkBay автоматически находит локальные профили Chrome / Edge. Откройте браузер хотя бы раз и повторите сканирование.",
    empty_ws_hint: "Для тестов задайте MARKBAY_CHROME_USER_DATA и MARKBAY_EDGE_USER_DATA.",
    hint_folder_edit: "Двойной клик открыть · Перетащите для порядка/перемещения · Alt+↑↓",
    hint_folder_ro: "Двойной клик для открытия",
    hint_all: "Двойной клик открыть · Нажмите путь справа для перехода в папку",
    hint_dups: "Сгруппировано по URL; автоматическое удаление отключено.",
    hint_empty: "Показаны только пустые пользовательские папки",
    hint_search: "Поиск по текущему аккаунту · ↑↓ выбор · Enter открыть",
    empty_folder_title: "Папка пуста",
    empty_folder_text: "Перетащите закладки сюда или нажмите «Создать».",
    empty_dups_title: "Дубликатов нет",
    empty_dups_text: "В этом аккаунте нет повторяющихся URL.",
    empty_dirs_title: "Нет пустых папок",
    empty_dirs_text: "Все папки содержат элементы.",
    empty_all_title: "В аккаунте нет закладок",
    empty_all_text: "Создайте закладку или добавьте в браузере и обновите.",
    empty_search_text: "Попробуйте более короткий запрос.",
    ro_banner: "Только чтение: просмотр и копирование доступны, запись отключена.",
    dup_select_extras: "Выбрать лишние",
    dup_unselect_extras: "Снять лишние",
    copy_modal_sub: "Одноразовое копирование в выбранные аккаунты без перезаписи.",
    copy_pick_target: "Выберите аккаунты",
    copy_filter_placeholder: "Фильтр аккаунтов…",
    copy_note: "Совпадающие URL пропускаются. Отменяется одним Ctrl+Z.",
    copy_noop: "Нет новых элементов",
    copy_unchecked_hint: "Отметьте для предпросмотра",
    copy_invalid_folder: "Неверная папка назначения",
    clear_short: "Очистить",
    move_modal_title: "Переместить в папку",
    move_modal_sub: "Перемещение внутри текущего аккаунта.",
    move_confirm: "Переместить",
    move_note: "Для копирования в другие аккаунты используйте «Копировать…».",
    target_folder: "Целевая папка",
    new_bm_sub: "Будет добавлено в черновик выбранной папки.",
    new_bm_submit: "Добавить",
    edit_bm_sub: "Измените название или URL в черновике.",
    edit_bm_submit: "Применить",
    title_label: "Название",
    url_label: "URL",
    folder_label: "Папка",
    url_hint: "Только http / https; https:// подставится автоматически.",
    save_modal_sub: "Будут записаны только изменённые аккаунты ниже.",
    save_sync_note: "При включённой синхронизации изменения могут попасть на другие устройства.",
    save_foot_hint: "Автоматическая резервная копия перед записью",
    save_all_ready: "Все целевые браузеры закрыты.",
    save_all_ready_sub: " Копия, атомарная замена и проверка чтения.",
    saved_rebased_note: "Метаданные браузера сохранены, изменения применены поверх.",
    saved_fail_callout_title: "Черновики неудачных аккаунтов сохранены.",
    saved_fail_callout_body: " Пересканируйте при внешних изменениях.",
    saved_foot_hint: "Восстановление доступно в «Резервных копиях»",
    backups_sub: "Точные снимки перед записью. Загружаются в черновик для проверки.",
    backups_empty_title: "Резервных копий нет",
    backups_empty_note: "Снимок создаётся автоматически перед каждым сохранением.",
    backups_note: "«В черновик» не перезаписывает файлы на диске сразу.",
    quitting_label: "Закрытие…",
    got_it: "Понятно",
    help_sub: "Локальный менеджер закладок Chrome / Edge · без сети.",
    help_lead: "MarkBay работает полностью локально: без сети, паролей и cookie.",
    help_nav: "Навигация и выбор",
    help_org: "Организация и запись",
    open_folder: "Открыть папку",
    open_in_browser: "Открыть в браузере",
    edit_title_url: "Изменить название и URL…",
    inline_rename: "Переименовать",
    new_bm_here: "Новая закладка здесь…",
    new_subfolder: "Новая подпапка",
    delete_folder: "Удалить папку",
    rail_no_match: "Нет",
    side_empty_tree: "Нет папок для отображения.",
    switcher_keep_hint: "Несохранённые правки хранятся по аккаунтам",
    switcher_select: "выбор",
    switcher_enter: "перейти",
};

static JA: UiText = UiText {
    saved: "保存済み",
    all_synced_hint: "すべての変更はローカルファイルに保存されています",
    search_placeholder: "タイトル・URL・フォルダを検索…",
    search_aria: "現在のアカウント内を検索",
    clear_search: "クリア",
    undo: "元に戻す",
    redo: "やり直す",
    theme_to_dark: "ダークテーマへ切替",
    theme_to_light: "ライトテーマへ切替",
    density_compact: "コンパクト",
    density_comfort: "標準",
    density_to_compact: "コンパクト表示に切替",
    density_to_comfort: "標準表示に切替",
    help_shortcuts: "ショートカットとヘルプ",
    language: "表示言語",
    more_menu: "その他",
    guard_tooltip: "ブラウザの起動状態を確認・終了",
    all: "すべて",
    views: "ビュー",
    all_bookmarks: "すべてのブックマーク",
    duplicates: "重複",
    empty_folders: "空フォルダ",
    bookmarks: "フォルダ",
    new_item: "新規",
    new_bookmark: "新規ブックマーク",
    new_folder: "新規フォルダ",
    readonly: "読取専用",
    restore_short: "破棄",
    backups_restore: "バックアップと復元",
    select_all_empty: "空フォルダを全選択",
    select_all: "すべて選択",
    unselect_all: "選択解除",
    folder_col: "フォルダ",
    empty_folder: "空フォルダ",
    keep_tag: "残す",
    copy_url: "URLをコピー",
    open_link: "リンクを開く",
    edit_bookmark: "編集",
    rename: "名前変更",
    move_to: "移動",
    copy_to_others: "他アカウントへコピー",
    delete: "削除",
    close: "閉じる",
    cancel: "キャンセル",
    done: "完了",
    refresh_list: "更新",
    rescan_accounts: "再スキャン",
    load_draft: "下書きへ読込",
    backup_and_save: "バックアップして保存",
    save_changes: "変更を保存",
    save_results: "保存結果",
    save_ok_badge: "保存済",
    save_fail_badge: "失敗",
    ready: "準備完了",
    quit: "終了",
    recheck: "再確認",
    browser_status: "ブラウザ状態",
    browser_running_hint: "起動中 · 保存前に終了が必要",
    browser_stopped_hint: "停止中 · 保存可能",
    guard_footer: "閲覧・整理はいつでも可能。書き込み時のみブラウザ終了が必要です。",
    switch_account: "アカウント切替",
    current_tag: "現在",
    no_match_accounts: "一致するアカウントがありません。",
    hide_empty: "0件アカウントを非表示",
    show_empty: "0件アカウントを表示",
    empty_ws_title: "アカウントが見つかりません",
    empty_ws_body: "Chrome / Edge のローカルプロファイルを自動検出します。ブラウザを一度開いてから再スキャンしてください。",
    empty_ws_hint: "開発・検証時は MARKBAY_CHROME_USER_DATA / MARKBAY_EDGE_USER_DATA を設定できます。",
    hint_folder_edit: "ダブルクリックで開く · ドラッグで並べ替え/移動 · Alt+↑↓",
    hint_folder_ro: "ダブルクリックで開く",
    hint_all: "ダブルクリックで開く · 右側のパスでフォルダへ移動",
    hint_dups: "URLごとにグループ化。自動削除はされません。",
    hint_empty: "ルート以外の空フォルダのみ表示",
    hint_search: "現在のアカウント内を検索 · ↑↓ 移動 · Enter 開く",
    empty_folder_title: "このフォルダは空です",
    empty_folder_text: "ドラッグ＆ドロップするか「新規」から追加してください。",
    empty_dups_title: "重複はありません",
    empty_dups_text: "同じURLのブックマークは見つかりませんでした。",
    empty_dirs_title: "空フォルダはありません",
    empty_dirs_text: "すべてのフォルダに項目があります。",
    empty_all_title: "ブックマークがありません",
    empty_all_text: "新規作成するか、ブラウザで追加後に更新してください。",
    empty_search_text: "より短いキーワードをお試しください。",
    ro_banner: "読み取り専用：閲覧・検索・他アカウントへのコピーのみ可能です。",
    dup_select_extras: "重複を選択",
    dup_unselect_extras: "選択を解除",
    copy_modal_sub: "複数の Chrome / Edge アカウントへ一回コピー（上書き・同期なし）。",
    copy_pick_target: "コピー先を選択",
    copy_filter_placeholder: "アカウントを検索…",
    copy_note: "同じURLは自動スキップ。Ctrl+Z で一括取り消し可能です。",
    copy_noop: "追加項目なし（既存）",
    copy_unchecked_hint: "チェックして件数をプレビュー",
    copy_invalid_folder: "無効なフォルダです",
    clear_short: "クリア",
    move_modal_title: "フォルダへ移動",
    move_modal_sub: "現在のアカウント内で移動します。",
    move_confirm: "ここへ移動",
    move_note: "別アカウントには「他アカウントへコピー」を使用してください。",
    target_folder: "移動先フォルダ",
    new_bm_sub: "指定フォルダの下書きに追加されます。",
    new_bm_submit: "追加",
    edit_bm_sub: "保存前に下書き上でタイトルやURLを変更できます。",
    edit_bm_submit: "適用",
    title_label: "タイトル",
    url_label: "URL",
    folder_label: "フォルダ",
    url_hint: "http / https のみ対応。省略時は https:// を補完します。",
    save_modal_sub: "下の変更されたアカウントのみ書き込みます。",
    save_sync_note: "クラウド同期が有効な場合、他端末にも反映される可能性があります。",
    save_foot_hint: "保存前に自動でスナップショットを作成",
    save_all_ready: "対象ブラウザはすべて終了しています。",
    save_all_ready_sub: " バックアップ・置換・再読込検証を行います。",
    saved_rebased_note: "ブラウザ終了時のメタデータを維持して変更を適用しました。",
    saved_fail_callout_title: "失敗分の下書きは保持されています。",
    saved_fail_callout_body: " 外部変更がある場合は再スキャンしてください。",
    saved_foot_hint: "「バックアップと復元」からいつでも復元できます",
    backups_sub: "保存前の完全スナップショット。下書きへ読み込んで確認できます。",
    backups_empty_title: "バックアップはまだありません",
    backups_empty_note: "保存のたびに自動でバックアップが作成されます。",
    backups_note: "「下書きへ読込」ではディスクは上書きされません。",
    quitting_label: "終了中…",
    got_it: "閉じる",
    help_sub: "アカウント中心のローカル Chrome / Edge ブックマーク整理ツール",
    help_lead: "MarkBay は完全にオフラインで動作し、パスワードや Cookie は読みません。",
    help_nav: "ナビゲーションと選択",
    help_org: "整理と保存",
    open_folder: "フォルダを開く",
    open_in_browser: "ブラウザで開く",
    edit_title_url: "タイトルとURLを編集…",
    inline_rename: "名前を変更",
    new_bm_here: "ここに新規ブックマーク…",
    new_subfolder: "新規サブフォルダ",
    delete_folder: "フォルダを削除",
    rail_no_match: "なし",
    side_empty_tree: "表示できるフォルダがありません。",
    switcher_keep_hint: "未保存の変更はアカウントごとに保持",
    switcher_select: "選択",
    switcher_enter: "切替",
};

pub fn tr(lang: Lang) -> &'static UiText {
    match lang {
        Lang::Zh => &ZH,
        Lang::En => &EN,
        Lang::Fr => &FR,
        Lang::Ru => &RU,
        Lang::Ja => &JA,
    }
}
