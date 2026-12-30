use super::*;
use markbay_core::bridge_setup::{ProfileBridgeProbe, ProfileExtensionState};

impl AppState {
    pub fn bridge_probe(&self, account_id: &str) -> ProfileBridgeProbe {
        self.bridge_probes
            .get(account_id)
            .copied()
            .unwrap_or_default()
    }

    pub fn probe_targets(&self) -> Vec<(String, PathBuf)> {
        self.accounts
            .iter()
            .filter(|a| !self.live_connected.contains(a.id()))
            .map(|a| (a.id().to_owned(), a.loaded.info.profile_dir.clone()))
            .collect()
    }

    pub fn probe_target(&self, account_id: &str) -> Option<(String, PathBuf)> {
        self.accounts
            .iter()
            .find(|a| a.id() == account_id)
            .map(|a| (a.id().to_owned(), a.loaded.info.profile_dir.clone()))
    }

    pub fn installed_offline_accounts(&self) -> Vec<&AccountState> {
        self.accounts
            .iter()
            .filter(|a| {
                !self.live_connected.contains(a.id())
                    && !self.bridge_outdated.contains(a.id())
                    && self.bridge_probe(a.id()).extension == ProfileExtensionState::Installed
            })
            .collect()
    }

    pub fn next_setup_account(&self, exclude_id: &str) -> Option<&AccountState> {
        self.accounts.iter().find(|a| {
            a.id() != exclude_id
                && a.needs_live_bridge()
                && !self.live_connected.contains(a.id())
                && self.bridge_probe(a.id()).extension != ProfileExtensionState::Installed
        })
    }

    /// One-click foolproof entry point:
    /// - Already connected -> notify
    /// - Already installed (offline) -> wake that exact browser profile directly
    /// - Disabled / Not installed / Stale path -> open target browser profile with
    ///   loopback guide, reveal plugin folder pre-selected, copy path, and show live card
    pub fn connect_or_install_bridge(&mut self, account_id: &str) {
        let Some(account) = self.accounts.iter().find(|a| a.id() == account_id) else {
            return;
        };
        let t = crate::i18n::tr(self.lang);
        if self.live_connected.contains(account_id) {
            self.show_toast(t.bridge_already_connected, ToastKind::Success, None);
            return;
        }
        let browser = account.loaded.info.browser;
        let profile_dir = account.loaded.info.profile_dir.clone();
        let label = account.display_name();

        if self.bridge_outdated.contains(account_id) {
            self.active_setup_account = Some(account_id.to_owned());
            if !matches!(self.modal, Some(Modal::Sync | Modal::Copy(_))) {
                self.modal = Some(Modal::Sync);
                self.menu = None;
            }
            match crate::live::open_guided_setup(
                account_id,
                &label,
                browser,
                &profile_dir,
                self.lang.as_str(),
            ) {
                Ok(()) => self.show_toast(t.bridge_outdated_toast, ToastKind::Info, None),
                Err(err) => self.show_toast(err, ToastKind::Error, None),
            }
            return;
        }

        let probe = self.bridge_probe(account_id);

        if probe.extension == ProfileExtensionState::Installed {
            match crate::live::wake_profile(browser, &profile_dir) {
                Ok(()) => self.show_toast(t.bridge_waking_toast, ToastKind::Info, None),
                Err(err) => self.show_toast(err, ToastKind::Error, None),
            }
            return;
        }

        self.active_setup_account = Some(account_id.to_owned());
        if !matches!(self.modal, Some(Modal::Sync | Modal::Copy(_))) {
            self.modal = Some(Modal::Sync);
            self.menu = None;
        }
        let ext_dir = crate::live::extension_dir(&self.data_dir);
        let path_str = ext_dir.display().to_string();
        self.after_render_js(js_copy_clipboard(&path_str));

        let launch_res = crate::live::open_guided_setup(
            account_id,
            &label,
            browser,
            &profile_dir,
            self.lang.as_str(),
        );
        let reveal_res = if probe.extension == ProfileExtensionState::Disabled {
            Ok(())
        } else {
            crate::live::reveal_extension_dir(&self.data_dir)
        };

        match (launch_res, reveal_res) {
            (Ok(()), Ok(())) => {
                let msg = if probe.extension == ProfileExtensionState::Disabled {
                    t.bridge_opened_enable_toast
                } else {
                    t.bridge_opened_install_toast
                };
                self.show_toast(msg, ToastKind::Info, None);
            }
            (Err(err), _) => self.show_toast(err, ToastKind::Error, None),
            (Ok(()), Err(err)) => self.show_toast(err, ToastKind::Info, None),
        }
    }

    pub fn connect_all_installed_bridges(&mut self) {
        let targets: Vec<(Browser, PathBuf)> = self
            .installed_offline_accounts()
            .into_iter()
            .map(|a| (a.loaded.info.browser, a.loaded.info.profile_dir.clone()))
            .collect();
        if targets.is_empty() {
            return;
        }
        let mut launched = 0usize;
        let mut first_err: Option<String> = None;
        for (browser, profile_dir) in targets {
            match crate::live::wake_profile(browser, &profile_dir) {
                Ok(()) => launched += 1,
                Err(err) if first_err.is_none() => first_err = Some(err),
                Err(_) => {}
            }
        }
        if launched > 0 {
            self.show_toast(
                self.lang.bridge_waking_count(launched),
                ToastKind::Info,
                None,
            );
        } else if let Some(err) = first_err {
            self.show_toast(err, ToastKind::Error, None);
        }
    }

    pub fn reopen_bridge_profile(&mut self, account_id: &str) {
        let Some(account) = self.accounts.iter().find(|a| a.id() == account_id) else {
            return;
        };
        let browser = account.loaded.info.browser;
        let profile_dir = account.loaded.info.profile_dir.clone();
        let label = account.display_name();
        match crate::live::open_guided_setup(
            account_id,
            &label,
            browser,
            &profile_dir,
            self.lang.as_str(),
        ) {
            Ok(()) => self.show_toast(
                crate::i18n::tr(self.lang).bridge_waking_toast,
                ToastKind::Info,
                None,
            ),
            Err(err) => self.show_toast(err, ToastKind::Error, None),
        }
    }

    pub fn reveal_bridge_folder(&mut self) {
        let ext_dir = crate::live::extension_dir(&self.data_dir);
        let path_str = ext_dir.display().to_string();
        self.after_render_js(js_copy_clipboard(&path_str));
        match crate::live::reveal_extension_dir(&self.data_dir) {
            Ok(()) => self.show_toast(
                crate::i18n::tr(self.lang).bridge_folder_opened_toast,
                ToastKind::Info,
                None,
            ),
            Err(err) => self.show_toast(err, ToastKind::Error, None),
        }
    }

    pub fn copy_bridge_path(&mut self) {
        let ext_dir = crate::live::extension_dir(&self.data_dir);
        let path_str = ext_dir.display().to_string();
        self.after_render_js(js_copy_clipboard(&path_str));
        self.show_toast(
            crate::i18n::tr(self.lang).bridge_path_copied_toast,
            ToastKind::Success,
            None,
        );
    }

    pub fn dismiss_bridge_setup(&mut self) {
        self.active_setup_account = None;
    }
}
