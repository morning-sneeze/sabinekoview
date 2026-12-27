//! ステータスバー（シート No.184）。

use super::*;

/// 項目を左から並べ、間に縦の線を入れる。
struct Items<'a> {
    ui: &'a mut egui::Ui,
    any: bool,
}

impl Items<'_> {
    /// 次の項目を置く所。
    fn next(&mut self) -> &mut egui::Ui {
        if std::mem::replace(&mut self.any, true) {
            self.ui.separator();
        }
        self.ui
    }
}

fn menu_id() -> egui::Id {
    egui::Id::unique("status_menu")
}

impl SabiApp {
    /// 警告、処理の途中の知らせ、選択モードの情報は、選んだ項目によらずいつも出す。
    pub(super) fn status_bar(&self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let mut items = Items { ui, any: false };
            if let Some(img) = &self.image {
                self.image_status(&mut items, img);
                if self.selecting.selection.on {
                    self.select_status(items.next());
                    return;
                }
                self.file_status(&mut items, img);
                if img.truncated {
                    theme::warn_label(items.next(), self.i18n.tr("warn-truncated"));
                }
            }
            if self.pending_path.is_some() {
                items.next().label(self.i18n.tr("loading"));
            }
            let committing = self.adjusting.is_committing();
            let busy = committing.then_some("status-editing");
            if let Some(key) = self.editing.busy_key().or(busy) {
                items.next().label(self.i18n.tr(key));
            }
            if self.folder_search.is_some() {
                let text = match self.keymap.label(Action::Exit) {
                    "" => self.i18n.tr("folder-searching"),
                    key => self.i18n.tr_args("folder-searching-key", &[("key", key)]),
                };
                items.next().label(text);
            }
            for w in &self.warnings {
                theme::warn_label(items.next(), w);
            }
            // 出す項目が無いときも、文字があるときと同じ高さにする。
            if !items.any {
                items.next().label(" ");
            }
        });
    }

    /// 見えている画像の項目。選択モードでも出す。
    fn image_status(&self, items: &mut Items, img: &LoadedImage) {
        let show = &self.settings.status_bar;
        if show.name {
            items.next().label(self.shown_name(&img.path, false));
        }
        let (w, h) = img.original_size();
        let size = show.size.then(|| format!("{w} × {h}"));
        let depth =
            (show.depth && img.bits_per_pixel > 0).then(|| format!("{}bpp", img.bits_per_pixel));
        let parts: Vec<_> = size.into_iter().chain(depth).collect();
        if !parts.is_empty() {
            items.next().label(parts.join(" × "));
        }
        if show.frame && img.is_animated() {
            let count = img
                .frame_count()
                .map(|n| n.to_string())
                .unwrap_or_else(|| "…".to_owned());
            let frame = steady::number(self.anim_frame + 1, &count);
            let args = [("frame", frame.as_str()), ("count", &count)];
            let text = self.i18n.tr_args("status-frame", &args);
            let ui = items.next();
            steady::label(ui, &text).on_hover_text(self.anim_stats_text());
            if self.anim_paused {
                ui.label(self.i18n.tr("status-anim-paused"));
            }
        }
        if let Some(i) = self.list.index {
            let gone = self.list.is_current_gone();
            if show.order || gone {
                let ui = items.next();
                if show.order {
                    let count = self.list.len();
                    let widest = match self.shown_partner() {
                        Some(_) => format!("{count}-{count}"),
                        None => count.to_string(),
                    };
                    let number = steady::number(self.shown_number(i), widest);
                    steady::label(ui, &format!("{number} / {count}"));
                }
                if gone {
                    theme::warn_label(ui, self.i18n.tr("status-gone"));
                }
            }
        }
        if show.sort && self.list.index.is_some() {
            items.next().label(self.sort_text());
        }
        if let Some(scale) = self.current_scale().filter(|_| show.zoom) {
            let percent = format!("{:.1}", scale * 100.0)
                .trim_end_matches('0')
                .trim_end_matches('.')
                .to_owned();
            let percent = steady::number(percent, "100.0");
            let text = self.i18n.tr_args("status-zoom", &[("percent", &percent)]);
            steady::label(items.next(), &text);
        }
    }

    /// 今の一覧の並び順。自動スライドの間だけのランダムも、そのとおりに表示する。
    fn sort_text(&self) -> String {
        let rules = self.list_rules();
        if rules.view_order.is_some() {
            return self.i18n.tr("menu-sort-explorer");
        }
        // ランダムは、逆にしてもランダムのまま。
        if rules.sort == SortKey::Random {
            return self.i18n.tr("status-sort-random");
        }
        let sort = SortKey::ALL.iter().find(|(sort, _)| *sort == rules.sort);
        let sort = sort.map_or_else(String::new, |(_, key)| self.i18n.tr(key));
        match rules.reverse {
            true => self.i18n.tr_args("status-sort-reverse", &[("sort", &sort)]),
            false => sort,
        }
    }

    /// 形式、ディスク上とメモリ上（表示用の RGBA）の大きさ、更新日時、読み込み時間。
    fn file_status(&self, items: &mut Items, img: &LoadedImage) {
        let show = &self.settings.status_bar;
        let format = show.format.then(|| img.format.to_string());
        let disk = show.file_size.then(|| human_size(img.file_size));
        let memory = show.memory.then(|| {
            let size = human_size(img.width as u64 * img.height as u64 * 4);
            self.i18n.tr_args("status-memory", &[("memory", &size)])
        });
        let file: Vec<_> = format.into_iter().chain(disk).collect();
        let file = file.join(" · ");
        let text = match memory {
            None => file,
            Some(memory) if file.is_empty() => memory,
            Some(memory) => {
                let args = [("file", file.as_str()), ("memory", &memory)];
                self.i18n.tr_args("status-sizes", &args)
            }
        };
        if !text.is_empty() {
            items.next().label(text);
        }
        if let Some(text) = img.modified.filter(|_| show.modified).and_then(local_time) {
            items.next().label(text);
        }
        if show.load_time {
            let text = format!("{} ms", img.load_time.as_millis());
            items.next().label(text);
        }
    }

    /// ステータスバーの右クリックで、表示する項目を選ぶメニューを出す。続けて選べるよう、
    /// メニューの外をクリックするまで閉じない。
    pub(super) fn status_menu(&mut self, bar: &egui::Response) {
        let ctx = &bar.ctx;
        if let Some(pos) = self.status_menu {
            egui::Popup::new(menu_id(), ctx.clone(), pos, bar.layer_id)
                .kind(egui::PopupKind::Menu)
                .layout(egui::Layout::top_down_justified(egui::Align::Min))
                .style(egui::containers::menu::menu_style)
                .gap(0.0)
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .open_memory(None)
                .show(|ui| {
                    theme::menu_colors(ui);
                    for (on, key) in self.settings.status_bar.items() {
                        let name = self.i18n.tr(key);
                        if theme::menu_choice(ui, |ui| ui.checkbox(&mut on.clone(), name)).clicked()
                        {
                            *on = !*on;
                        }
                    }
                });
            if !egui::Popup::is_id_open(ctx, menu_id()) {
                self.status_menu = None;
            }
        }
        // バーの文字は選択できてクリックを受け取るので、バー全体の範囲で見る。
        let clicked = ctx.input(|i| i.pointer.secondary_clicked());
        if clicked && bar.contains_pointer() {
            // バーに重ねず、選んだ結果がすぐに見えるようにする。
            let at = ctx.input(|i| i.pointer.interact_pos());
            self.status_menu = at.map(|p| pos2(p.x, bar.rect.top()));
            egui::Popup::open_id(ctx, menu_id());
            ctx.request_repaint();
        }
    }
}
